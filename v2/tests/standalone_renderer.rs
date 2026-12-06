// Run explicitly on a Mac with D3DMetal, Rosetta (on Apple silicon) and a GPU.
// The exported binary must not rely on the source tree or programs on PATH.
use std::{env, fs, path::PathBuf, process::Command};
#[test]
#[ignore = "requires a working D3DMetal installation and HEVC encoder"]
fn export_from_empty_directory() {
    let dir = env::temp_dir().join(format!("renderer-portable-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    struct Clean(PathBuf);
    impl Drop for Clean {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let _clean = Clean(dir.clone());
    let binary = dir.join("sinking-star");
    fs::copy(env!("CARGO_BIN_EXE_sinking-star"), &binary).unwrap();
    fs::write(
        dir.join("route.txt"),
        include_bytes!("../solutions/std/heroes1_1.txt"),
    )
    .unwrap();
    let output = Command::new(binary)
        .current_dir(&dir)
        .env("PATH", "/nonexistent")
        .args([
            "render",
            "heroes1_1",
            "-i",
            "route.txt",
            "--resolution",
            "854x480",
            "--fps",
            "20",
            "-o",
            "test.mp4",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let result: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["won"], true);
    assert_eq!(result["frames"], 44);
    assert_eq!(result["ticks"], 106);
    assert_eq!(result["fps"], 20);
    assert_eq!(result["width"], 854);
    assert_eq!(result["height"], 480);
    assert_eq!(result["render_ticks"], 127);
    assert_eq!(result["settled"], true);
    assert_eq!(
        result,
        serde_json::from_slice::<serde_json::Value>(&fs::read(dir.join("test.json")).unwrap())
            .unwrap()
    );
    assert!(fs::metadata(dir.join("test.mp4")).unwrap().len() > 1000);
}

#[test]
#[ignore = "requires a working D3DMetal installation and HEVC encoder"]
fn bounded_clip_keeps_source_timing_and_cache_separates_ranges() {
    let out = env::temp_dir().join(format!("renderer-range-{}.mp4", std::process::id()));
    let route = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("solutions/heroes1_1.txt");
    for (start, end) in [(7, 16), (13, 14)] {
        let result = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
            .args([
                "render",
                "heroes1_1",
                "--fps",
                "20",
                "--resolution",
                "320x180",
                "-i",
            ])
            .arg(&route)
            .args([
                "--start-frame",
                &start.to_string(),
                "--end-frame",
                &end.to_string(),
                "-o",
            ])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let j: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(j["frame_range"], serde_json::json!([start, end]));
        assert_eq!(j["frames"], end - start);
        assert_eq!(j["source_frames"], 44);
        assert_eq!(j["ticks"], 106);
    }
    for path in [
        &out,
        &out.with_extension("json"),
        &out.with_extension("render.lock"),
    ] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
#[ignore = "requires a working D3DMetal installation and HEVC encoder"]
fn bounded_overworld_movie_does_not_replay_the_suffix() {
    let out = env::temp_dir().join(format!("renderer-overworld-clip-{}.mp4", std::process::id()));
    let result = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args([
            "render",
            "overworld",
            "--resolution",
            "320x180",
            "--start-frame",
            "1",
            "--end-frame",
            "3",
            "-o",
        ])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child.stdin.take().unwrap().write_all(b"RT1200")?;
            child.wait_with_output()
        })
        .unwrap();
    assert!(result.status.success());
    let meta: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(meta["frame_range"], serde_json::json!([1, 3]));
    assert_eq!(meta["frames"], 2);
    assert_eq!(meta["ticks"], 5);
    assert_eq!(meta["truncated"], true);
    assert!(meta.get("source_frames").is_none());
    for path in [&out, &out.with_extension("json"), &out.with_extension("render.lock")] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
#[ignore = "requires game soundbanks, D3DMetal, HEVC, ffmpeg and vgmstream-cli"]
fn export_audio_excerpt() {
    let dir = env::temp_dir().join(format!("renderer-audio-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("excerpt.mp4");
    let output = Command::new(env!("CARGO_BIN_EXE_sinking-star"))
        .args([
            "render",
            "heroes1_1",
            "--audio",
            "--fps",
            "20",
            "--resolution",
            "320x180",
            "--start-frame",
            "7",
            "--end-frame",
            "16",
            "-i",
        ])
        .arg(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("solutions/heroes1_1.txt"))
        .arg("-o")
        .arg(&path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(meta["audio"]["effects"].as_u64().unwrap() > 0);
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,sample_rate,channels,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let streams: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(streams["streams"][0]["codec_name"], "hevc");
    let audio = &streams["streams"][1];
    assert_eq!(audio["codec_name"], "aac");
    assert_eq!(audio["channels"], 2);
    assert_eq!(audio["sample_rate"], "48000");
    assert_eq!(audio["duration"], "0.450000");
    fs::remove_dir_all(dir).unwrap();
}
