// r68307 replay only. Game instructions are linked read/execute, never mapped by the runner.
mod assets;

mod door_arrival;
mod heap;
mod init;
mod layout {
    include!(concat!(::std::env!("OUT_DIR"), "/layout.rs"));
    include!(concat!(::std::env!("OUT_DIR"), "/globals.rs"));
    include!(concat!(::std::env!("OUT_DIR"), "/actor-graphs.rs"));
}
mod routes;
mod scene;
#[path = "../scene_filter.rs"]
mod scene_filter;
mod services;
mod state;
use init::{alloc, copy};
include!(concat!(::std::env!("OUT_DIR"), "/dispatch.rs"));
static PLAYER_LAYOUT: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
static VIEW: std::sync::OnceLock<u8> = std::sync::OnceLock::new();

fn view() -> u8 {
    *VIEW.get().unwrap()
}

fn has_scene(level: &str) -> bool {
    assets::INDEX
        .binary_search_by_key(&format!("scene/{level}").as_str(), |e| e.0)
        .is_ok()
}

unsafe fn init_world(key: &str, capture_ranges: bool) -> (usize, Vec<(usize, usize)>) {
    let (level, ranges, view) = init::world(key, capture_ranges);
    assert!(VIEW.set(view).is_ok());
    // Raw reference traces include exact guest addresses and the legacy cursor.
    if !capture_ranges {
        heap::start(key == "overworld");
    }
    (level, ranges)
}

unsafe fn check_mapping() {
    for (p, addr) in [
        (base_world, 0x100000),
        (base_heap, 0x2000000),
        (base_data, layout::DATA_BASE),
    ] {
        assert_eq!(p as usize, addr);
    }
}

type Stage = unsafe extern "C" fn();
unsafe extern "C" {
    static base_world: *mut u8;
    static base_heap: *mut u8;
    static heap_end: usize;
    static base_data: *mut u8;
    static guest_cursor: *mut usize;
    static guest_registers: *mut u64;
    static run_prepare: Stage;
    static run_schedule: Stage;
    static run_select: Stage;
    static run_phase1: Stage;
    static run_phase2: Stage;
}
const W: usize = 0x110000;
unsafe fn get<T: Copy>(a: usize) -> T {
    (a as *const T).read_unaligned()
}
unsafe fn put<T>(a: usize, v: T) {
    (a as *mut T).write_unaligned(v)
}
unsafe fn reg(i: usize, v: u64) {
    guest_registers.add(i).write(v);
}
unsafe fn reg_f32(i: usize, v: f32) {
    // The saved XMM registers follow the 16 eight-byte integer slots.
    reg(16 + i * 2, v.to_bits().into());
}
unsafe fn phase() -> bool {
    // Group resets can replace the Level_State entity. Follow the same
    // manager slot as the original LEVEL_STATE routine on each call.
    let level = get::<usize>(get::<usize>(W + layout::LEVEL_STATES));
    let f = get::<u32>(level + layout::PHASE_FLAGS);
    f & 16 == 0 && f & 12 != 0
}
unsafe extern "C" {
    static mut star_transition_target: [usize; 2];
}
unsafe fn target_level() -> Option<String> {
    let [len, ptr] = (&raw const star_transition_target).read();
    (len != 0 && finished()).then(|| {
        // Destination string storage belongs to the fixed game heap or asset image.
        std::str::from_utf8(std::slice::from_raw_parts(ptr as *const u8, len))
            .unwrap()
            .to_owned()
    })
}
unsafe fn won() -> bool {
    finished() && star_transition_target[0] == 0
}
unsafe fn finished() -> bool {
    get::<u8>(W + layout::TRANSITION) == 2 && !phase()
}

unsafe fn complete_egg_hatch() {
    let eggs = W + layout::EGGS;
    let count = get::<usize>(eggs);
    if count == 0 || get::<u8>(layout::PHASE_MODE) >= 2 || finished() {
        return;
    }
    let data = get::<usize>(eggs + 8);
    if (0..count).any(|i| {
        let egg = get::<usize>(data + 8 * i);
        get::<u8>(egg + layout::EGG_PLAYED_BARK) != 0
            && get::<usize>(egg + layout::EGG_CHARGES) == 1
    }) {
        // The beam evaluator starts the hatch cutscene when it sets played_bark.
        // Replay has no cutscene player, so run the egg_hatch event's original
        // gameplay transition with its three-second delay (XMM2).
        reg_f32(2, 3.0);
        init::call(layout::STORY_VICTORY, &[layout::GAME_CONTEXT, W], &[]);
    }
}

unsafe fn antipode_judge() -> Option<usize> {
    let judges = W + layout::JUDGES;
    if get::<usize>(judges) != 1 {
        return None;
    }
    let judge = get::<usize>(get::<usize>(judges + 8));
    let [len, code] = get::<[usize; 2]>(judge + layout::JUDGE_CODE);
    (len == 4 && get::<[u8; 4]>(code) == *b"end1").then_some(judge)
}

