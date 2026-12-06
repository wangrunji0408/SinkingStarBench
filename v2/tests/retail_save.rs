use serde_json::Value;
use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
};

fn run(dir: &Path, level: &str, keys: &str, args: &[&str]) -> Output {
    let mut p = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .current_dir(dir)
        .args(["replay", level, "--state", "--heap-stats"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    p.stdin.take().unwrap().write_all(keys.as_bytes()).unwrap();
    p.wait_with_output().unwrap()
}
fn state(o: Output) -> Value {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let mut v: Value = serde_json::from_slice(&o.stdout).unwrap();
    v.as_object_mut().unwrap().remove("replay_ns");
    v
}
#[test]
fn annotated_alt_wait_matches_compact_input() {
    let dir = std::env::temp_dir().join(format!("replay-fast-clock-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let level = "heroes1_1";
    let annotated = state(run(&dir, level, "  # 四倍快进\r\n\r\nA\nT15\n a\n", &[]));
    let expected = state(run(&dir, level, "AT15a", &[]));
    assert_eq!(expected, annotated);
    let normal = state(run(&dir, level, "T60", &[]));
    assert_eq!(expected["frames"], 15);
    assert_eq!(
        normal["state"]["game_seconds"],
        expected["state"]["game_seconds"]
    );
    assert!(!run(&dir, level, "T\n15", &[]).status.success());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn retail_files_resume_last_move() {
    let dir = std::env::temp_dir().join(format!("replay-retail-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    state(run(&dir, "heroes1_1", "R", &["--save", "campaign"]));
    let file = |name: &str| fs::read(dir.join("campaign").join(name)).unwrap();
    assert_eq!(&file("Status.sokoban_status")[..4], &33u32.to_le_bytes());
    assert_eq!(&file("heroes1_1.history")[..4], &73u32.to_le_bytes());
    let resumed = state(run(
        &dir,
        "heroes1_1",
        "DRRRURURRRD",
        &["--load", "campaign"],
    ));
    assert_eq!(resumed["won"], true);
    fs::remove_dir_all(dir).unwrap();
}
