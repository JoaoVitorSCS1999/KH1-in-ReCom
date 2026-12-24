//! DDD's effect pictures on the effects Riku's KH1 spells already play (his own `EF1500.EFF`).
//!
//! DDD's particle programs (`effect/magic/ex/bin/*.fep`) have no reader, so the programs stay Re:CoM's and only their
//! pictures change: the shared textures of DDD's `effect/resident/bin/resident.frr` (grey, `.dds`), each painted in the
//! colour of the picture it replaces. Only pictures with the same layout are swapped: an animated sprite sheet's cells
//! would not match. Everything is read from the player's install (or their local cache), nothing ships with the mod.
//! Dark Riku loads the same file, so his effects change with Riku's.

use crate::texture::{decode_dds, Image};
use crate::{bad, Result};
use kh1_formats::egs::{Archive, KeyTable};
use std::path::Path;

/// Riku's effect file.
pub const EFF_PATH: &str = "EFFECT/1500/EF1500.EFF";
const RESIDENT: &str = "effect/resident/bin/resident.frr";

/// (Re:CoM's picture, DDD's picture, turned a quarter: DDD's lightning runs down, Re:CoM's across).
const SWAPS: [(&str, u8, bool); 20] = [
    // the light rays
    ("ex_1580_dpx47450", 7, false),
    ("ex_1580_dpx94f90", 7, false),
    // the burst
    ("ex_1580_dpx1c6c0", 8, false),
    ("ex_1580_dpx540b0", 8, false),
    ("ex_1580_dpxaea30", 8, false),
    // the flame streaks
    ("ex_1580_dpx4b870", 1, false),
    ("ex_1580_dpx5d8c0", 1, false),
    ("ex_1580_dpx73f20", 1, false),
    ("ex_1580_dpxc5ad0", 1, false),
    // the rippling light
    ("ex_1580_dpx182a0", 28, false),
    ("ex_1580_dpx78340", 28, false),
    ("ex_1580_dpxc9ef0", 28, false),
    ("ex_1580_dpxdcd50", 28, false),
    ("ex_1580_dpxefb90", 28, false),
    ("dark_faiga_dpx1a360", 28, false),
    // the lightning
    ("ex_1580_dpx20ae0", 3, true),
    ("ex_1580_dpxa4430", 3, true),
    ("ex_1580_dpxdf170", 3, true),
    ("ex_1580_dpxc0290", 3, true),
    ("dark_faiga_dpx13b20", 3, false),
];

/// The seven magics' effect groups that have pictures (Fire and its reflected form, Blizzard, Thunder, Cure, Gravity,
/// Aero). They are Sora's too, so Riku gets copies ([`copy_path`]) the DLL points the game at in his story only. Stop's
/// pictures (clock numerals, a sphere) have no DDD match.
pub const MAGIC_GROUPS: [u16; 9] = [2000, 2003, 2010, 2013, 2020, 2023, 2030, 2040, 2060];

/// Re:CoM's effect file of `group`.
pub fn recom_path(group: u16) -> String {
    format!("EFFECT/{group:04}/EF{group:04}.EFF")
}

/// Riku's copy of it.
pub fn copy_path(group: u16) -> String {
    format!("EFFECT/{group:04}/RK{group:04}.EFF")
}

