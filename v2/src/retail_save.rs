// The guest owns serialization; only the retail worker's final file I/O runs on the host.
use super::*;
use std::{
    io::{self, Write},
    path::PathBuf,
};
const CTX: usize = 0x100000;
const B: usize = layout::IMAGE_BASE;
const QUEUE: usize = B + 0xb6d210;

unsafe fn string(place: usize, value: &str) {
    let p = alloc(value.len());
    copy(p, value.as_bytes());
    put(place, [value.len(), p]);
}

// Supply the file-related context only while executing a retail save/load.
// Ordinary headless frames must not start enqueuing background autosaves.
struct FileContext {
    scenes: usize,
    scene_index: usize,
    campaign_name: [usize; 2],
    root: [usize; 2],
    disabled: u8,
}
impl Drop for FileContext {
    fn drop(&mut self) {
        unsafe {
            put(CTX + 0x60, self.scenes);
            put(B + 0xb6cd98, self.scene_index);
            put(B + 0xb6cca0, self.campaign_name);
            put(B + 0xb6d510, self.root);
            put(B + 0x8041d1, self.disabled);
        }
    }
}
unsafe fn prepare(key: &str) -> FileContext {
    let previous = FileContext {
        scenes: get(CTX + 0x60),
        scene_index: get(B + 0xb6cd98),
        campaign_name: get(B + 0xb6cca0),
        root: get(B + 0xb6d510),
        disabled: get(B + 0x8041d1),
    };
    // The headless initializer stops after the entity descriptors. Retail history
    // also serializes move commands through the two descriptors that follow.
    if get::<usize>(B + 0x884d70) == 0 {
        for (table, ty) in [(0x884c80, 0x678660), (0x884d70, 0x6baae0)] {
            let p = B + table;
            put(p, [B + ty, B + 0x6baae0]);
            init::call(0x19deb0, &[p, 0], &[]);
            let out = alloc(8);
            init::call(0x1dead0, &[layout::GAME_CONTEXT, B + 0xb6d238, out], &[]);
            put(get::<usize>(out), [B + ty, p]);
        }
    }
    let scenes = alloc(0x100);
    let name = alloc(16);
    string(name, key);
    put(scenes + 0x38, [1usize, name]);
    put(CTX + 0x60, scenes);
    put(B + 0xb6cd98, 0usize);
    string(B + 0xb6cca0, "default");
    string(B + 0xb6d510, ".");
    previous
}

#[allow(dead_code)] // Only the ordinary runner accepts unsigned retail files.
pub unsafe fn save(key: &str, dir: &Path) -> io::Result<()> {
    let files = serialize(key)?;
    files.write(key, dir)
}

pub struct Files {
    pub status: Vec<u8>,
    pub history: Vec<u8>,
}
impl Files {
    pub fn write(&self, key: &str, dir: &Path) -> io::Result<()> {
        fs::create_dir_all(dir)?;
        write_atomic(&dir.join(format!("{key}.history")), &self.history)?;
        write_atomic(&dir.join("Status.sokoban_status"), &self.status)
    }
}

pub unsafe fn serialize(key: &str) -> io::Result<Files> {
    let _context = prepare(key);
    let previous = get::<usize>(layout::PLAYER_SAVE);
    let campaign = overworld::retail_campaign().unwrap_or_else(|| {
        if previous != 0 {
            previous
        } else {
            alloc(0x1000)
        }
    });
    put(layout::PLAYER_SAVE, campaign);
    put(campaign + 0x168, 1u8);
    put(QUEUE, 0usize);
    put(B + 0x8041d1, 0u8);
    init::call(0x204e10, &[CTX], &[]);
    if get::<u8>(W + 0x3ee8) == 0 {
        let record = alloc(8);
        init::call(0x253870, &[CTX, W + 0x3ef0, 0, 0], &[2, record]);
    }
    init::call(0x25f980, &[CTX, W, 0], &[]);
    put(layout::PLAYER_SAVE, previous);
    if get::<usize>(QUEUE) != 2 {
        return Err(io::Error::other(
            "original save did not enqueue status and history",
        ));
    }
    let records = get::<usize>(QUEUE + 8);
    let bytes = |i: usize| {
        let writer = get::<usize>(records + i * 32 + 16);
        let mut chunk = writer + 0x30;
        let mut bytes = Vec::new();
        loop {
            let len = get::<usize>(chunk);
            bytes.extend_from_slice(std::slice::from_raw_parts((chunk + 32) as *const u8, len));
            chunk = get::<usize>(chunk + 24);
            if chunk == 0 {
                break;
            }
        }
        bytes
    };
    Ok(Files {
        status: bytes(0),
        history: bytes(1),
    })
}

#[allow(dead_code)]
pub unsafe fn load(key: &str, dir: &Path) -> io::Result<()> {
    let status = fs::read(dir.join("Status.sokoban_status"))?;
    let history_name = format!("{key}.history");
    let bytes = fs::read(dir.join(&history_name))?;
    load_bytes(key, status, bytes)
}

pub unsafe fn load_bytes(key: &str, status: Vec<u8>, bytes: Vec<u8>) -> io::Result<()> {
    let history_name = format!("{key}.history");
    if status.len() < 0x77 + 8
        || !status.starts_with(&33u32.to_le_bytes())
        || bytes.len() < 24
        || !bytes.starts_with(&73u32.to_le_bytes())
        || bytes[8..16] != 25u64.to_le_bytes()
        || bytes[16..24] != 88u64.to_le_bytes()
    {
        return Err(io::Error::other(
            "expected r68307 campaign status and level history",
        ));
    }
    let _context = prepare(key);
    let campaign = alloc(0x1000);
    put(layout::PLAYER_SAVE, campaign);
    services::mount_status(status);
    let name = alloc(16);
    let ok = alloc(1);
    string(name, "default");
    init::call(0xb7410, &[CTX, name, 0, ok], &[]);
    if get::<u8>(ok) == 0 {
        return Err(io::Error::other("original campaign loader rejected status"));
    }
    let blob = alloc(bytes.len());
    copy(blob, &bytes);
    let file = alloc(48);
    put(file, [bytes.len(), blob, usize::MAX, 0, 0, 0]);
    string(name, &history_name);
    put(ok, 0u8);
    init::call(0x287b70, &[CTX, W, file, name], &[0, ok]);
    if get::<u8>(ok) == 0 {
        return Err(io::Error::other("original level loader rejected history"));
    }
    overworld::import_campaign(campaign);
    Ok(())
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.tmp", std::process::id()));
    let tmp = PathBuf::from(tmp);
    let mut f = fs::OpenOptions::new()
        .mode(0o600)
        .create_new(true)
        .write(true)
        .open(&tmp)?;
    let result = f
        .write_all(bytes)
        .and_then(|_| f.sync_all())
        .and_then(|_| fs::rename(&tmp, path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}
