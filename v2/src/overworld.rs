// Positions and entry eligibility are sampled from
// the running scene, so an input blocked by terrain never earns a visit.
use super::*;
#[path = "story_return.rs"]
mod story_return;
use serde_json::Value;
use std::{cell::RefCell, collections::HashSet};
thread_local! { static STATE: RefCell<Option<Map>> = const { RefCell::new(None) }; }
pub fn enabled() -> bool {
    STATE.with_borrow(Option::is_some)
}
// These gold entries grant the three stages of the speed-control reward.
pub fn speed_unlocked() -> bool {
    STATE.with_borrow(|s| {
        s.as_ref().is_some_and(|m| {
            m.visits.iter().any(|v| {
                matches!(
                    v.as_str(),
                    "worlds_collide_heroes_and_promesst_v4"
                        | "worlds_collide_alt"
                        | "worlds_collide_ps"
                )
            })
        })
    })
}
// Gate pointers and schema offsets stay fixed after world initialization.
#[allow(dead_code)]
pub fn progress() -> (HashSet<u32>, Vec<String>) {
    STATE.with_borrow(|s| {
        let m = s.as_ref().unwrap();
        (m.done.clone(), m.visits.clone())
    })
}
#[allow(dead_code)]
pub fn restore_progress((done, visits): &(HashSet<u32>, Vec<String>)) {
    STATE.with_borrow_mut(|s| {
        let m = s.as_mut().unwrap();
        m.done.clone_from(done);
        m.visits.clone_from(visits);
    })
}
struct Gate {
    p: usize,
    id: u32,
    history_slot: usize,
    deps: Vec<u32>,
    any: bool,
    disappears: bool,
    name: Option<String>,
}
struct Map {
    guy: usize,
    pos: usize,
    flags: usize,
    status: usize,
    family: usize,
    enabled: usize,
    enabled_now: usize,
    solved: usize,
    thaw: usize,
    save: usize,
    rovers: Vec<usize>,
    movable_cargo: Vec<usize>,
    gold_endpoints: Vec<usize>,
    gates: Vec<Gate>,
    done: HashSet<u32>,
    visits: Vec<String>,
}
pub unsafe fn init(ents: &[(&str, usize)], schema: &Value) {
    let off = |k: &str, f: &str| schema[k]["fields"][f][0].as_u64().unwrap() as usize;
    // r68307's tower recount reads the historical solved byte by level name
    // from the player save, independently of the entry's visual solved_t.
    // The original table uses 32-byte slots and triangular probing.
    let capacity =
        (2 * ents.iter().filter(|(k, _)| *k == "Level_Entry").count()).next_power_of_two();
    let save = alloc(0x1000);
    let slots = alloc(capacity * 32);
    put(save + 8, capacity);
    put(save + 0x30, slots);
    let mut gates = vec![];
    for &(k, p) in ents {
        if !matches!(k, "Level_Entry" | "Freezer") {
            continue;
        }
        let entry = k == "Level_Entry";
        let deps = (0..if entry { 3 } else { 4 })
            .map(|i| {
                if i == 0 {
                    "unlocked_by_id".into()
                } else {
                    format!("unlocked_by_id{}", i + 1)
                }
            })
            .map(|f| get::<u32>(p + off(k, &f)))
            .filter(|&id| id != 0)
            .collect();
        let name = entry.then(|| {
            let [n, a] = get::<[usize; 2]>(p + off(k, "level_name"));
            String::from_utf8(std::slice::from_raw_parts(a as *const u8, n).to_vec()).unwrap()
        });
        let history_slot = name.as_ref().map_or(0, |name| {
            let mut h = name
                .bytes()
                .fold(0x1505u32, |v, b| (v ^ u32::from(b)).wrapping_mul(0x1b3));
            if h < 2 {
                h |= 2;
            }
            let mut i = h as usize;
            for step in 1..=capacity {
                let a = slots + (i & (capacity - 1)) * 32;
                if get::<u32>(a) == 0 {
                    put(a, h);
                    put(a + 8, get::<[usize; 2]>(p + off(k, "level_name")));
                    return a + 24;
                }
                let [n, ptr] = get::<[usize; 2]>(a + 8);
                if h == get::<u32>(a)
                    && name.as_bytes() == std::slice::from_raw_parts(ptr as *const u8, n)
                {
                    return a + 24;
                }
                i += step;
            }
            unreachable!("full level history")
        });
        gates.push(Gate {
            history_slot,
            p,
            id: get(p + layout::UID),
            deps,
            any: get::<u8>(p + off(k, "unlock_is_or_gate")) != 0,
            disappears: !entry && get::<u8>(p + off(k, "disappear_to_nothing")) != 0,
            name,
        });
    }
    let k = "Level_Entry";
    STATE.with_borrow_mut(|s| {
        *s = Some(Map {
            guy: ents.iter().find(|e| e.0 == "Guy").unwrap().1,
            pos: off(k, "position.x"),
            flags: off(k, "entity_flags"),
            status: off("Guy", "status_flags"),
            family: off("Guy", "turn_order_id"),
            enabled: off(k, "enabled_t_target"),
            enabled_now: off(k, "enabled_t"),
            solved: off(k, "solved_t_target"),
            thaw: off("Freezer", "unfrozen"),
            save,
            rovers: ents
                .iter()
                .filter_map(|&(k, p)| (k == "Rover").then_some(p))
                .collect(),
            movable_cargo: ents
                .iter()
                .filter_map(|&(k, p)| {
                    matches!(k, "Mirror" | "Rock" | "Guy" | "Monster" | "Gem").then_some(p)
                })
                .collect(),
            gold_endpoints: ents
                .iter()
                .filter_map(|&(k, p)| {
                    (k == "Teleporter" && get::<u8>(p + off(k, "gold_room_endpoint")) != 0)
                        .then(|| p + off(k, "discovered"))
                })
                .collect(),
            gates,
            done: HashSet::new(),
            visits: vec![],
        })
    });
}
impl Map {
    unsafe fn active(&self, p: usize) -> bool {
        let f = get::<u64>(p + self.flags);
        f & ((1 << 21) | (1 << 29)) == 0 && (f & (1 << 25) == 0 || f & (1 << 26) != 0)
    }

