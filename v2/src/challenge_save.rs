// Authenticate the retail files in the player's workspace.
use super::*;

// Bind both retail files and the scene to this challenge. Authenticate the same
// buffers that the guest parses; reopening either file would allow a race.
fn retail_tag(scene: &str, status: &[u8], history: &[u8]) -> [u8; 32] {
    let mut msg = scene.as_bytes().to_vec();
    msg.extend_from_slice(&Sha256::digest(status));
    msg.extend_from_slice(&Sha256::digest(history));
    mac(b"sinking-star/challenge/retail/v1\0", &msg)
}
pub unsafe fn save(scene: &str, dir: &Path) -> io::Result<()> {
    let files = retail_save::serialize(scene)?;
    files.write(scene, dir)?;
    retail_save::write_atomic(
        &dir.join(format!("{scene}.challenge")),
        &retail_tag(scene, &files.status, &files.history),
    )
}
pub unsafe fn load(scene: &str, dir: &Path) -> io::Result<()> {
    let status = fs::read(dir.join("Status.sokoban_status"))?;
    let history = fs::read(dir.join(format!("{scene}.history")))?;
    if fs::read(dir.join(format!("{scene}.challenge")))? != retail_tag(scene, &status, &history) {
        return Err(io::Error::other("invalid challenge save"));
    }
    retail_save::load_bytes(scene, status, history)
}
