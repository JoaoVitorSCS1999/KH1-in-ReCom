//! Sora in Riku's normal outfit (fork owner, 2026-12-23: "id lke to also implement riku normal suit to sora"): Sora keeps his head
//! and hair, the rest of his body is Re:CoM's own Riku.
//!
//! - Source (Checked (files)): `PLAYER/0101/PL0101.MDL`, its part with the textures `n_zz110_02` (top, belts, shoes) and
//!   `n_zz110_01` (skin, trousers, head), one bone per vertex, no second draw list. The weapon and the head are not taken.
//! - Fit: `sora_dark`'s, with this body's thickness ([`SHAPE`]).
//! - Straps and trouser tops: Riku's own bones under his hip and thighs, which Sora has not. The tops ([`ON_THIGH`]) go with the
//!   thighs, the straps' upper pieces with the hip. The straps' ends are on four bones this outfit leaves free ([`STRAPS`]) and hang
//!   from the hip toward the trouser top ([`motion`]): tied to the thigh, a lifted thigh folded them into the trousers.
//! - Skin: Riku's arms are painted in another tone; his skin's pixels are scaled to Sora's ([`tone`]).
//! - Output: player group [`GROUP`]: `.MDL`, `.RTM`, `.TXA`, `.ANN`.

use crate::ddd_hair::{extract, RTri};
use crate::mdl::{split_parts, MdlPart, MeshPacket, MeshVertex, RecomSkeleton, FMT_TEXTURED};
use crate::sora_dark::{assemble, corner, fit, group_files, is_head, picture, pictures, place, read, Neck, Shape};
use crate::texture::{decode_dds, Image};
use crate::vanitas::{add, carry, dot, inverse, mul, norm, sub, turn, Fit, P};
use crate::math::Aff;
use crate::{bad, Error, Result};
use kh1_formats::egs::{Archive, KeyTable};

