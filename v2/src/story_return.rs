// Campaign progress awarded on returning from an instant-solved story room.
use super::*;

const RANK: usize = 0xd0;
const ACHIEVEMENTS: usize = 0xe8;

pub(super) unsafe fn progress(fallback: usize) -> (u8, u64) {
    let resident = get::<usize>(layout::PLAYER_SAVE);
    let save = if resident == 0 { fallback } else { resident };
    (get(save + RANK), get(save + ACHIEVEMENTS))
}

pub(super) unsafe fn completed(level: &str, entry: usize) {
    let expected_award = match level {
        "end1" => 25,
        "all_together_now" => 26,
        "end3_pipeline_aesthetics" => 27,
        _ => return,
    };
    // 0x1400def80 reads the completed entry's achievement and sets both
    // the generic completion bit and its individual award. The native rank
    // routine is monotone: a later completion cannot lower an existing rank.
    let schema = init::json("meta/layout");
    let offset = schema["Level_Entry"]["fields"]["achievement"][0]
        .as_u64()
        .unwrap() as usize;
    let award = get::<u8>(entry + offset);
    if award != expected_award {
        return;
    }
    let save = get::<usize>(layout::PLAYER_SAVE);
    init::call(layout::STORY_RANK, &[0x100000, usize::from(award)], &[]);
    put(
        save + ACHIEVEMENTS,
        get::<u64>(save + ACHIEVEMENTS) | 1 | (1u64 << award),
    );
    // A normal return stays at the Level_Entry (0x1402520b0). Completing
    // end1 is not itself an interaction with its separate target_link door.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end2_return_uses_the_final_entrys_award_and_preserves_prior_progress() {
        // Exercise the return hook, not navigation: use the actual map entry
        // records and original native rank procedure. No checkpoint is loaded.
        unsafe {
            init_world("overworld", false);
            STATE.with_borrow(|state| {
                let map = state.as_ref().unwrap();
                let entry = |name| {
                    map.gates
                        .iter()
                        .find(|g| g.name.as_deref() == Some(name))
                        .unwrap()
                        .p
                };
                if get::<usize>(layout::PLAYER_SAVE) == 0 {
                    put(layout::PLAYER_SAVE, map.save);
                }
                init::call(layout::STORY_RANK, &[0x100000, 23], &[]);
                let before = progress(map.save);
                assert_eq!(before.0, 2);
                assert_eq!(before.1 & (1 << 26), 0);

                completed("allocate_heroes_v2", entry("allocate_heroes_v2"));
                completed("all_together_now", entry("allocate_heroes_v2"));
                assert_eq!(progress(map.save), before);

                completed("all_together_now", entry("all_together_now"));
                let after = (3, before.1 | 1 | (1 << 26));
                assert_eq!(progress(map.save), after);
                completed("all_together_now", entry("all_together_now"));
                assert_eq!(progress(map.save), after);

                init::call(layout::STORY_RANK, &[0x100000, 24], &[]);
                completed("all_together_now", entry("all_together_now"));
                assert_eq!(progress(map.save), (4, after.1));

                completed("end3_pipeline_aesthetics", entry("all_together_now"));
                assert_eq!(progress(map.save), (4, after.1));
                completed(
                    "end3_pipeline_aesthetics",
                    entry("end3_pipeline_aesthetics"),
                );
                assert_eq!(progress(map.save), (5, after.1 | (1 << 27)));
            });
        }
    }
}
