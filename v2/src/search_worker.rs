// A single-threaded headless worker. Snapshots are local to this process:
// the guest contains absolute addresses. macOS can share the saved pages
// until either side writes; Linux takes a copy of the live bytes.
use super::*;
use std::{
    collections::HashSet,
    io::{self, BufRead},
    rc::Rc,
};
unsafe extern "C" {
    fn getpagesize() -> i32;
}
#[cfg(target_os = "macos")]
unsafe extern "C" {
    static mach_task_self_: u32;
    fn mach_vm_allocate(task: u32, addr: *mut u64, len: u64, flags: i32) -> i32;
    fn mach_vm_copy(task: u32, src: u64, len: u64, dest: u64) -> i32;
    fn mach_vm_deallocate(task: u32, addr: u64, len: u64) -> i32;
}
#[cfg(target_os = "macos")]
fn check(code: i32, op: &str) -> io::Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!("{op}: Mach error {code}")))
    }
}
struct Region {
    guest: u64,
    #[cfg(target_os = "macos")]
    saved: u64,
    #[cfg(target_os = "linux")]
    saved: Vec<u8>,
    len: u64,
}
impl Region {
    #[cfg(target_os = "macos")]
    unsafe fn save(guest: usize, bytes: usize) -> io::Result<Self> {
        let page = getpagesize() as usize;
        // The linker gives each region a dedicated, page-aligned segment.
        assert_eq!(guest % page, 0);
        let len = bytes.next_multiple_of(page) as u64;
        let mut saved = 0;
        check(
            mach_vm_allocate(mach_task_self_, &mut saved, len, 1),
            "allocate snapshot",
        )?;
        let region = Self {
            guest: guest as u64,
            saved,
            len,
        };
        check(
            mach_vm_copy(mach_task_self_, region.guest, len, saved),
            "save pages",
        )?;
        Ok(region)
    }
    #[cfg(target_os = "macos")]
    unsafe fn restore(&self) -> io::Result<()> {
        check(
            mach_vm_copy(mach_task_self_, self.saved, self.len, self.guest),
            "restore pages",
        )
    }
    #[cfg(target_os = "linux")]
    unsafe fn save(guest: usize, bytes: usize) -> io::Result<Self> {
        let page = getpagesize() as usize;
        assert_eq!(guest % page, 0);
        let mut saved = Vec::new();
        saved.try_reserve_exact(bytes).map_err(io::Error::other)?;
        saved.extend_from_slice(std::slice::from_raw_parts(guest as *const u8, bytes));
        Ok(Self {
            guest: guest as u64,
            saved,
            len: bytes.next_multiple_of(page) as u64,
        })
    }
    #[cfg(target_os = "linux")]
    unsafe fn restore(&self) -> io::Result<()> {
        std::ptr::copy_nonoverlapping(self.saved.as_ptr(), self.guest as *mut u8, self.saved.len());
        Ok(())
    }
    unsafe fn saved_bytes(&self, n: usize) -> &[u8] {
        #[cfg(target_os = "macos")]
        return std::slice::from_raw_parts(self.saved as *const u8, n);
        #[cfg(target_os = "linux")]
        return &self.saved[..n];
    }
}
#[cfg(target_os = "macos")]
impl Drop for Region {
    fn drop(&mut self) {
        unsafe {
            mach_vm_deallocate(mach_task_self_, self.saved, self.len);
        }
    }
}
#[derive(Clone, Copy, Default)]
struct Clock {
    ticks: u32,
    ctrl: bool,
}
struct Snapshot {
    pages: [Region; 3],
    cursor: usize,
    regs: [u64; 48],
    target: [usize; 2],
    progress: (HashSet<u32>, Vec<String>),
    handles: Vec<(String, usize)>,
    clock: Clock,
}
impl Snapshot {
    unsafe fn save(clock: Clock) -> io::Result<Rc<Self>> {
        let cursor = *guest_cursor;
        Ok(Rc::new(Self {
            pages: [
                Region::save(base_world as usize, 0x1fc000)?,
                Region::save(base_data as usize, layout::DATA_LEN)?,
                Region::save(base_heap as usize, cursor - base_heap as usize)?,
            ],
            cursor,
            regs: guest_registers.cast::<[u64; 48]>().read(),
            target: (&raw const star_transition_target).read(),
            progress: overworld::progress(),
            handles: services::positions(),
            clock,
        }))
    }
    unsafe fn restore(&self) -> io::Result<Clock> {
        for p in &self.pages {
            p.restore()?;
        }
        // Restored heap pages include the free lists. New allocations beyond
        // the restored cursor zero any tail left over from a sibling. Host stack/stage slots are scratch on guest entry.
        *guest_cursor = self.cursor;
        guest_registers.cast::<[u64; 48]>().write(self.regs);
        (&raw mut star_transition_target).write(self.target);
        overworld::restore_progress(&self.progress);
        services::restore_positions(&self.handles);
        Ok(self.clock)
    }
}
// Diagnostic only: inspect endpoint differences without dirtying the guest.
// Bytes above the parent's bump cursor are newly live, not old zero bytes.
impl Snapshot {
    unsafe fn diff(&self, clock: Clock) -> serde_json::Value {
        let page = getpagesize() as usize;
        let mut changed_bytes = 0;
        let mut different_pages = 0;
        let mut covered_pages = 0;
        let growth = *guest_cursor - self.cursor;
        for (i, r) in self.pages.iter().enumerate() {
            let n = match i {
                1 => layout::DATA_LEN,
                2 => self.cursor - base_heap as usize,
                _ => r.len as usize,
            };
            let before = r.saved_bytes(n);
            let after = std::slice::from_raw_parts(r.guest as *const u8, n);
            for (a, b) in before.chunks(page).zip(after.chunks(page)) {
                if a != b {
                    different_pages += 1;
                    changed_bytes += a.iter().zip(b).filter(|(x, y)| x != y).count();
                }
            }
            if i == 2 && growth > 0 {
                // Count the partial last old page only once if it also changed.
                let tail = n % page;
                let overlap = tail != 0 && before[n - tail..] != after[n - tail..];
                covered_pages += (n + growth).div_ceil(page) - n / page - usize::from(overlap);
            }
        }
        serde_json::json!({"region_bytes":self.pages.each_ref().map(|r| r.len),
            "page_bytes":page, "frames_advanced":clock.ticks-self.clock.ticks,
            "changed_existing_bytes":changed_bytes,"new_heap_bytes":growth,
            "changed_existing_pages":different_pages,"diff_pages":different_pages+covered_pages})
    }
}
impl Clock {
    unsafe fn play(&mut self, keys: &[routes::Key], drain: bool) -> io::Result<()> {
        play_segment(keys, &mut self.ticks, drain, |step| {
            match step {
                ReplayStep::Input(_, k) => {
                    op(k, &mut self.ctrl);
                }
                ReplayStep::Frame(_) => advance(self.ctrl),
                ReplayStep::Boundary => {}
            }
            Ok(())
        })
    }
}
pub unsafe fn run(
    radius: u8,
    after_visits: Option<usize>,
    load: Option<&std::path::Path>,
) -> io::Result<()> {
    init_world("overworld", false);
    check_mapping();
    if let Some(path) = load {
        retail_save::load("overworld", path)?;
    }
    let mut base: Option<Rc<Snapshot>> = None;
    let mut parent: Option<Rc<Snapshot>> = None;
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let (cmd, route) = line
            .split_once(' ')
            .ok_or_else(|| io::Error::other("expected command and route"))?;
        let keys = routes::parse(route.as_bytes()).map_err(io::Error::other)?;
        let mut result = serde_json::Value::Null;
        match cmd {
            "base" if base.is_none() => {
                let mut clock = Clock::default();
                let mut end = route.len();
                if let Some(n) = after_visits {
                    // Visit count can change only on V. Stop at the actual
                    // successful entry; locked or repeated entries may not count.
                    let mut groups = keys.split_inclusive(|k| matches!(k, routes::Key::Take));
                    let initial = overworld::visit_count();
                    if n < initial {
                        return Err(io::Error::other("save already passed after_visits"));
                    }
                    let mut found = (n == initial).then_some(0);
                    for (offset, _) in route.match_indices('V') {
                        if found.is_some() {
                            break;
                        }
                        clock.play(groups.next().unwrap(), false)?;
                        if overworld::visit_count() == n {
                            found = Some(offset + 1);
                            break;
                        }
                    }
                    end = found
                        .ok_or_else(|| io::Error::other("after_visits is outside the prefix"))?;
                } else {
                    clock.play(&keys, false)?;
                }
                result = end.into();
                base = Some(Snapshot::save(clock)?);
                parent = base.clone();
            }
            "parent" | "extend" | "try" | "diff" | "diff-input" => {
                let snap = if cmd == "parent" { &base } else { &parent };
                let snap = snap
                    .as_ref()
                    .ok_or_else(|| io::Error::other("base required"))?;
                if matches!(cmd, "parent" | "extend") && keys.is_empty() {
                    parent = Some(snap.clone());
                } else {
                    let mut clock = snap.restore()?;
                    clock.play(&keys, matches!(cmd, "try" | "diff"))?;
                    if matches!(cmd, "diff" | "diff-input") {
                        result = snap.diff(clock);
                    } else if cmd == "try" {
                        result = serde_json::json!({"frames":clock.ticks,"won":won()});
                        if let Some(target) = target_level() {
                            result["target_level"] = target.into();
                        }
                        overworld::report(&mut result, true);
                        result["map_state"] = overworld::inspect(radius);
                    } else {
                        parent = Some(Snapshot::save(clock)?);
                    }
                }
            }
            _ => return Err(io::Error::other("unexpected search-worker command")),
        }
        writeln!(out, "{result}")?;
        out.flush()?;
    }
    Ok(())
}