/// The new player group (not in `Recom.hed`: checked by `group_files`).
pub const GROUP: u16 = 71;
/// Riku's group.
const RIKU: u16 = 101;
/// (his texture, ours).
const TEXTURES: [(&str, &str); 2] = [("n_zz110_02", "sr_riku_suit"), ("n_zz110_01", "sr_riku_skin")];
/// Sora's texture with his skin.
const SORA_SKIN: &str = "n_zz100_01";
/// From cross-sections of Sora's own model (`sora_dark`'s test `dumps_sora_himself`): thin arms, big hands and shoes, a straight waist.
const SHAPE: Shape = Shape {
    hips: 1.0, chest: 0.86, neck: 0.86, shoulder: 0.76, uparm: 0.62, foarm: 0.64, hand: 0.98,
    thigh_top: 0.94, thigh: 0.81, shin: 0.82, foot: 1.07, toe: 0.95, sole: 0.0,
    back: &[(0.84, 1.0), (0.87, 1.08), (0.9, 1.22), (0.93, 1.42), (0.96, 1.62), (0.99, 1.53), (1.02, 1.3), (1.05, 1.24), (1.085, 0.92), (1.11, 0.85), (1.135, 1.0)],
};
/// Riku's bones under his thigh (straps, trouser top, the fold over the knee).
const ON_THIGH: [&str; 5] = ["belt3", "belt4", "cuffs1", "cuffs2", "pants"];
/// A strap's end: Riku's bone, the thigh, Sora's bone that carries it, and on Riku at rest (left side) the lower edge of the strap's
/// upper piece and its tip. Checked (files).
type Strap = (&'static str, &'static str, &'static str, P, P);
const STRAPS: [Strap; 4] = [
    ("l_belt3", "l_femur", "l_cuffs1", [0.078, 0.855, 0.072], [0.08, 0.747, 0.083]),
    ("l_belt4", "l_femur", "l_cuffs2", [0.078, 0.855, -0.145], [0.08, 0.75, -0.18]),
    ("r_belt3", "r_femur", "r_cuffs1", [-0.078, 0.855, 0.072], [-0.08, 0.747, 0.083]),
    ("r_belt4", "r_femur", "r_cuffs2", [-0.078, 0.855, -0.145], [-0.08, 0.75, -0.18]),
];
/// How far a strap that has too much length stands off the trousers, for each metre too much. Assumption, from renders.
const STAND_OFF: f64 = 0.4;

/// The bone a vertex of Riku's bone `n` is placed with.
fn carrier(n: &str) -> String {
    match n.split_once('_') {
        Some((s @ ("l" | "r"), rest)) if ON_THIGH.contains(&rest) => format!("{s}_femur"),
        _ => n.into(),
    }
}

/// The corners two sets of triangles share, given each set's corners (place at rest, bone).
fn shared(a: &[(P, usize)], b: &[(P, usize)]) -> Vec<(P, usize)> {
    let mut out: Vec<(P, usize)> = Vec::new();
    for c in a {
        if b.iter().any(|x| same(x.0, c.0)) && !out.iter().any(|x| same(x.0, c.0)) {
            out.push(*c);
        }
    }
    out
}

fn away(a: P, b: P) -> f64 {
    dot(sub(a, b), sub(a, b))
}

fn same(a: P, b: P) -> bool {
    away(a, b) < 1e-8
}

/// The lower rim of Sora's neck: the corners his neck's triangles share with his trunk's (place at rest, bone).
fn lower_rim(fit: &Fit, list: &[MeshPacket]) -> Result<Vec<(P, usize)>> {
    let (mut neck, mut trunk) = (Vec::new(), Vec::new());
    for t in extract(list)? {
        let own = t.v.iter().all(|v| fit.tnames.get(v.bone()).is_some_and(|n| is_head(n)));
        (if own { &mut neck } else { &mut trunk }).extend(t.v.iter().map(|v| (fit.tw[v.bone()].point(v.pos().map(|x| x as f64)), v.bone())));
    }
    Ok(shared(&neck, &trunk))
}

/// Riku's body on Sora: his head, hair, neck and weapon left out. The edge his neck stood on is joined to `rim`, the lower rim of
/// Sora's own neck, corner to corner on the same bone: both have the same corners, millimetres apart. Two necks, one in the other,
/// showed (fork owner, 2026-12-23: "now  the whole neck is weird").
fn body(fit: &Fit, list: &[MeshPacket], rim: &[(P, usize)]) -> Result<Vec<RTri>> {
    let mut out = Vec::new();
    let (mut chest, mut neck) = (Vec::new(), Vec::new());
    for t in extract(list)? {
        let names = t.v.map(|v| fit.snames.get(v.bone()).copied().unwrap_or(""));
        if names.iter().any(|n| n.contains("hair") || n.starts_with("wep") || n.is_empty()) || names.iter().all(|n| *n == "head") {
            continue;
        }
        let gone = names.iter().all(|n| *n == "head" || on_neck(n));
        let tex = t.tex + 2;
        let mut v = t.v;
        for (v, n) in v.iter_mut().zip(names) {
            let p = fit.sw[v.bone()].point(v.pos().map(|x| x as f64));
            let (at, bone) = place(fit, &SHAPE, &carrier(n), p)?;
            let bone = STRAPS.iter().find(|s| s.0 == n).map_or(bone, |s| s.2.into());
            let bone = fit.ti(&bone)?;
            (if gone { &mut neck } else { &mut chest }).push((at, bone));
            *v = MeshVertex { q0: v.q0, ..corner(fit, v, at, bone, v.uv().unwrap_or([0.0; 2]), tex) };
        }
        if !gone {
            out.push(RTri { v, tex, ..t });
        }
    }
    let edge = shared(&chest, &neck);
    // each corner of the edge with the nearest of the rim; every one of the rim taken once
    let pairs: Vec<(P, (P, usize))> = edge
        .iter()
        .filter_map(|e| rim.iter().min_by(|a, b| away(a.0, e.0).total_cmp(&away(b.0, e.0))).map(|r| (e.0, *r)))
        .collect();
    if edge.len() < 6 || edge.len() != rim.len() || !rim.iter().all(|r| pairs.iter().filter(|p| same(p.1.0, r.0)).count() == 1) {
        return bad("Riku: the edge of his chest and Sora's neck do not have the same corners");
    }
    for t in &mut out {
        for v in &mut t.v {
            let p = fit.tw[v.bone()].point(v.pos().map(|x| x as f64));
            if let Some((_, (at, bone))) = pairs.iter().find(|x| same(x.0, p)) {
                *v = MeshVertex { q0: v.q0, ..corner(fit, v, *at, *bone, v.uv().unwrap_or([0.0; 2]), t.tex) };
            }
        }
    }
    Ok(out)
}

/// The textured part of Riku's model.
fn source(riku: &[u8]) -> Result<MdlPart> {
    let parts = split_parts(riku)?.iter().map(|p| MdlPart::parse_bytes(p)).collect::<Result<Vec<_>>>()?;
    let part = parts.into_iter().find(|p| p.textures.len() == 2).ok_or_else(|| Error::Format("Riku: no part with two textures".into()))?;
    if part.texture_names() != TEXTURES.map(|t| t.0) || part.list_b.is_some() {
        return bad("Riku: his body's textures or lists are not as expected");
    }
    Ok(part)
}

/// Sora's textured part.
fn own_part(mdl: &[u8]) -> Result<MdlPart> {
    let parts = split_parts(mdl)?.iter().map(|p| MdlPart::parse_bytes(p)).collect::<Result<Vec<_>>>()?;
    parts.into_iter().find(|p| p.list_a.first().is_some_and(|k| k.fmt == FMT_TEXTURED)).ok_or_else(|| Error::Format("Sora: no textured part".into()))
}

/// The group's model: `PL0001.MDL` with the body of `PL0101.MDL`.
pub fn model(mdl: &[u8], riku: &[u8]) -> Result<Vec<u8>> {
    let (sk, rk) = (RecomSkeleton::parse(mdl)?, RecomSkeleton::parse(riku)?);
    let fit = fit(&sk, &rk);
    let own = own_part(mdl)?;
    let list = body(&fit, &source(riku)?.list_a, &lower_rim(&fit, &own.list_a)?)?;
    if list.len() < 500 {
        return bad("Riku: no body in his model");
    }
    assemble(mdl, &sk, &fit, &list, &[], &TEXTURES.map(|t| t.1), Neck::Whole)
}

/// Sora's pack `ann` with the straps' ends: in every frame each turns about its upper piece toward its place on the trouser top,
/// at its own length; pulled further it follows, given slack it lies over the top.
pub fn motion(ann: &[u8], mdl: &[u8], riku: &[u8]) -> Result<Vec<u8>> {
    let (sk, rk) = (RecomSkeleton::parse(mdl)?, RecomSkeleton::parse(riku)?);
    let fit = fit(&sk, &rk);
    let rest = sk.rest_world();
    let hip = fit.ti("hip")?;
    let mut straps = Vec::new();
    for (_, thigh, carrier, top, tip) in STRAPS {
        straps.push((fit.ti(thigh)?, fit.ti(carrier)?, place(&fit, &SHAPE, "hip", top)?.0, place(&fit, &SHAPE, thigh, tip)?.0));
    }
    let mut pack = crate::ann::Ann::parse(ann)?;
    for slot in pack.slots.iter_mut() {
        let Some(c) = slot.clip.clone() else { continue };
        if c.bones as usize != sk.bones.len() {
            continue;
        }
        let mut rows = crate::tails::rows_of(&c);
        for f in 0..rows.len() {
            let w = crate::tails::world(&sk, &rows[f]);
            let moved = |b: usize| inverse(&rest[b]).mul(&w[b]);
            let hips = moved(hip);
            let back = inverse(&hips);
            let mut want = std::collections::HashMap::new();
            for &(thigh, carrier, top, tip) in &straps {
                // before the hips' motion
                let at = |p: P| back.point(moved(thigh).point(p));
                let (own, now) = (sub(tip, top), sub(at(tip), top));
                let (len, way) = (dot(own, own).sqrt(), dot(now, now).sqrt());
                let to = norm(now);
                let out = norm(sub(at(add(tip, [0.0, 0.0, tip[2].signum()])), at(tip)));
                let shift = add(mul(to, (way - len).max(0.0)), mul(out, (len - way).max(0.0) * STAND_OFF));
                let q = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|x| turn(x, norm(own), to));
                let link = Aff { r: q, t: add(sub(top, crate::math::vm(top, &q)), shift) };
                want.insert(carrier, rest[carrier].mul(&link).mul(&hips));
            }
            carry(&sk, &mut rows, f, &want);
        }
        slot.clip = Some(crate::riku_skin::encode_rows(&c, &rows));
    }
    Ok(pack.to_bytes())
}