    unsafe fn refresh_entry_dependencies(&self) {
        // Instant completion satisfies only entry prerequisites. A Sign or a
        // story marker cannot be satisfied merely by walking over a puzzle.
        let mut refresh_freezers = false;
        for g in &self.gates {
            if !g.deps.is_empty()
                && (if g.any {
                    g.deps.iter().any(|d| self.done.contains(d))
                } else {
                    g.deps.iter().all(|d| self.done.contains(d))
                })
            {
                if g.name.is_some() {
                    put(g.p + self.enabled, 1f32)
                } else {
                    let pending = self.active(g.p) && get::<u8>(g.p + self.thaw) == 0;
                    if g.disappears || (pending && self.loaded_rover_at(g.p)) {
                        refresh_freezers |= pending;
                    } else {
                        put(g.p + self.thaw, 1u8)
                    }
                }
            }
        }
        if refresh_freezers {
            // The native unlock queue also releases physical supports: setting
            // unfrozen directly leaves cargo suspended when its rover drives away,
            // even for ice that does not disappear.
            let previous = get::<usize>(layout::PLAYER_SAVE);
            put(layout::PLAYER_SAVE, self.save);
            reg(20, 0.5f32.to_bits().into());
            init::call(layout::REFRESH_UNLOCKS, &[0x100000, W], &[]);
            put(layout::PLAYER_SAVE, previous);
        }
    }

    unsafe fn loaded_rover_at(&self, freezer: usize) -> bool {
        let cell = get::<[f32; 3]>(freezer + self.pos);
        let contains = |p: usize, tile| self.active(p) && get::<[f32; 3]>(p + self.pos) == tile;
        self.rovers.iter().any(|&p| contains(p, cell))
            && self
                .movable_cargo
                .iter()
                .any(|&p| contains(p, [cell[0], cell[1], cell[2] + 1.]))
    }

