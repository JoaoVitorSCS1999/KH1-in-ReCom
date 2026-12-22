//! DDD Riku's PAM v2 clips and PMO v4 skeleton, read from the player's 2.8 install, as the source of
//! Riku's cast and Block motions (0.199.0). KH 2.8 is separate from the 1.5+2.5 collection, so this
//! needs the DDD game folder passed explicitly (`--ddd-game`).
//!
//! Formats (the workspace's `knowledge/DDD/ddd-riku-animations.md`, Checked (files) on the owner's
//! install against `OpenKh@41ac7b5` `OpenKh.Ddd/PmoV4.cs`, `Pam.cs`):
//! - the archives `Image/dt/kh3d_{first,second,third,fourth}.hed` + `.pkg` are the 2.8 layout and
//!   cipher (`kh1_formats::egs`, the keys the step already has), the same as KH1's;
//! - **ARC** (not used by the mod: DDD's files come out of the PKG entry as plain files);
//! - **PAM** version 2 ([`crate::pam::parse_pam`] reads both versions): `u32 name offset` + 8 zero
//!   bytes per entry; names are 3 digits (`"315"`); dummy entries have offset 0;
//! - the **PMO** v4 skeleton (`p_ex020.pmo`, 44 bones, the same `BON\0` block of 160-byte bones as
//!   other PMOs': [`crate::pam::parse_skeleton`]).
//!
//! Nothing of the game is in this file: the step reads the player's files.

use crate::pam::PamClip;
use crate::mdl::RecomSkeleton;
use crate::{bad, Result};
use std::path::Path;

/// DDD's archives.
pub const ARCHIVES: [&str; 4] = ["kh3d_first", "kh3d_second", "kh3d_third", "kh3d_fourth"];
/// DDD Riku's model (his PMO v4 skeleton, 44 bones).
pub const MODEL: &str = "chara/pc/p_ex02/mig/0/bin/p_ex020.pmo";
/// The packs the mod reads: the ground / air thrust cast (`315`, `316`: Fire and Blizzard),
/// the ground / air self cast (`317`, `318`: Thunder, Cure, Gravity, Stop), and the Guard
/// (`220` ground, `221` air). These are in `p_ex02_000.pam` (in `kh3d_third`).
pub const PACKS: [&str; 1] = ["chara/pc/p_ex02/anm/rt/bin/p_ex02_000.pam"];
/// DDD Riku's Guard clip names.
pub const GUARD_GROUND: &str = "220";
pub const GUARD_AIR: &str = "221";

/// Reads `name` from whichever DDD archive holds it.
pub fn read(game: &Path, keys: &kh1_formats::egs::KeyTable, name: &str) -> Result<Vec<u8>> {
    for a in ARCHIVES {
        let hed = game.join("Image").join("dt").join(format!("{a}.hed"));
        if !hed.is_file() {
            continue;
        }
        let arc = kh1_formats::egs::Archive::open(&hed)?;
        if arc.find(name).is_some() {
            return Ok(arc.read(keys, name)?);
        }
    }
    bad(format!("DDD: {name} in none of the kh3d archives"))
}

/// `name` from the player's DDD install, or else from `cache` (the player's own copy, kept by an earlier build;
/// never shipped with the mod).
fn from_game_or_cache(game: &Path, cache: Option<&Path>, keys: &kh1_formats::egs::KeyTable, name: &str) -> Result<Vec<u8>> {
    read(game, keys, name).or_else(|e| match cache.map(|c| c.join(file_name(name))) {
        Some(f) if f.is_file() => Ok(std::fs::read(f)?),
        _ => Err(e),
    })
}

fn file_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Keeps `data` in the player's local cache.
pub(crate) fn keep(cache: &Path, name: &str, data: &[u8]) -> Result<()> {
    std::fs::create_dir_all(cache)?;
    std::fs::write(cache.join(file_name(name)), data)?;
    Ok(())
}

/// DDD Riku's PMO v4 skeleton and the clips of [`PACKS`] (`315`..`318`, `220`, `221`), from the install at
/// `game` or from `cache`. What was read is written to `cache` when `store` is set.
pub fn read_ddd(game: &Path, cache: Option<&Path>, store: bool, keys: &kh1_formats::egs::KeyTable) -> Result<(RecomSkeleton, Vec<PamClip>)> {
    let model = from_game_or_cache(game, cache, keys, MODEL)?;
    let sk = crate::pam::parse_skeleton(&model)?;
    let mut clips = Vec::new();
    let mut packs = Vec::new();
    for p in PACKS {
        let data = from_game_or_cache(game, cache, keys, p)?;
        clips.extend(crate::pam::parse_pam(&data)?);
        packs.push((p, data));
    }
    for n in ["315", "316", "317", "318", GUARD_GROUND, GUARD_AIR] {
        let Some(c) = clips.iter().find(|c| c.name == n) else { return bad(format!("DDD Riku: no clip {n}")) };
        if c.bones.len() != sk.bones.len() {
            return bad(format!("DDD Riku: clip {n} has {} bones, his skeleton {}", c.bones.len(), sk.bones.len()));
        }
    }
    if let (Some(c), true) = (cache, store) {
        keep(c, MODEL, &model)?;
        for (p, data) in &packs {
            keep(c, p, data)?;
        }
    }
    Ok((sk, clips))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install;
    use std::path::PathBuf;

    fn game_path() -> Option<PathBuf> {
        std::env::var_os("RECOM_GAME").map(Into::into)
    }
    fn ddd_game_path() -> Option<PathBuf> {
        std::env::var_os("DDD_GAME").map(Into::into).or_else(|| std::env::var_os("KH28_GAME").map(Into::into))
    }

    #[test]
    fn reads_ddd_model_and_clips() {
        let Some(g) = game_path() else { return };
        let keys = install::keys(&g).unwrap();
        let Some(ddd_game) = ddd_game_path() else { eprintln!("no --ddd-game"); return };
        let (sk, clips) = read_ddd(&ddd_game, None, false, &keys).unwrap();
        assert_eq!(sk.bones.len(), 44, "DDD Riku has 44 bones");
        for n in ["315", "316", "317", "318", GUARD_GROUND, GUARD_AIR] {
            let c = clips.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("no clip {n}"));
            assert_eq!(c.bones.len(), 44, "clip {n} has 44 bones");
            assert_eq!(c.fps, 30, "clip {n} is 30 fps");
        }
        eprintln!("DDD Riku: {} clips read", clips.len());
    }
}