/// Whether a pixel is painted as skin (his hair is grey, his trousers blue, the belts grey).
fn is_skin(c: &[u8; 4]) -> bool {
    let [r, g, b, _] = c.map(|x| x as i32);
    r > g + 20 && g > b && r > 70
}

fn on_arm(n: &str) -> bool {
    n.ends_with("arm") || n.ends_with("x_rot") || n.ends_with("hand") || n.contains("fing")
}

fn on_neck(n: &str) -> bool {
    matches!(n, "neck1" | "neck2" | "neck3")
}

/// The mean skin colour a model is painted with on some bones: at the middle of every triangle there that shows skin.
fn skin_of(part: &MdlPart, sk: &RecomSkeleton, tex: usize, img: &Image, on: fn(&str) -> bool) -> Result<[f64; 3]> {
    let mut found: Vec<[u8; 4]> = Vec::new();
    for t in extract(&part.list_a)? {
        if t.tex as usize != tex || !t.v.iter().all(|v| sk.bones.get(v.bone()).is_some_and(|b| on(&b.name))) {
            continue;
        }
        let uv = t.v.map(|v| v.uv().unwrap_or([0.0; 2]));
        let at = |k: usize, size: usize| ((uv.iter().map(|u| u[k] as f64).sum::<f64>() / 3.0).rem_euclid(1.0) * size as f64) as usize % size;
        let c = img.px[at(1, img.h) * img.w + at(0, img.w)];
        if is_skin(&c) {
            found.push(c);
        }
    }
    if found.len() < 10 {
        return bad("no skin found on the arms");
    }
    Ok([0, 1, 2].map(|k| found.iter().map(|c| c[k] as f64).sum::<f64>() / found.len() as f64))
}

