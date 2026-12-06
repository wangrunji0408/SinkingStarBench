// The guest engine owns fixed virtual addresses. Start the fixture in a separate
// process so other unit tests can initialize their own native world concurrently.
use super::*;

#[test]
fn loaded_rover_keeps_its_mirror_after_its_ice_unlocks() {
    const CHILD: &str = "STAR_TEST_LOADED_ROVER";
    if std::env::var_os(CHILD).is_none() {
        assert!(
            std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "overworld::freezer_probe::loaded_rover_keeps_its_mirror_after_its_ice_unlocks"
                ])
                .env(CHILD, "1")
                .status()
                .unwrap()
                .success()
        );
        return;
    }
    unsafe {
        init_world("overworld", false);
        let table = get::<usize>(W + 0x378);
        let entity = |uid| {
            (0..get::<usize>(W + 0x370))
                .map(|i| get::<usize>(table + i * 8))
                .find(|&p| get::<u32>(p + layout::UID) == uid)
                .unwrap()
        };
        let ice = entity(115412000);
        let rover = entity(115411997);
        let mirror = entity(115411996);
        let ordinary = entity(94390733); // floor_plan_v3: an unstacked crystal, no rover
        for _ in 0..120 {
            super::super::advance(false);
        }
        let (pos, thaw) = STATE.with_borrow_mut(|s| {
            let m = s.as_mut().unwrap();
            for name in ["laser_pointer", "floor_plan_v3"] {
                let entry = m
                    .gates
                    .iter()
                    .find(|g| g.name.as_deref() == Some(name))
                    .unwrap();
                put(entry.history_slot, 1u8);
                put(entry.p + m.solved, 1f32);
                m.done.insert(entry.id);
            }
            assert!(m.loaded_rover_at(ice));
            assert!(!m.loaded_rover_at(ordinary));
            assert_eq!(get::<u8>(ice + m.thaw), 0);
            m.refresh_entry_dependencies();
            assert_eq!(get::<u8>(ordinary + m.thaw), 1);
            (m.pos, m.thaw)
        });
        for _ in 0..240 {
            super::super::advance(false);
        }
        let [x, y, z] = get::<[f32; 3]>(rover + pos);
        assert_eq!(get::<u8>(ice + thaw), 1);
        assert!(
            x < 0.,
            "the unlocked rover must have driven away from the ice"
        );
        assert_eq!(get::<[f32; 3]>(mirror + pos), [x, y, z + 1.]);
    }
}