    unsafe fn standing(&self, entering: bool) -> Option<&Gate> {
        let count = get::<usize>(W + layout::FAMILY_COUNT);
        let selected = get::<usize>(W + layout::ACTIVE_FAMILY);
        if selected >= count {
            return None;
        }
        let family = get::<u32>(get::<usize>(W + layout::FAMILY_IDS) + 4 * selected);
        let guy_type = get::<usize>(self.guy + layout::TYPE);
        let table = get::<usize>(W + 0x378);
        for i in 0..get::<usize>(W + 0x370) {
            let p = get::<usize>(table + 8 * i);
            if get::<usize>(p + layout::TYPE) != guy_type
                || !self.active(p)
                || get::<u32>(p + self.family) != family
                || get::<u16>(p + self.status) & 1 != 0
            {
                continue;
            }
            let pos = get::<[f32; 3]>(p + self.pos);
            if let Some(g) = self.gates.iter().find(|g| {
                g.name.is_some()
                    && self.active(g.p)
                    && get::<[f32; 3]>(g.p + self.pos) == pos
                    && (!entering
                        || (get::<f32>(g.p + self.enabled_now) > 0.
                            && g.name
                                .as_deref()
                                .is_some_and(|n| !n.is_empty() && has_scene(n))))
            }) {
                return Some(g);
            }
        }
        None
    }
}
pub unsafe fn advance(dt: f32) {
    STATE.with_borrow_mut(|s| {
        let Some(m) = s.as_mut() else { return };
        // The scheduler already runs the native Sign update (0x140267590 calls
        // 0x14033d7d0). The endpoint recount at 0x14026f4cb is outside that
        // slice; publish its result for the next tick's native Sign checks.
        let connections = m
            .gold_endpoints
            .iter()
            .filter(|&&p| get::<u8>(p) != 0)
            .count() as i8;
        put(W + 0x63cc, connections);
        // The headless scheduler omits the presentation update at 0x1404133a9.
        // Its live value is gameplay state too: the entry action at 0x14024883e
        // reads enabled_t, not the dependency system's enabled_t_target.
        for g in m.gates.iter().filter(|g| g.name.is_some()) {
            let target = get::<f32>(g.p + m.enabled);
            let live = get::<f32>(g.p + m.enabled_now);
            if live < target {
                put(g.p + m.enabled_now, (live + 7. * dt).min(target));
            } else if live > target {
                put(g.p + m.enabled_now, (live - 10. * dt).max(target));
            }
        }
    });
}
// Return true when the V press entered a level (including an already solved
// one), so it isn't also queued as a native take/interact action.
pub unsafe fn enter() -> bool {
    STATE.with_borrow_mut(|s| {
        let Some(m) = s.as_mut() else { return false };
        let Some(g) = m.standing(true) else {
            return false;
        };
        if m.done.contains(&g.id) {
            return true;
        }
        put(g.p + m.solved, 1f32);
        put(g.history_slot, 1u8);
        // Use the original counting, activation, achievement and linked-pad
        // routines. The headless session has no disk-backed player profile.
        let previous = get::<usize>(layout::PLAYER_SAVE);
        put(layout::PLAYER_SAVE, m.save);
        init::call(layout::REFRESH_TOWERS, &[0x100000, W, 0], &[]);
        // Ordinary simulation and grant_rank markers use the resident player
        // profile. Only the native tower recount needs our level-history table.
        if previous != 0 {
            put(layout::PLAYER_SAVE, previous);
        }
        story_return::completed(g.name.as_deref().unwrap(), g.p);
        put(layout::PLAYER_SAVE, previous);
        let (id, name) = (g.id, g.name.clone().unwrap());
        m.done.insert(id);
        m.visits.push(name);
        m.refresh_entry_dependencies();
        true
    })
}
pub unsafe fn player_position() -> [f32; 3] {
    STATE.with_borrow(|s| {
        let m = s.as_ref().unwrap();
        get(m.guy + m.pos)
    })
}
pub unsafe fn enterable_position() -> Option<(String, [f32; 3])> {
    STATE.with_borrow(|s| {
        let m = s.as_ref()?;
        let g = m.standing(true)?;
        Some((g.name.clone()?, get(g.p + m.pos)))
    })
}
pub fn visit_count() -> usize {
    STATE.with_borrow(|s| s.as_ref().map_or(0, |m| m.visits.len()))
}
#[allow(dead_code)] // Only challenge scoring distinguishes locked from unvisited entries.
pub unsafe fn unlocked_levels() -> std::collections::BTreeSet<String> {
    STATE.with_borrow(|s| {
        s.iter()
            .flat_map(|m| {
                m.gates.iter().filter_map(|g| {
                    let name = g.name.as_deref()?;
                    (m.active(g.p)
                        && get::<f32>(g.p + m.enabled) > 0.
                        && !matches!(name, "intro" | "overworld")
                        && has_scene(name))
                    .then(|| name.to_owned())
                })
            })
            .collect()
    })
}
#[allow(dead_code)] // Only the challenge runner issues keys.
pub fn entered_levels() -> Vec<String> {
    STATE.with_borrow(|s| {
        let mut seen = HashSet::new();
        s.iter()
            .flat_map(|m| &m.visits)
            .filter(|name| !matches!(name.as_str(), "intro" | "overworld") && seen.insert(*name))
            .cloned()
            .collect()
    })
}