unsafe fn advance_antipode(previous_stage: u64, dt: f32) {
    let Some(judge) = antipode_judge() else {
        return;
    };
    if get::<u64>(judge + layout::JUDGE_STAGE) > previous_stage {
        // The Antipode's unfreeze dialogue normally refreshes the hub's ice.
        // Only do so after the original Judge advances to a new set of trials.
        reg_f32(2, 0.5);
        init::call(layout::REFRESH_UNLOCKS, &[layout::GAME_CONTEXT, W], &[]);
    }
    let timer = judge + layout::JUDGE_TIMER;
    let remaining = get::<f32>(timer);
    if remaining >= 0.0 {
        // The retail frame decrements this timer in its presentation update.
        // The Judge still checks the actual trial flags before advancing.
        init::call(layout::INVALIDATE_JUDGE_DIALOGUE, &[W], &[]);
        let remaining = remaining - dt;
        put(timer, if remaining <= 0.0 { -1.0 } else { remaining });
    }
}

// r68307 HoldForFastTime (0x140268a3e): the native clock multiplies
// simulation dt by four. Holding both rates restores normal speed.
unsafe fn clock_quarters(ctrl: bool) -> u32 {
    match (get::<u8>(layout::FAST_KEY) != 0, ctrl) {
        (true, false) => 16,
        (false, true) => 1,
        _ => 4,
    }
}
unsafe fn advance(ctrl: bool) {
    let trial_stage = antipode_judge().map_or(0, |judge| get::<u64>(judge + layout::JUDGE_STAGE));
    let dt = clock_quarters(ctrl) as f32 / 240.;
    put(layout::GAME_DT, dt as f32);
    put(layout::FRAME_DT, 1f32 / 60.);
    if phase() && matches!(get::<u8>(layout::PHASE_MODE), 3 | 5 | 6) {
        reg(5, W as u64);
        run_phase1();
        run_phase2();
    }
    reg(2, 0x100000);
    reg(3, W as u64);
    run_prepare();
    reg(5, W as u64);
    run_schedule();
    complete_egg_hatch();
    advance_antipode(trial_stage, dt);
    overworld::advance(dt);
    heap::finish_frame();
}

// Only uncommitted moves involving a controllable Guy block the route.
// Committed transactions may stay in the list while their animation plays;
// ambient actors and platforms can keep producing transactions indefinitely.
unsafe fn player_move_pending() -> bool {
    const COMMITTED: u32 = 2;
    const SINGLE_MOVE_SIZE: usize = 208;
    let moves = W + layout::MOVE_TRANSACTIONS;
    let count = get::<usize>(moves);
    if count == 0 {
        return false;
    }
    let &(guy, family_offset) = PLAYER_LAYOUT.get().unwrap();
    let families = get::<usize>(W + layout::FAMILY_IDS);
    let family_count = get::<usize>(W + layout::FAMILY_COUNT);
    let entities = get::<usize>(W + 0x378);
    let mut controlled = Vec::with_capacity(family_count);
    for i in 0..get::<usize>(W + 0x370) {
        let p = get::<usize>(entities + 8 * i);
        if get::<usize>(p + layout::TYPE) == guy {
            let family = get::<u32>(p + family_offset);
            if (0..family_count).any(|f| get::<u32>(families + 4 * f) == family) {
                controlled.push(get::<u32>(p + layout::UID));
            }
        }
    }
    let data = get::<usize>(moves + 8);
    (0..count).any(|i| {
        let tx = get::<usize>(data + i * 8);
        if get::<u32>(tx + layout::MOVE_TRANSACTION_FLAGS) & COMMITTED != 0 {
            return false;
        }
        let single = get::<usize>(tx + 48);
        (0..get::<usize>(tx + 40))
            .any(|j| controlled.contains(&get::<u32>(single + SINGLE_MOVE_SIZE * j)))
    })
}
unsafe fn pending_input() -> usize {
    get::<usize>(W + layout::INPUT_QUEUE)
}
unsafe fn needs_settle() -> bool {
    !finished() && (pending_input() != 0 || player_move_pending())
}
enum ReplayStep {
    Input(usize, routes::Key),
    Frame(u32),
    Boundary,
}

