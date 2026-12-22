//! Riku's magics with DDD's pictures: in his story the EFFECT table's rows of the magics name his own copies
//! (`kh1_recom_assets::ddd_fx`), in Sora's they name the game's files again. The table is `0x1407EBF38` ->
//! `{u16 group, u16 type, u32 0, char* path}` rows, ended by group `0xFFFF` (Checked (exe)). A group already loaded
//! keeps what it loaded; the story changes only through the title, which unloads them.

use super::movement::rd;
use super::log;
use kh1_recom_assets::ddd_fx::{copy_path, recom_path, MAGIC_GROUPS};
use std::ffi::CString;
use std::path::Path;
use std::sync::OnceLock;

/// See [`apply`].
const ENABLED: bool = false;
/// The pointer to the EFFECT table.
const TABLE_PTR: u64 = 0x1407EBF38;
/// The type of an `.EFF` row.
const EFF_TYPE: u16 = 0xE;

/// (Group, our path), for the copies on disk. Leaked once: the game keeps the pointer.
static COPIES: OnceLock<Vec<(u16, CString)>> = OnceLock::new();

/// Notes which copies the asset step placed under `dir` (the mod's `recom` folder).
pub fn preload(dir: &Path) {
    let found = MAGIC_GROUPS
        .iter()
        .filter(|&&g| dir.join("raw").join(copy_path(g)).is_file())
        .filter_map(|&g| Some((g, CString::new(copy_path(g)).ok()?)))
        .collect::<Vec<_>>();
    log(&format!("ddd effects: {} of Riku's magic files on disk", found.len()));
    let _ = COPIES.set(found);
}

/// Points the magics' rows at Riku's copies (`riku`) or back at the game's files.
///
/// # Safety
/// `b` is the running image's base; main thread, before the groups are queued.
pub unsafe fn apply(b: usize, riku: bool) {
    // Off: naming the copies crashed the game as the battle set loaded (2026-12-13, 0xC0000005, exe 0x1402A4553).
    // Not before the cause is known.
    if !ENABLED {
        return;
    }
    let Some(copies) = COPIES.get().filter(|c| !c.is_empty()) else { return };
    static RECOM: OnceLock<Vec<(u16, usize)>> = OnceLock::new();
    let table: usize = rd(super::va(b, TABLE_PTR));
    if table == 0 {
        return;
    }
    let rows = || (0..1024usize).map(move |i| table + 16 * i).take_while(|&at| unsafe { rd::<u16>(at) } != 0xFFFF);
    // The game's own pointers, read before the first change, each checked to name the file expected.
    let recom = RECOM.get_or_init(|| {
        rows()
            .filter(|&at| rd::<u16>(at + 2) == EFF_TYPE && copies.iter().any(|c| c.0 == rd::<u16>(at)))
            .filter_map(|at| {
                let (g, p) = (rd::<u16>(at), rd::<usize>(at + 8));
                let want = recom_path(g);
                let is = p != 0 && std::slice::from_raw_parts(p as *const u8, want.len()) == want.as_bytes();
                is.then_some((g, p))
            })
            .collect()
    });
    let mut changed = 0;
    for at in rows() {
        let g: u16 = rd(at);
        if rd::<u16>(at + 2) != EFF_TYPE {
            continue;
        }
        let (Some(game), Some(ours)) = (recom.iter().find(|r| r.0 == g), copies.iter().find(|c| c.0 == g)) else { continue };
        let want = if riku { ours.1.as_ptr() as usize } else { game.1 };
        let now: usize = rd(at + 8);
        if now != want && super::hook::patch(at + 8, &now.to_le_bytes(), &want.to_le_bytes(), "EFFECT row name") {
            changed += 1;
        }
    }
    if changed > 0 {
        log(&format!("ddd effects: {changed} magic rows now name {}", if riku { "Riku's DDD copies" } else { "the game's files" }));
    }
}