pub unsafe fn report(j: &mut Value, include_visits: bool) {
    STATE.with_borrow(|s| {
        if let Some(m) = s {
            if let Some(name) = m.standing(false).and_then(|g| g.name.as_deref()) {
                j["standing_level"] = name.into();
            }
            if include_visits {
                j["visited"] = serde_json::json!(m.visits);
            }
        }
    });
}

// Sample live entities, including rocks created by transmutation. Authored
// positions alone cannot distinguish a held switch from the same empty tile.
pub unsafe fn inspect(radius: u8) -> Value {
    use serde_json::json;
    static SCHEMA: std::sync::LazyLock<Value> =
        std::sync::LazyLock::new(|| init::json("meta/layout"));
    let schema = &*SCHEMA;
    let selected = [
        "Guy",
        "Rock",
        "Rover",
        "Mirror",
        "Tree",
        "Gate",
        "Switch",
        "Freezer",
        "Gem",
        "Gem_Slot",
        "Promesst_Light",
        "Monster",
        "Wardrobe",
        "Activator",
        "Spawner",
        "Teleporter",
        "Lily",
    ];
    let types: std::collections::HashMap<_, _> = selected
        .iter()
        .map(|&k| (schema[k]["address"].as_u64().unwrap() as usize, k))
        .collect();
    let off = |k: &str, f: &str| schema[k]["fields"][f][0].as_u64().unwrap() as usize;
    STATE.with_borrow(|s| {
        let m = s.as_ref().unwrap();
        let origin = get::<[f32; 3]>(m.guy + m.pos);
        let mut objects = vec![];
        let table = get::<usize>(W + 0x378);
        for i in 0..get::<usize>(W + 0x370) {
            let p = get::<usize>(table + 8 * i);
            let Some(&k) = types.get(&get::<usize>(p + layout::TYPE)) else {
                continue;
            };
            let pos = get::<[f32; 3]>(p + m.pos);
            if pos
                .iter()
                .zip(origin)
                .any(|(a, b)| (a - b).abs() > f32::from(radius))
            {
                continue;
            }
            let mut obj = json!({"uid":get::<u32>(p+layout::UID), "kind":k, "position":pos});
            let flags = get::<u64>(p + m.flags);
            obj["active"] = json!(
                flags & ((1 << 21) | (1 << 29)) == 0
                    && (flags & (1 << 25) == 0 || flags & (1 << 26) != 0)
            );
            if k == "Guy" {
                obj["dead"] = json!(get::<u16>(p + m.status) & 1 != 0);
            }
            let flag = match k {
                "Teleporter" => Some("discovered"),
                "Gate" => Some("open"),
                "Switch" => Some("pressed"),
                "Freezer" => Some("unfrozen"),
                "Gem_Slot" => Some("room_powered"),
                "Promesst_Light" => Some("powered"),
                _ => None,
            };
            if let Some(f) = flag {
                obj[f] = json!(get::<u8>(p + off(k, f)) != 0);
            }
            if k == "Teleporter" {
                obj["target_id"] = json!(get::<u32>(p + off(k, "target_id")));
            }
            if k == "Gem_Slot" {
                obj["power_flags"] = json!(get::<u32>(p + off(k, "flags")));
            }
            if k == "Gem" {
                obj["power_flags"] = json!(get::<u8>(p + off(k, "power_flags")));
            }
            if k == "Promesst_Light" {
                obj["power_kind"] = json!(get::<u64>(p + off(k, "color")));
            }
            if k == "Mirror" {
                obj["angle"] = json!(get::<f32>(p + off(k, "theta_target")));
            }
            if k == "Rock" {
                obj["properties"] = json!(get::<u16>(p + off(k, "properties")));
            }
            if matches!(k, "Rock" | "Monster") {
                obj["charmed_by"] = json!(get::<u32>(p + off(k, "charmed_by")));
            }
            objects.push(obj);
        }
        objects.sort_by_key(|o| o["uid"].as_u64());
        let (campaign_rank, achievement_mask) = story_return::progress(m.save);
        json!({"position":origin, "campaign_rank":campaign_rank, "achievement_mask":achievement_mask, "skill_flags":get::<u32>(m.guy+off("Guy","skill_flags")),
               "inventory_flags":get::<u32>(m.guy+off("Guy","inventory_flags")),
               "queued_inputs":get::<usize>(W+layout::INPUT_QUEUE), "objects":objects})
    })
}