/// The pictures of the magics' files, as [`SWAPS`].
const MAGIC_SWAPS: [(&str, u8, bool); 16] = [
    // Fire: the rippling light and the 4 x 4 flame frames (the same grid on both)
    ("fire_all_dpx13220", 28, false),
    ("fire_all_dpx16a60", 16, false),
    ("firere_dpx2f60", 1, false),
    // Blizzard: streaks, water, and the snowflake as DDD's ice crystal
    ("bliz_all_dpx10940", 2, false),
    ("bliz_all_dpxa100", 28, false),
    ("bliz_all_dpx12d60", CRYSTAL, false),
    ("blizzardre_dpx2280", 1, false),
    ("blizzardre_dpxbee0", CRYSTAL, false),
    // Thunder: the bolts
    ("_thunder_all_dpx147a0", 3, false),
    ("_thunder_all_dpxd720", 3, true),
    ("thunderre_dpx13bc0", 3, false),
    ("thunderre_dpx5b40", 1, false),
    // Cure, Gravity, Aero: the light and smoke
    ("cure_all_dpx11240", 28, false),
    ("cure_all_dpx18700", 28, false),
    ("grav_all_dpx11890", 26, false),
    ("airo_all_dpx16130", 26, false),
];
/// DDD's ice and rock sheet: its first cell (4 x 2) is a crystal.
const CRYSTAL: u8 = 20;

/// The DDD pictures [`SWAPS`] uses, by number, from the install at `game` or else from `cache`; written to `cache` when
/// `store` is set.
fn pictures(game: &Path, cache: Option<&Path>, store: bool, keys: &KeyTable) -> Result<Vec<(u8, Image)>> {
    let mut wanted: Vec<u8> = SWAPS.iter().chain(&MAGIC_SWAPS).map(|s| s.1).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let name = |n: u8| format!("-{n}.dds");
    let file = |n: u8| format!("fx{n}.dds");
    let mut found: Vec<(u8, Vec<u8>)> = Vec::new();
    for a in crate::ddd::ARCHIVES {
        let hed = game.join("Image").join("dt").join(format!("{a}.hed"));
        if !hed.is_file() {
            continue;
        }
        let arc = Archive::open(&hed)?;
        let Some(e) = arc.find(RESIDENT) else { continue };
        let (_, assets) = kh1_formats::egs::decode_entry_full(keys, &arc.read_raw_entry(e)?)?;
        found = wanted.iter().filter_map(|&n| assets.iter().find(|x| x.name == name(n)).map(|x| (n, x.data.clone()))).collect();
        break;
    }
    if found.len() != wanted.len() {
        let Some(c) = cache else { return bad("DDD: the shared effect textures were not read") };
        found = wanted.iter().map(|&n| Ok((n, std::fs::read(c.join(file(n)))?))).collect::<Result<_>>()?;
    } else if let (Some(c), true) = (cache, store) {
        for (n, data) in &found {
            crate::ddd::keep(c, &file(*n), data)?;
        }
    }
    found.into_iter().map(|(n, d)| Ok((n, decode_dds(&d)?))).collect()
}

/// `src` (grey) drawn at `dst`'s size in the colour of `dst`'s bright texels; `dst`'s alpha stays when it is opaque.
fn paint(dst: &Image, src: &Image, turn: bool, crystal: bool) -> Image {
    let mut sum = [0u64; 3];
    for p in &dst.px {
        // by brightness and alpha: the colour under clear texels is not seen (the snowflake's is red)
        let weight = p[0].max(p[1]).max(p[2]) as u64 * p[3] as u64;
        for k in 0..3 {
            sum[k] += p[k] as u64 * weight;
        }
    }
    let top = sum.iter().copied().max().unwrap_or(0).max(1) as f64;
    let tint = sum.map(|s| s as f64 / top);
    let tint = { let _ = tint; [1.0, 0.0, 1.0] }; // TEMPORARY colour test: magenta. Do not commit.
    let opaque = dst.px.iter().all(|p| p[3] == 255);
    let mut px = Vec::with_capacity(dst.w * dst.h);
    for y in 0..dst.h {
        for x in 0..dst.w {
            let (u, v) = ((x as f64 + 0.5) / dst.w as f64, (y as f64 + 0.5) / dst.h as f64);
            // Turned: across the picture reads down DDD's first bolt (its left half).
            let (u, v) = if turn { (v * 0.5, u) } else { (u, v) };
            // The crystal fills the picture's left half (where the snowflake is), the rest stays empty.
            let outside = crystal && u >= 0.5;
            let (u, v) = if crystal { ((u * 2.0).min(1.0) * 0.25, v * 0.5) } else { (u, v) };
            let (fx, fy) = ((u * src.w as f64 - 0.5).max(0.0), (v * src.h as f64 - 0.5).max(0.0));
            let (x0, y0) = ((fx as usize).min(src.w - 1), (fy as usize).min(src.h - 1));
            let (x1, y1) = ((x0 + 1).min(src.w - 1), (y0 + 1).min(src.h - 1));
            let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
            let at = |k: usize| {
                let s = |x: usize, y: usize| src.px[y * src.w + x][k] as f64;
                (s(x0, y0) * (1.0 - tx) + s(x1, y0) * tx) * (1.0 - ty) + (s(x0, y1) * (1.0 - tx) + s(x1, y1) * tx) * ty
            };
            let alpha = if outside { 0.0 } else { at(3) };
            let mut out = [0u8; 4];
            for k in 0..3 {
                out[k] = (at(k) * alpha / 255.0 * tint[k]).round() as u8;
            }
            out[3] = if opaque { 255 } else { alpha.round() as u8 };
            px.push(out);
        }
    }
    Image { w: dst.w, h: dst.h, px }
}

