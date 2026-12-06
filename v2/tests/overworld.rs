use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn standing_level_describes_the_endpoint_without_entering_or_solving() {
    // Walk around the wall north of spawn and onto the first heroes entrance.
    let first = format!(
        "S{}{}{}{}",
        "UT12".repeat(5),
        "RT12".repeat(2),
        "UT12".repeat(6),
        "LT12".repeat(2)
    );
    for (suffix, expected) in [("", Some("heroes1_1")), ("DT18", None)] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
            .args(["replay", "overworld"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{first}{suffix}").as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            result.get("standing_level"),
            expected.map(Value::from).as_ref()
        );
        assert_eq!(result["won"], false);
        assert!(result.get("target_level").is_none());
        assert_eq!(result["visited"], serde_json::json!([]));
    }
}

#[test]
fn entering_requires_an_enterable_destination() {
    // North along the neighboring column, then west onto heroes1_2_v2:
    // this reaches its tile without unlocking it at heroes1_1.
    let approach = format!("S{}{}", "UT12".repeat(5), "RT12".repeat(2));
    for (turns, expected) in [
        (format!("{}LT12LT12VT12", "UT12".repeat(7)), vec![]),
        (format!("{}LT12LT12UT12", "UT12".repeat(6)), vec![]),
        (
            format!("{}LT12LT12VVUT12V", "UT12".repeat(6)),
            vec!["heroes1_1", "heroes1_2_v2"],
        ),
    ] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
            .args(["replay", "overworld"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{approach}{turns}").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let result: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(result["standing_level"], "heroes1_2_v2");
        assert_eq!(result["visited"], serde_json::json!(expected));
    }
}

#[test]
fn inspection_distinguishes_mirror_placements_at_the_same_player_position() {
    let east = include_str!("fixtures/overworld/east.txt");
    let first_four = east.split('V').take(4).collect::<Vec<_>>().join("V") + "V";
    for (moves, mirror_y) in [("URRRUDT86", 71.0), ("URRRUUDDT86", 72.0)] {
        let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
            .args(["replay", "overworld", "--inspect-radius", "8"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(format!("{first_four}{moves}").as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success());
        let j: Value = serde_json::from_slice(&out.stdout).unwrap();
        let state = &j["map_state"];
        assert_eq!(state["position"], serde_json::json!([100.0, 69.0, 0.0]));
        assert_eq!(j["visited"].as_array().unwrap().len(), 4);
        assert!(
            state["objects"]
                .as_array()
                .unwrap()
                .iter()
                .any(|o| o["kind"] == "Mirror"
                    && o["active"] == true
                    && o["position"] == serde_json::json!([100.0, mirror_y, 0.0]))
        );
    }
}

fn map_replay(route: &str, options: &[&str]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args(["replay", "overworld"])
        .args(options)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(route.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn mirror_copy_can_enter_an_unlocked_level_without_a_scene_transition() {
    let east = include_str!("fixtures/overworld/east.txt");
    let route =
        east.split('V').take(10).collect::<Vec<_>>().join("V") + "VRDDDDDDRRRRRRDDDXRDDDRRT265V";
    let j = map_replay(&route, &["--inspect-radius", "8"]);
    assert_eq!(
        j["map_state"]["position"],
        serde_json::json!([118., 51., 0.])
    );
    assert_eq!(j["standing_level"], "mirror_13");
    assert_eq!(
        j["visited"].as_array().unwrap().last().unwrap(),
        "mirror_13"
    );
    assert!(j.get("target_level").is_none());
}

#[test]
fn continuous_movements_settle_before_entering_a_level() {
    let j = map_replay("SDRRRRDRRRRDRRRRRRVRV", &[]);
    assert_eq!(j["visited"], serde_json::json!(["mirror_1", "mirror_2"]));
    assert_eq!(j["standing_level"], "mirror_2");
}

#[test]
fn lily_waits_work_from_different_arrival_times() {
    let route = include_str!("fixtures/overworld/south.moves");
    let (walk, crossing) = route.split_once("W(").unwrap();
    for delay in [0, 127, 500] {
        let j = map_replay(&format!("{walk}T{delay}W({crossing}"), &[]);
        assert_eq!(j["visited"], serde_json::json!([
            "skipping_stones", "time_tutorial", "skipping_pals", "skipping_shores_v3"
        ]));
    }
}

#[test]
fn taking_a_discovered_portal_does_not_enter_another_puzzle() {
    let south = include_str!("fixtures/overworld/south.txt");
    let south_three = south.split('V').take(3).collect::<Vec<_>>().join("V") + "V";
    let portal = south_three + "RRVT48";
    let small = map_replay(&portal, &["--inspect-radius", "1"]);
    assert_eq!(
        small["map_state"]["position"],
        serde_json::json!([63., 112., 89.])
    );
    assert!(small.get("standing_level").is_none());
    let back = map_replay(&(portal + "LUUUULVT48"), &["--inspect-radius", "1"]);
    assert_eq!(
        back["map_state"]["position"],
        serde_json::json!([75., 51., 0.])
    );
    assert_eq!(back["visited"], small["visited"]);
    assert_eq!(back["visited"].as_array().unwrap().len(), 3);
}

#[test]
fn search_siblings_match_separate_continuous_replays() {
    // Save before the movement queue drains; compare an entry, slow movement,
    // undo and a repeated sibling after changing the active parent.
    let south = include_str!("fixtures/overworld/south.txt");
    let approach = south.split('V').next().unwrap();
    let commands = format!(
        "base {approach}\ntry V\ntry KRkZ\nextend VDL\ntry KR\nparent L\ntry R\nparent \ntry V\n"
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args(["search-worker", "--inspect-radius", "4"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(commands.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let lines = std::str::from_utf8(&output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 9);
    for (line, suffix) in [(1, "V"), (2, "KRkZ"), (4, "VDLKR"), (6, "LR")] {
        let mut expected = map_replay(&format!("{approach}{suffix}"), &["--inspect-radius", "4"]);
        expected.as_object_mut().unwrap().remove("replay_ns");
        assert_eq!(lines[line], expected, "branch {suffix}");
    }
    assert_eq!(lines[1], lines[8]);
}

#[test]
fn gold_tour_preserves_progress_and_reuses_heap() {
    let output = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args([
            "replay",
            "overworld",
            "-i",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/overworld/gold/tour.txt"
            ),
            "--heap-stats",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    let visits: Value =
        serde_json::from_str(include_str!("fixtures/overworld/gold/tour.json")).unwrap();
    assert_eq!(result["visited"], visits);
    assert_eq!(result["frames"], 47550);
    assert_eq!(result["standing_level"], "worlds_collide_ps");
    let heap = &result["heap"];
    assert_eq!(heap["temporary_frames_reset"], result["frames"]);
    assert!(heap["free_list_hits"].as_u64().unwrap() > 0);
    assert!(heap["arena_high_water_bytes"].as_u64().unwrap() < 320 * 1024 * 1024);
}

#[test]
fn southwest_vault_connection_requires_the_tower_and_a_real_crossing() {
    // The route crosses the SW pad after its sixth regular entrance. The other
    // five golden levels have also been solved, but their vault links stay off.
    let route = include_bytes!("fixtures/overworld/gold/coverage/tour.txt");
    let marks: Value = serde_json::from_str(include_str!(
        "fixtures/overworld/gold/coverage/checkpoints.json"
    ))
    .unwrap();
    let end = marks["vault_arrivals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["tower"] == 87038892)
        .unwrap()["bytes_consumed"]
        .as_u64()
        .unwrap() as usize;
    let mut child = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args(["replay", "overworld", "--state"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&route[..end])
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    let entities = result["state"]["entities"].as_array().unwrap();
    let entity = |id: u64| entities.iter().find(|e| e["id"] == id).unwrap();
    let tower = &entity(87038892)["fields"];
    assert_eq!(tower["solved_normal_levels"], 6);
    assert_eq!(tower["activated"], true);
    for uid in [111207429, 111207371] {
        assert_eq!(entity(uid)["fields"]["discovered"], true);
    }
    let golden_pads = entities
        .iter()
        .filter(|e| e["type"] == "Teleporter" && e["fields"]["gold_room_endpoint"] == true);
    assert_eq!(
        golden_pads
            .filter(|e| e["fields"]["discovered"] == true)
            .count(),
        1
    );
    assert!(entities.iter().any(|e| e["type"] == "Guy"
        && e["active"] == true
        && e["position"] == serde_json::json!([-22.0, 141.0, 0.0])));
}

#[test]
fn position_trace_observes_queued_moves_and_entry_without_changing_replay() {
    let route = "SULLLULLULLLLDDDRRDRDDLDDLDLLUUULUUUULLLDDLLLLLVT17V";
    let path =
        std::env::temp_dir().join(format!("overworld-positions-{}.json", std::process::id()));
    let mut expected = map_replay(route, &["--inspect-radius", "0"]);
    let mut traced = map_replay(
        route,
        &[
            "--inspect-radius",
            "0",
            "--positions",
            path.to_str().unwrap(),
        ],
    );
    expected.as_object_mut().unwrap().remove("replay_ns");
    traced.as_object_mut().unwrap().remove("replay_ns");
    assert_eq!(traced, expected);
    let log: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    std::fs::remove_file(path).unwrap();
    let ops = log["operations"].as_array().unwrap();
    assert_eq!(ops.len(), route.len() - 2); // T17 is one operation
    assert!(ops.iter().all(Value::is_array));
    for (i, pos) in [[80, 72, 0], [79, 72, 0], [78, 72, 0], [77, 72, 0]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(ops[i + 1][1], serde_json::json!(pos.map(f64::from)));
        assert!(ops[i + 1][0].as_u64() > ops[i][0].as_u64());
    }
    assert_eq!(log["visits"].as_array().unwrap().len(), 1);
    assert_eq!(log["visits"][0][2], "promesst1_streamlined");
    assert_eq!(
        ops[48][0].as_u64().unwrap() - ops[47][0].as_u64().unwrap(),
        17
    );
    assert_eq!(log["end"][0], expected["frames"]);
    assert_eq!(log["end"][1], expected["map_state"]["position"]);
}