#[cfg(test)]
#[path = "freezer_probe.rs"]
mod freezer_probe;

// Auxiliary pointer in the headless profile allocation, beyond the retail fields.
// Keep it inside guest memory so search snapshots also preserve
// imported records for levels not represented by a gate in this scene.
const IMPORTED_CAMPAIGN: usize = 0x300;
pub unsafe fn retail_campaign() -> Option<usize> {
    STATE.with_borrow(|s| {
        s.as_ref().map(|m| {
            let campaign = alloc(0x200);
            std::ptr::copy_nonoverlapping(m.save as *const u8, campaign as *mut u8, 0x200);
            // The headless map preallocates a slot for each possible entry. The retail
            // writer expects the table to contain only levels actually recorded.
            let cap = get::<usize>(m.save + 8);
            let slots = get::<usize>(m.save + 0x30);
            let original = get::<usize>(m.save + IMPORTED_CAMPAIGN);
            let mut rows = std::collections::BTreeMap::new();
            let mut add = |p: usize| {
                let [n, data] = get::<[usize; 2]>(p + 8);
                rows.insert(std::slice::from_raw_parts(data as *const u8, n).to_vec(), p);
            };
            if original != 0 {
                for i in 0..get::<usize>(original + 0x28) {
                    let p = get::<usize>(original + 0x30) + 32 * i;
                    if get::<u32>(p) > 1 {
                        add(p);
                    }
                }
            }
            for p in (0..cap)
                .map(|i| slots + i * 32)
                .filter(|&slot| get::<u32>(slot) > 1 && get::<u8>(slot + 24) != 0)
            {
                add(p);
            }
            let recorded = rows.into_values().collect::<Vec<_>>();
            let table = alloc(recorded.len() * 32);
            for (i, p) in recorded.iter().copied().enumerate() {
                put(table + i * 32, get::<[usize; 4]>(p));
            }
            put(campaign, recorded.len());
            put(campaign + 0x28, recorded.len());
            put(campaign + 0x30, table);
            campaign
        })
    })
}

pub unsafe fn import_campaign(campaign: usize) {
    STATE.with_borrow_mut(|s| {
        let Some(m) = s.as_mut() else { return };
        let n = get::<usize>(campaign + 0x28);
        let base = get::<usize>(campaign + 0x30);
        let mut flags = std::collections::HashMap::new();
        for i in 0..n {
            let slot = base + i * 32;
            if get::<u32>(slot) < 2 {
                continue;
            }
            let [n, p] = get::<[usize; 2]>(slot + 8);
            let name =
                String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, n)).into_owned();
            flags.insert(name, get::<u8>(slot + 24));
        }
        std::ptr::copy_nonoverlapping(
            (campaign + 0x38) as *const u8,
            (m.save + 0x38) as *mut u8,
            0x200 - 0x38,
        );
        put(m.save + IMPORTED_CAMPAIGN, campaign);
        for g in &m.gates {
            if let Some(name) = &g.name {
                let f = *flags.get(name).unwrap_or(&0);
                put(g.history_slot, f);
                if f & 1 != 0 && m.done.insert(g.id) {
                    m.visits.push(name.clone());
                    put(g.p + m.solved, 1f32);
                }
            }
        }
        put(layout::PLAYER_SAVE, m.save);
        m.refresh_entry_dependencies();
    });
}
