// Replay the source route and carry only the accepted door and campaign values.
use super::*;
use serde_json::{Value, json};
use std::sync::OnceLock;
use std::{
    path::Path,
    process::{Command, Stdio},
};

pub struct Arrival {
    link: String,
    door: u32,
    rank: u8,
    mask: u64,
    frame: u32,
}
static ARRIVAL: OnceLock<Arrival> = OnceLock::new();
static MARKER: OnceLock<(u32, [f32; 3])> = OnceLock::new();

pub fn require_prologue(level: &str) -> Result<(), String> {
    (level == "intro")
        .then_some(())
        .ok_or_else(|| "story door continuation currently supports the prologue only".into())
}

#[allow(dead_code)] // The challenge runner replays its own route in a fork.
pub fn prepare(level: &str, runner: &Path, route: &Path) -> Result<(), String> {
    require_prologue(level)?;
    let call = |args: &[&str]| -> Result<Value, String> {
        let out = Command::new(runner)
            .args(args)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).trim().into());
        }
        serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())
    };
    let version = call(&["--version"])?;
    if version["source_sha256"] != env!("STAR_SOURCE_SHA256") {
        return Err("source runner uses a different original game executable".into());
    }
    let name = route.to_str().ok_or("route path is not UTF-8")?;
    let r = call(&[
        "replay",
        "overworld",
        "-i",
        name,
        "--inspect-radius",
        "2",
        "--state",
    ])?;
    prepare_from_report(&r)
}

pub fn prepare_from_report(r: &Value) -> Result<(), String> {
    let level = "intro";
    if r["target_level"] != level {
        return Err(format!(
            "source route has not triggered transition to {level}"
        ));
    }
    let m = &r["map_state"];
    let pos = m["position"]
        .as_array()
        .ok_or("missing original actor position")?;
    let state = &r["state"];
    let entities = state["entities"]
        .as_array()
        .ok_or("missing source entities")?;
    let mut doors = Vec::new();
    for e in entities
        .iter()
        .filter(|e| e["type"] == "Door" && e["active"] == true)
    {
        let field = |k: &str| {
            e["fields"]
                .get(k)
                .unwrap_or(&state["entity_defaults"]["Door"][k])
        };
        if field("target_level") != level {
            continue;
        }
        let Some(link) = field("target_link").as_str() else {
            continue;
        };
        if !matches!(link, "~end1" | "~end2" | "~end3") {
            continue;
        }
        let Some(p) = e["position"].as_array() else {
            continue;
        };
        if p.len() != 3 || pos.len() != 3 || p[2] != pos[2] {
            continue;
        }
        let dx = p[0].as_f64().ok_or("invalid door position")?
            - pos[0].as_f64().ok_or("invalid actor")?;
        let dy = p[1].as_f64().ok_or("invalid door position")?
            - pos[1].as_f64().ok_or("invalid actor")?;
        if dx == 0. && dy == 0. {
            doors.push((e, link.to_owned()));
        }
    }
    if doors.len() != 1 {
        return Err(format!(
            "expected one original story door at the player, found {}",
            doors.len()
        ));
    }
    let (e, link) = doors.pop().unwrap();
    let rank = u8::try_from(
        m["campaign_rank"]
            .as_u64()
            .ok_or("missing inherited rank")?,
    )
    .map_err(|_| "invalid rank")?;
    let mask = m["achievement_mask"]
        .as_u64()
        .ok_or("missing inherited achievements")?;
    let (required, award, room) = match link.as_str() {
        "~end1" => (1, 25, "end1"),
        "~end2" => (3, 26, "all_together_now"),
        "~end3" => (5, 27, "end3_pipeline_aesthetics"),
        _ => unreachable!(),
    };
    let entered_room = r["visited"]
        .as_array()
        .is_some_and(|v| v.iter().any(|s| s == room))
        || r["level_keys"].get(room).is_some_and(Value::is_string);
    if rank < required || mask & (1u64 << award) == 0 || !entered_room {
        return Err(format!("source has not earned {link}"));
    }
    ARRIVAL
        .set(Arrival {
            link,
            door: e["id"].as_u64().ok_or("invalid source door id")? as u32,
            rank,
            mask,
            frame: r["frames"].as_u64().ok_or("invalid source frame")? as u32,
        })
        .map_err(|_| "duplicate door continuation".into())
}

// Supply the named arrival before entity creation and grid registration. The normal
// headless loader starts the queen at the scene's default start, even for named doors.
pub fn locate(source: &mut [Value]) {
    let Some(a) = ARRIVAL.get() else { return };
    let mut matching = source
        .iter()
        .filter(|e| e[1] == "Marker" && e[2]["entity_name"] == a.link);
    let m = matching
        .next()
        .expect("target scene has no marker for the original door");
    assert!(matching.next().is_none(), "ambiguous destination marker");
    let keys = ["position.x", "position.y", "position.z"];
    let pos = keys.map(|k| m[2][k].as_f64().unwrap_or(0.) as f32);
    MARKER.set((m[0].as_u64().unwrap() as u32, pos)).unwrap();
    let mut heroes = source.iter_mut().filter(|e| e[1] == "Guy");
    let hero = heroes
        .next()
        .expect("destination has no playable character");
    assert!(heroes.next().is_none(), "ambiguous destination actor");
    for (k, v) in keys.into_iter().zip(pos) {
        hero[2][k] = json!(v);
    }
}

pub unsafe fn install_progress() {
    let Some(a) = ARRIVAL.get() else { return };
    let mut p = get::<usize>(layout::PLAYER_SAVE);
    if p == 0 {
        p = alloc(0x1000);
        put(layout::PLAYER_SAVE, p);
    }
    put(p + 0xd0, a.rank);
    put(p + 0xe8, a.mask);
}

pub fn report(result: &mut Value) {
    if let (Some(a), Some((uid, pos))) = (ARRIVAL.get(), MARKER.get()) {
        result["arrival"] = json!({"source_door":a.door,"source_frame":a.frame,"target":"intro","target_link":a.link,"marker_id":uid,"marker_position":pos,"inherited_rank":a.rank,"inherited_achievement_mask":a.mask});
    }
}