/// Riku's texture with its skin scaled to Sora's tone.
fn tone(img: &mut Image, from: [f64; 3], to: [f64; 3]) {
    for c in img.px.iter_mut().filter(|c| is_skin(c)) {
        for k in 0..3 {
            c[k] = (c[k] as f64 * to[k] / from[k]).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// The colour of `img` at a corner of `t`, a little inside the triangle.
fn colour_at(img: &Image, t: &RTri, corner: usize) -> [f64; 3] {
    let uv = t.v.map(|v| v.uv().unwrap_or([0.0; 2]));
    let at = |k: usize, size: usize| {
        let mid = uv.iter().map(|u| u[k] as f64).sum::<f64>() / 3.0;
        ((uv[corner][k] as f64 * 0.9 + mid * 0.1).rem_euclid(1.0) * size as f64) as usize % size
    };
    let c = img.px[at(1, img.h) * img.w + at(0, img.w)];
    [c[0] as f64, c[1] as f64, c[2] as f64]
}

/// The skin of Riku's chest brought to the colour of Sora's neck where they are joined, fading out over the chest's first triangles:
/// a shadow is painted there under Riku's own jaw, and it ended in a hard line.
fn fade(img: &mut Image, fit: &Fit, chest: &[RTri], face: &Image, neck: &[RTri], rim: &[(P, usize)]) -> Result<()> {
    let place = |v: &MeshVertex| fit.tw[v.bone()].point(v.pos().map(|x| x as f64));
    let mut colours = Vec::new();
    for r in rim {
        let all: Vec<[f64; 3]> = neck.iter().flat_map(|t| (0..3).filter(|&k| same(place(&t.v[k]), r.0)).map(|k| colour_at(face, t, k))).collect();
        if all.is_empty() {
            return bad("Sora: no neck at its lower rim");
        }
        colours.push([0, 1, 2].map(|k| all.iter().map(|c| c[k]).sum::<f64>() / all.len() as f64));
    }
    let old = Image { w: img.w, h: img.h, px: img.px.clone() };
    // how far inside its triangle each pixel was painted from: the edges are painted a little over, the picture is filtered
    let mut done = vec![f64::MIN; img.px.len()];
    for t in chest {
        let mut by = [[0.0; 3]; 3];
        let mut any = false;
        for k in 0..3 {
            if let Some(i) = rim.iter().position(|r| same(r.0, place(&t.v[k]))) {
                by[k] = sub(colours[i], colour_at(&old, t, k));
                any = true;
            }
        }
        let q = t.v.map(|v| v.uv().unwrap_or([0.0; 2])).map(|u| [u[0] as f64 * img.w as f64, u[1] as f64 * img.h as f64]);
        let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
        if !any || area.abs() < 1e-9 {
            continue;
        }
        let span = |k: usize, max: usize| {
            let (a, b) = q.iter().fold((f64::MAX, f64::MIN), |m, p| (m.0.min(p[k]), m.1.max(p[k])));
            (a - 2.0).max(0.0) as usize..(((b + 2.0).max(0.0) as usize) + 1).min(max)
        };
        for y in span(1, img.h) {
            for x in span(0, img.w) {
                let p = [x as f64 + 0.5, y as f64 + 0.5];
                let part = |a: [f64; 2], b: [f64; 2]| ((b[0] - a[0]) * (p[1] - a[1]) - (p[0] - a[0]) * (b[1] - a[1])) / area;
                let w = [part(q[1], q[2]), part(q[2], q[0]), part(q[0], q[1])];
                let (i, inside) = (y * img.w + x, w.iter().copied().fold(f64::MAX, f64::min).min(0.0));
                if inside < -0.15 || inside <= done[i] || !is_skin(&old.px[i]) {
                    continue;
                }
                done[i] = inside;
                for k in 0..3 {
                    let add: f64 = (0..3).map(|c| w[c].clamp(0.0, 1.0) * by[c][k]).sum();
                    img.px[i][k] = (old.px[i][k] as f64 + add).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    Ok(())
}

/// The group's files, relative to the mod's `recom` root, all from the player's `Recom` archive.
pub fn build(arc: &Archive, keys: &KeyTable, sora_pack: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let (own, riku) = (read(arc, keys, 1, "MDL")?, read(arc, keys, RIKU, "MDL")?);
    let mdl = model(&own, &riku)?;
    let his = pictures(arc, keys, RIKU)?;
    let sora = pictures(arc, keys, 1)?;
    let part = own_part(&own)?;
    let skin = part.texture_names().iter().position(|n| n == SORA_SKIN).ok_or_else(|| Error::Format(format!("Sora: no texture {SORA_SKIN}")))?;
    let (sk, face) = (RecomSkeleton::parse(&own)?, decode_dds(picture(&sora, SORA_SKIN)?)?);
    let to = skin_of(&part, &sk, skin, &face, on_arm)?;
    let mut img = decode_dds(picture(&his, TEXTURES[1].0)?)?;
    let (his_part, rk) = (source(&riku)?, RecomSkeleton::parse(&riku)?);
    let from = skin_of(&his_part, &rk, 1, &img, on_arm)?;
    tone(&mut img, from, to);
    let fit = fit(&sk, &rk);
    let rim = lower_rim(&fit, &part.list_a)?;
    let neck: Vec<RTri> = extract(&part.list_a)?.into_iter().filter(|t| t.tex as usize == skin && t.v.iter().all(|v| fit.tnames.get(v.bone()).is_some_and(|n| is_head(n)))).collect();
    let chest: Vec<RTri> = body(&fit, &his_part.list_a, &rim)?.into_iter().filter(|t| t.tex == 3).collect();
    fade(&mut img, &fit, &chest, &face, &neck, &rim)?;
    let dds = [(TEXTURES[0].1, picture(&his, TEXTURES[0].0)?.to_vec()), (TEXTURES[1].1, crate::ddd_hair::dds_argb(&img))];
    group_files(arc, keys, GROUP, mdl, motion(sora_pack, &own, &riku)?, &dds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mdl::FMT_PLAIN;

    #[test]
    fn straps_go_with_the_thighs() {
        assert_eq!(carrier("l_cuffs1"), "l_femur");
        let mut used: Vec<&str> = STRAPS.iter().map(|s| s.2).collect();
        used.sort();
        used.dedup();
        assert_eq!(used.len(), STRAPS.len(), "a carrier each");
        assert_eq!(carrier("r_pants"), "r_femur");
        assert_eq!(carrier("l_belt1"), "l_belt1", "under the hip: `place` gives it to the hip");
        assert!(is_head("neck1"));
    }

    #[test]
    fn only_skin_is_toned() {
        let mut img = Image { w: 3, h: 1, px: vec![[200, 130, 100, 255], [40, 60, 150, 255], [120, 115, 140, 255]] };
        tone(&mut img, [200.0, 130.0, 100.0], [220.0, 160.0, 120.0]);
        assert_eq!(img.px, vec![[220, 160, 120, 255], [40, 60, 150, 255], [120, 115, 140, 255]]);
    }

    /// Owner's install (`RECOM_GAME`): the group builds; `RIKU_OUT`: posed triangles and the toned texture, for renders.
    #[test]
    fn builds_sora_in_rikus_outfit() {
        let Ok(g) = std::env::var("RECOM_GAME") else { return };
        let g = std::path::PathBuf::from(g);
        let keys = crate::install::keys(&g).unwrap();
        let arc = crate::install::recom_archive(&g).unwrap();
        let own = std::env::var("RIKU_PACK").ok().map_or_else(|| read(&arc, &keys, 1, "ANN").unwrap(), |p| std::fs::read(p).unwrap());
        let files = build(&arc, &keys, &own).unwrap();
        let mdl = &files[0].1;
        crate::mdl::Mdl::parse(mdl).unwrap();
        assert!(!mdl.windows(8).any(|w| w == b"n_zz100_" || w == b"n_zz110_"), "no texture name shared with Sora or Riku");
        let parts: Vec<MdlPart> = split_parts(mdl).unwrap().iter().map(|p| MdlPart::parse_bytes(p).unwrap()).collect();
        assert_eq!(parts[0].texture_names().len(), 4);
        assert!(parts.iter().filter(|p| p.list_a[0].fmt == FMT_PLAIN).all(|p| p.list_b.is_none()));
        let sk = RecomSkeleton::parse(mdl).unwrap();
        let mut tris = extract(&parts[0].list_a).unwrap();
        tris.extend(extract(parts[0].list_b.as_deref().unwrap_or_default()).unwrap());
        eprintln!("triangles {}, plain vertices {}", tris.len(), parts[1].list_a.iter().map(|k| k.verts.len()).sum::<usize>());
        crate::sora_dark::dump(&sk, &crate::ann::Ann::parse(&files[1].1).unwrap(), &tris, "RIKU");
        if let Ok(out) = std::env::var("RIKU_OUT") {
            let (_, hd) = kh1_formats::egs::decode_entry_full(&keys, &files[2].1).unwrap();
            for (_, n) in TEXTURES {
                std::fs::write(format!("{out}/{n}.dds"), picture(&hd, n).unwrap()).unwrap();
            }
        }
    }
}