// A branch is an input boundary, not necessarily an idle game. Only a
// complete candidate should drain the queue before its result is inspected.
unsafe fn play_segment(
    route: &[routes::Key],
    ticks: &mut u32,
    drain: bool,
    mut step: impl FnMut(ReplayStep) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use ReplayStep::*;
    use routes::Key;
    use std::io::Error;

    fn frame(
        ticks: &mut u32,
        step: &mut impl FnMut(ReplayStep) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        *ticks = ticks
            .checked_add(1)
            .ok_or_else(|| Error::other("frame count overflow"))?;
        step(Frame(*ticks))
    }

    unsafe fn settle(
        ticks: &mut u32,
        step: &mut impl FnMut(ReplayStep) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        // Some inputs, such as moves after all characters die, can leave the
        // original queue permanently blocked.
        let mut stalled = 0;
        while needs_settle() {
            let queued = pending_input();
            if stalled == 600 {
                return Err(Error::other(format!(
                    "replay stalled at frame {ticks} with {queued} queued inputs"
                )));
            }
            frame(ticks, step)?;
            stalled = if queued == pending_input() {
                stalled + 1
            } else {
                0
            };
        }
        Ok(())
    }

    for (index, &key) in route.iter().enumerate() {
        if finished() {
            return Ok(());
        }
        match key {
            Key::Frames(n) => {
                settle(ticks, &mut step)?;
                for _ in 0..n {
                    if finished() {
                        break;
                    }
                    frame(ticks, &mut step)?;
                }
            }
            Key::WaitAt(id, target) => {
                settle(ticks, &mut step)?;
                let start = *ticks;
                let mut slot = 0;
                while !finished() {
                    // Undo and scene updates can replace or reorder the live entity table.
                    let table = get::<usize>(W + 0x378);
                    let count = get::<usize>(W + 0x370);
                    let entity = |i| get::<usize>(table + 8 * i);
                    let matches = |i| get::<u32>(entity(i) + layout::UID) == id;
                    if slot >= count || !matches(slot) {
                        slot = (0..count).find(|&i| matches(i)).ok_or_else(|| {
                            Error::other(format!("W: missing entity {id} at frame {ticks}"))
                        })?;
                    }
                    if get::<[f32; 3]>(entity(slot)) == target.map(f32::from) {
                        break;
                    }
                    if *ticks - start == 36_000 {
                        return Err(Error::other(format!(
                            "W: entity {id} did not reach {target:?} in 36000 frames (frame {ticks})"
                        )));
                    }
                    frame(ticks, &mut step)?;
                }
            }
            Key::Take if overworld::enabled() => {
                settle(ticks, &mut step)?;
                if !finished() {
                    step(Input(index, key))?;
                }
            }
            _ => step(Input(index, key))?,
        }
        step(Boundary)?;
    }
    if drain {
        settle(ticks, &mut step)?;
    }
    Ok(())
}

fn movement_direction(d: u8) -> [i8; 2] {
    [[1, 0], [0, 1], [-1, 0], [0, -1]][((view() + d) % 4) as usize]
}

// True for queued gameplay actions; immediate actions are displayed at their input tick.
unsafe fn op(key: routes::Key, ctrl: &mut bool) -> bool {
    use routes::Key::*;
    let (kind, x, y): (u8, f32, f32) = match key {
        Frames(_) | WaitAt(_, _) => unreachable!("frame waits are handled by play_route"),
        Fast(down) => {
            put(layout::FAST_KEY, u8::from(down && (!overworld::enabled() || overworld::speed_unlocked())));
            return false;
        }
        Run(down) => {
            put(layout::RUN_KEY, down as u8);
            return false;
        }
        Slow(down) => {
            *ctrl = down;
            put(layout::SLOW_KEY, down as u8);
            return false;
        }
        Swap => {
            let count = get::<usize>(W + layout::FAMILY_COUNT);
            assert!(count > 0, "no selectable family");
            if count > 1 {
                let next = (get::<usize>(W + layout::ACTIVE_FAMILY) + 1) % count;
                let uid = get::<u32>(get::<usize>(W + layout::FAMILY_IDS) + 4 * next);
                reg(2, 0x100000);
                reg(3, W as u64);
                reg(7, uid as u64);
                reg(8, 0x130000);
                run_select();
            }
            return false;
        }
        Direction(d) => {
            let [x, y] = movement_direction(d);
            (0, x.into(), y.into())
        }
        Action => (3, 0., 0.),
        Take if overworld::enter() => return false,
        Take => (5, 0., 0.),
        Dragon => (7, 0., 0.),
        Undo => (1, 0., 0.),
    };
    let fs = get::<usize>(W + layout::FAMILY_IDS);
    let active = get::<usize>(W + layout::ACTIVE_FAMILY);
    assert!(active < get::<usize>(W + layout::FAMILY_COUNT));
    let q = W + layout::INPUT_QUEUE;
    let n = get::<usize>(q);
    let cap = get::<usize>(q + 16);
    let mut p = get::<usize>(q + 8);
    assert!(n <= cap);
    if n == cap {
        let cap = 16.max(cap * 2);
        let dest = alloc(cap * 28);
        if n != 0 {
            std::ptr::copy_nonoverlapping(p as *const u8, dest as *mut u8, n * 28);
        }
        heap::release(p);
        p = dest;
        put(q + 8, p);
        put(q + 16, cap);
    }
    let a = p + 28 * n;
    put(a, [0u8; 28]);
    put(a, get::<u32>(fs + active * 4));
    put(a + 4, kind);
    put(a + 8, x);
    put(a + 12, y);
    put(q, n + 1);
    true
}