/// An uncompressed A8R8G8B8 DDS (a form the game's loader takes, `0x1402D9760`).
fn dds_argb(img: &Image) -> Vec<u8> {
    let mut d = vec![0u8; 128];
    d[..4].copy_from_slice(b"DDS ");
    let mut put = |at: usize, v: u32| d[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(4, 124);
    put(8, 0x100F);
    put(12, img.h as u32);
    put(16, img.w as u32);
    put(20, img.w as u32 * 4);
    put(76, 32);
    put(80, 0x41);
    put(88, 32);
    put(92, 0x00FF_0000);
    put(96, 0x0000_FF00);
    put(100, 0x0000_00FF);
    put(104, 0xFF00_0000);
    put(108, 0x1000);
    for p in &img.px {
        d.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
    }
    d
}

/// One of the game's effect files as a raw PKG entry with DDD's pictures for `swaps`.
fn swapped(recom: &Archive, keys: &KeyTable, path: &str, swaps: &[(&str, u8, bool)], pictures: &[(u8, Image)]) -> Result<(Vec<u8>, usize)> {
    let Some(e) = recom.find(path) else { return bad(format!("{path} not in Recom.hed")) };
    let raw = recom.read_raw_entry(e)?;
    let date = i32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]);
    let (data, mut assets) = kh1_formats::egs::decode_entry_full(keys, &raw)?;
    let mut count = 0;
    for a in &mut assets {
        let Some(&(_, n, turn)) = swaps.iter().find(|s| a.name == format!("{}.dds", s.0)) else { continue };
        let Some((_, src)) = pictures.iter().find(|p| p.0 == n) else { continue };
        a.data = dds_argb(&paint(&decode_dds(&a.data)?, src, turn, n == CRYSTAL));
        count += 1;
    }
    Ok((kh1_formats::egs::build_plain_entry(&data, &assets, date)?, count))
}

/// The files to write (path, raw entry) and how many pictures changed: Riku's own effect file, and his copies of the
/// magics' files.
pub fn build(recom: &Archive, keys: &KeyTable, ddd_game: &Path, cache: Option<&Path>, store: bool) -> Result<(Vec<(String, Vec<u8>)>, usize)> {
    let pictures = pictures(ddd_game, cache, store, keys)?;
    let (entry, mut total) = swapped(recom, keys, EFF_PATH, &SWAPS, &pictures)?;
    let mut files = vec![(EFF_PATH.to_string(), entry)];
    for g in MAGIC_GROUPS {
        let (entry, n) = swapped(recom, keys, &recom_path(g), &MAGIC_SWAPS, &pictures)?;
        if n > 0 {
            files.push((copy_path(g), entry));
            total += n;
        }
    }
    Ok((files, total))
}
