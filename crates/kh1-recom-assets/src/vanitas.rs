//! Sora in Vanitas's attire (fork owner, 2026-12-13: "no mod de kh recom, quero implementar a roupa do Vanitas pro Sora"; "mas e
//! roupa é para o SORA!"): Sora keeps his head and hair, the rest of his body is BBS FM's Vanitas, on Sora's own skeleton.
//!
//! - Source (Checked (files, render)): `chara/high/h10ex/00/h10ex00.pmo` (`bbs_fourth`; PMO v1, 92 bones), its texture 2
//!   (`h10ex00`, HD asset `-2.dds`). Textures 0 / 1 are the helmet and the keyblade: not taken.
//! - Target: Re:CoM `PLAYER/0001/PL0001.MDL` (part 0 textured, part 1 untextured). Both keep only their triangles whose corners
//!   are all on the head, neck or hair bones; Vanitas's body is added, one bone per vertex (as `PL0001`'s own).
//! - Fit (Assumption, the renders are the check): a source vertex follows its dominant bone's segment onto Sora's segment of the
//!   same role (length scaled, thickness [`GIRTH`]); the coat skirt (Sora has no coat) hangs from the hip and, lower, from his
//!   trouser flaps (`*_cuffs*`), so it moves with the legs.
//! - Output: a new player group [`GROUP`]: `.MDL`, `.RTM`, and its own `.ANN` (Sora's pack with the skirt's motion, [`skirt`]).

use crate::bbs_hair::{parse_pmo, Pmo, PmoVert};
use crate::ddd_hair::{extract, max_vertices, pack, Seg};
use crate::math::{Aff, M3};
use crate::mdl::{join_parts, split_parts, MdlPart, MeshVertex, RecomSkeleton, FMT_PLAIN, FMT_TEXTURED};
use crate::{bad, Error, Result};
use std::path::Path;

/// The new player group (not in `Recom.hed`: checked by [`build`]).
pub const GROUP: u16 = 61;
/// The source model.
pub const MODEL: &str = "chara/high/h10ex/00/h10ex00.pmo";
const ATLAS_ASSET: &str = "-2.dds";
const SOURCE_TEXTURE: &str = "h10ex00";
/// The atlas's name in Re:CoM.
pub const TEXTURE: &str = "sr_vanitas";
/// Thickness scale of the hips, legs and boots (Sora's thigh joint 0.79 / Vanitas's 0.879).
pub const GIRTH: f64 = 0.9;
/// Thickness of the chest and of the arms and hands: Vanitas's adult muscles read as lumps on Sora (fork owner, 2026-12-13:
/// "o modelo ta todo calombado").
pub const CHEST_GIRTH: f64 = 0.83;
/// See [`CHEST_GIRTH`].
pub const ARM_GIRTH: f64 = 0.76;
/// The furthest a thigh or the wind turns a strip forward / backward (degrees).
const PUSH: (f64, f64) = (60.0, 55.0);
/// The wind's drag: degrees per metre a second, and its most.
const WIND: (f64, f64) = (8.0, 34.0);
/// The standing sway (degrees).
const SWAY: f64 = 3.0;
/// The strips' spring: natural frequency (Hz), damping ratio.
const SPRING: (f64, f64) = (2.4, 0.28);
/// The legs' radius for the coat (thigh, shin), in metres, with its clearance.
const LEG: (f64, f64) = (0.095, 0.075);
/// Front thigh vertices above this source height are the straps' (the hip joint is at 0.879).
const STRAPS_ABOVE: f64 = 0.79;
/// And below this height, this far from the middle: the upper ends and the buckle stay on the hips.
const STRAPS_BELOW: f64 = 0.915;
const STRAPS_APART: f64 = 0.03;

pub(crate) type P = [f64; 3];

pub(crate) fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub(crate) fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub(crate) fn mul(a: P, k: f64) -> P {
    a.map(|x| x * k)
}
pub(crate) fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P, b: P) -> P {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn norm(a: P) -> P {
    mul(a, 1.0 / dot(a, a).sqrt().max(1e-9))
}

/// `v` turned by the rotation that takes the unit vector `from` to the unit vector `to`.
pub(crate) fn turn(v: P, from: P, to: P) -> P {
    let c = dot(from, to);
    if c < -0.99 {
        return mul(v, -1.0);
    }
    let k = cross(from, to);
    add(add(mul(v, c), cross(k, v)), mul(k, dot(k, v) / (1.0 + c)))
}

/// Where a source vertex goes and which of Sora's bones carries it.
pub(crate) struct Fit<'a> {
    pub(crate) sw: Vec<Aff>,
    pub(crate) snames: Vec<&'a str>,
    pub(crate) tw: Vec<Aff>,
    pub(crate) tnames: Vec<&'a str>,
}

impl Fit<'_> {
    pub(crate) fn s(&self, n: &str) -> Result<P> {
        self.snames.iter().position(|x| *x == n).map(|i| self.sw[i].t).ok_or_else(|| Error::Format(format!("Vanitas: no bone {n}")))
    }
    pub(crate) fn ti(&self, n: &str) -> Result<usize> {
        self.tnames.iter().position(|x| *x == n).ok_or_else(|| Error::Format(format!("Vanitas: Sora has no bone {n}")))
    }
    pub(crate) fn t(&self, n: &str) -> Result<P> {
        Ok(self.tw[self.ti(n)?].t)
    }

    /// `p` moved from the source segment `a → b` onto Sora's `ta → tb`.
    pub(crate) fn segment(&self, p: P, a: &str, b: &str, ta: &str, tb: &str, girth: f64) -> Result<P> {
        let (a, b, ta, tb) = (self.s(a)?, self.s(b)?, self.t(ta)?, self.t(tb)?);
        let (ds, dt) = (norm(sub(b, a)), norm(sub(tb, ta)));
        let len = |x: P| dot(x, x).sqrt();
        let k = len(sub(tb, ta)) / len(sub(b, a)).max(1e-9);
        let d = sub(p, a);
        let along = dot(d, ds);
        let scaled = add(mul(d, girth), mul(ds, along * (k - girth)));
        Ok(add(ta, turn(scaled, ds, dt)))
    }

    /// The trunk and the skirt: one scale about the hips.
    fn hips(&self, p: P) -> Result<P> {
        let a = self.s("koshi")?;
        let ta = [0.0, self.t("r_femur")?[1] + GIRTH * (a[1] - self.s("R_momo")?[1]), self.t("hip")?[2]];
        Ok(add(ta, mul(sub(p, a), GIRTH)))
    }

    /// The trunk, hips to head: one continuous map (heights between the joints, the same for every trunk bone), so the chest
    /// has no steps where one bone's weight ends.
    fn trunk(&self, p: P) -> Result<P> {
        let marks = [("koshi", "hip", GIRTH), ("mune", "chest1", CHEST_GIRTH), ("kubi", "neck3", CHEST_GIRTH), ("atama", "head", CHEST_GIRTH)];
        let mut at = Vec::with_capacity(4);
        for (s, t, g) in marks {
            let (s, t) = (self.s(s)?, self.t(t)?);
            at.push((s[1], t[1], g, t[2] - g * s[2]));
        }
        if p[1] <= at[0].0 {
            return self.hips(p);
        }
        let i = (0..at.len() - 1).find(|&i| p[1] <= at[i + 1].0).unwrap_or(at.len() - 2);
        let (a, b) = (at[i], at[i + 1]);
        let u = (p[1] - a.0) / (b.0 - a.0);
        let mix = |x: f64, y: f64| x + (y - x) * u.clamp(0.0, 1.0);
        let g = mix(a.2, b.2);
        Ok([p[0] * g, a.1 + (b.1 - a.1) * u, p[2] * g + mix(a.3, b.3)])
    }

    /// Source bone `n`, position `p` → (position on Sora at rest, Sora's bone).
    fn place(&self, n: &str, p: P) -> Result<(P, usize)> {
        let (side, rest) = match n.split_once('_') {
            Some(("L", r)) => ("l", r),
            Some(("R", r)) => ("r", r),
            _ => ("", n),
        };
        let u = side.to_uppercase();
        let s = |x: &str| format!("{u}_{x}");
        let t = |x: &str| format!("{side}_{x}");
        let seg = |a: &str, b: &str, ta: &str, tb: &str| self.segment(p, a, b, ta, tb, GIRTH);
        let arm = |a: &str, b: &str, ta: &str, tb: &str| self.segment(p, a, b, ta, tb, ARM_GIRTH);
        // The crossed straps under the belt, their clasps and the thigh tops under them: resting where the hips put them, so
        // the X keeps its shape; their lower part rides the thigh, so a raised leg carries them instead of passing through
        // (fork owner: "o cinto em X ainda está atravessand pernas").
        if (rest == "momo" || rest == "koshi" || rest == "belt" || rest.starts_with("sktA")) && p[1] > STRAPS_ABOVE && p[1] < STRAPS_BELOW && p[2] > 0.02 && p[0].abs() > STRAPS_APART {
            let leg = if p[0] > 0.0 { "l_femur" } else { "r_femur" };
            return Ok((self.hips(p)?, self.ti(leg)?));
        }
        let (q, bone) = match rest {
            "kata" => (arm(&s("kata"), &s("ude1"), &t("collar"), &t("uparm"))?, t("collar")),
            "ude1" => (arm(&s("ude1"), &s("ude2"), &t("uparm"), &t("foarm"))?, t("uparm")),
            // the elbow's helper bone carries both sides of the elbow: a vertex goes with the side it is on (all on the forearm,
            // the upper arm's swung out as blades when he ran)
            "ctl_ude1" if p[0].abs() < self.s(&s("ude2"))?[0].abs() => (arm(&s("ude1"), &s("ude2"), &t("uparm"), &t("foarm"))?, t("uparm")),
            "ude2" | "ctl_ude1" => (arm(&s("ude2"), &s("te"), &t("foarm"), &t("hand"))?, t("foarm")),
            "te" => (arm(&s("te"), &s("yubiC1"), &t("hand"), &t("fing3c"))?, t("hand")),
            f if f.starts_with("yubi") => {
                // yubiA..E = thumb, index..little (Sora's fing1..5); 1..3 = base to tip (Sora's c, b, a).
                let b = f.as_bytes();
                let finger = b"ABCDE".iter().position(|&c| c == b[4]).ok_or_else(|| Error::Format(format!("Vanitas: bone {n}")))? + 1;
                let joint = (b[5] - b'0') as usize;
                let (from, to) = if joint == 1 { (1, 2) } else { (2, 3) };
                let letter = ["c", "b", "a"];
                let sn = |j: usize| s(&format!("yubi{}{j}", b[4] as char));
                let tn = |j: usize| t(&format!("fing{finger}{}", letter[j - 1]));
                // the tip segment turns and scales as the middle one, about its own joint
                let q = if joint == 3 {
                    add(self.t(&tn(3))?, mul(sub(p, self.s(&sn(3))?), ARM_GIRTH))
                } else {
                    arm(&sn(from), &sn(to), &tn(from), &tn(to))?
                };
                (q, tn(joint))
            }
            "momo" => (seg(&s("momo"), &s("sune"), &t("femur"), &t("tibia"))?, t("femur")),
            "sune" => (seg(&s("sune"), &s("ashi1"), &t("tibia"), &t("foot"))?, t("tibia")),
            "ashi1" | "ashi2" => {
                // soles stay on the floor: height scaled from the floor, the rest about the joint
                let (tb, tn) = if rest == "ashi1" { ("foot", t("foot")) } else { ("toes", t("toes")) };
                let (a, ta) = (self.s(&s(rest))?, self.t(&t(tb))?);
                ([ta[0] + (p[0] - a[0]) * GIRTH, p[1] * ta[1] / a[1], ta[2] + (p[2] - a[2]) * GIRTH], tn)
            }
            "mune" => (self.trunk(p)?, "chest1".into()),
            "hara" => (self.trunk(p)?, "chest2".into()),
            "kubi" | "atama" => (self.trunk(p)?, "neck2".into()),
            f if f.contains("skt") => {
                let link = SKIRT.iter().position(|x| x.0 == n);
                (self.hips(p)?, link.map_or("hip", |i| SKIRT[i].1).to_string())
            }
            _ => (self.trunk(p)?, "hip".into()),
        };
        Ok((q, self.ti(&bone)?))
    }
}

/// A texel of the suit's black neck: the atlas place of its first neck vertex.
fn collar_uv(fit: &Fit, pmo: &Pmo, src_tex: usize) -> Result<[f32; 2]> {
    pmo.meshes
        .iter()
        .filter(|m| m.tex == src_tex)
        .flat_map(|m| m.verts.iter())
        .find(|v| fit.snames[v.bone] == "kubi")
        .map(|v| [v.uv[0] as f32, v.uv[1] as f32])
        .ok_or_else(|| Error::Format("Vanitas: no neck vertex".into()))
}

/// Sora's own texture names and the group's copies of them (same length). Re:CoM looks textures up by name across the loaded
/// groups: with the same names, once Sora's own group and this one had both been loaded (a costume change in place), his face
/// took the other group's textures (fork owner, 2026-12-13: "bugou pra krl a skin default", "zoou a cara da skin do sora
/// Vanitas").
const OWN_NAMES: (&[u8], &[u8]) = (b"n_zz100_", b"n_vn100_");

/// Every [`OWN_NAMES`] name in `d` given the group's copy; how many.
pub(crate) fn rename(d: &mut [u8]) -> usize {
    let (from, to) = OWN_NAMES;
    let (mut n, mut i) = (0, 0);
    while i + from.len() <= d.len() {
        if &d[i..i + from.len()] == from {
            d[i..i + to.len()].copy_from_slice(to);
            n += 1;
            i += from.len();
        } else {
            i += 1;
        }
    }
    n
}

/// A raw entry of Sora's (`.RTM` / `.TXA`): its data, PC textures and date.
pub(crate) fn raw_of(arc: &kh1_formats::egs::Archive, keys: &kh1_formats::egs::KeyTable, ext: &str) -> Result<(Vec<u8>, Vec<kh1_formats::egs::HdAsset>, i32)> {
    let name = crate::keyblade::resource_path(1, ext);
    let e = arc.find(&name).ok_or_else(|| Error::Format(format!("{name} not in Recom.hed")))?;
    let raw = arc.read_raw_entry(e)?;
    let date = raw.get(12..16).map_or(0, |b| i32::from_le_bytes(b.try_into().unwrap()));
    let (mut data, mut hd) = kh1_formats::egs::decode_entry_full(keys, &raw)?;
    rename(&mut data);
    for a in hd.iter_mut() {
        let mut n = std::mem::take(&mut a.name).into_bytes();
        rename(&mut n);
        a.name = String::from_utf8_lossy(&n).into_owned();
    }
    Ok((data, hd, date))
}

/// One Vanitas corner on Sora: the vertex words for a textured draw list.
fn vertex(fit: &Fit, names: &[&str], v: &PmoVert, facing: u32, start: bool, tex: u32) -> Result<MeshVertex> {
    // the bone that carries it: the heaviest; where it rests: every weight's place mixed, as the source skins it
    let bone = fit.place(names[v.bone], v.pos)?.1;
    let total: f64 = v.weights.iter().map(|x| x.1).sum();
    let mut w = [0.0; 3];
    for &(b, k) in &v.weights {
        w = add(w, mul(fit.place(names[b], v.pos)?.0, k / total.max(1e-9)));
    }
    let m: &Aff = &fit.tw[bone];
    let d = sub(w, m.t);
    let r: &M3 = &m.r;
    let local: [f32; 3] = [0, 1, 2].map(|k| (0..3).map(|j| d[j] * r[k][j]).sum::<f64>() as f32);
    let one = 1.0f32.to_bits();
    let q0 = if start { [0xFFFF, one, 0, 0xA000] } else { [facing, one, 0, 0x2000] };
    let q1 = [local[0].to_bits(), local[1].to_bits(), local[2].to_bits(), (bone as u32) << 16 | (bone as u32 * 4)];
    let q2 = Some([(v.uv[0] as f32).to_bits(), (v.uv[1] as f32).to_bits(), one, tex]);
    Ok(MeshVertex { q0, q1, q2 })
}

/// Vanitas's body as strips of one triangle each, each drawn on its own side. `backs`: a triangle the source has no other
/// face for (a single sheet, the coat) gets its back too. Where the source has both (the belt's straps and clasps: a lit front
/// and a dark back in the same place), each keeps its side: drawn on both, the dark backs covered the clasps (fork owner,
/// 2026-12-13: "o cinto em X ficou estranho").
fn body(fit: &Fit, pmo: &Pmo, src_tex: usize, tex: u32, backs: bool) -> Result<Vec<Seg>> {
    let names = &fit.snames;
    let tris: Vec<[&PmoVert; 3]> = pmo
        .meshes
        .iter()
        .filter(|m| m.tex == src_tex)
        .flat_map(|mesh| mesh.tris.iter().map(|t| t.map(|i| &mesh.verts[i])))
        // the head under the helmet: Sora's own replaces it
        .filter(|v| !(v.iter().all(|v| names[v.bone] == "atama") || v[0].pos == v[1].pos || v[1].pos == v[2].pos || v[0].pos == v[2].pos))
        .collect();
    let key = |v: &[&PmoVert; 3]| {
        let mut k = v.map(|v| v.pos.map(|x| (x * 1000.0).round() as i64));
        k.sort_unstable();
        k
    };
    let mut faces = std::collections::HashMap::new();
    for t in &tris {
        *faces.entry(key(t)).or_insert(0usize) += 1;
    }
    let mut out = Vec::new();
    for v in tris {
        // `0x20`: the front is the side the corners' order turns toward, as in the source; 0 the other side (Checked (files:
        // the head triangles of `PL0001` / `PL0101`, 383 of 409 and 388 of 408)).
        let sides: &[u32] = if backs && faces[&key(&v)] == 1 { &[0x20, 0] } else { &[0x20] };
        for &facing in sides {
            let verts = vec![
                vertex(fit, names, v[0], facing, true, tex)?,
                vertex(fit, names, v[1], facing, true, tex)?,
                vertex(fit, names, v[2], facing, false, tex)?,
            ];
            out.push(Seg { tex, verts });
        }
    }
    if out.is_empty() {
        return bad("Vanitas: no triangles on the body texture");
    }
    Ok(out)
}

/// The group's model: `PL0001.MDL` with the body swapped. Returns the `.MDL`.
pub fn model(mdl: &[u8], pmo: &[u8]) -> Result<Vec<u8>> {
    let sk = RecomSkeleton::parse(mdl)?;
    let src = parse_pmo(pmo)?;
    let ssk = crate::pam::parse_skeleton(pmo)?;
    let src_tex = src.textures.iter().position(|t| t == SOURCE_TEXTURE).ok_or_else(|| Error::Format(format!("Vanitas: no texture {SOURCE_TEXTURE}")))?;
    let tnames: Vec<&str> = sk.bones.iter().map(|b| b.name.as_str()).collect();
    let fit = Fit { sw: ssk.rest_world(), snames: ssk.bones.iter().map(|b| b.name.as_str()).collect(), tw: sk.rest_world(), tnames: tnames.clone() };
    let is_head = |b: usize| tnames.get(b).is_some_and(|n| *n == "head" || n.starts_with("neck") && !n.starts_with("neckla") || n.contains("hair"));
    let mut parts = split_parts(mdl)?;
    for part in parts.iter_mut() {
        let mut p = MdlPart::parse_bytes(part)?;
        let fmt = p.list_a.first().map(|k| k.fmt).ok_or_else(|| Error::Format("Vanitas: a part with no draw list".into()))?;
        if fmt != FMT_TEXTURED && fmt != FMT_PLAIN {
            return bad("Vanitas: unknown packet format");
        }
        let textured = fmt == FMT_TEXTURED;
        let (gif, regs) = (p.list_a[0].gif, p.list_a[0].regs);
        let max = max_vertices(&p.list_a, if textured { 3 } else { 2 });
        let tex = p.textures.len() as u32;
        let head = |list: &[crate::mdl::MeshPacket]| -> Result<Vec<Seg>> {
            Ok(extract(list)?
                .into_iter()
                .filter(|t| t.v.iter().all(|v| is_head(v.bone())))
                .map(|t| {
                    let mut verts = t.v.to_vec();
                    for v in verts.iter_mut().take(2) {
                        v.q0 = [0xFFFF, 1.0f32.to_bits(), 0, 0xA000];
                    }
                    Seg { tex: t.tex, verts }
                })
                .collect())
        };
        let mut segs = head(&p.list_a)?;
        // The suit is a high turtleneck: Sora's neck (not his jaw) is drawn in the collar's black, or his skin came through
        // its front (fork owner, 2026-12-13: "a pele do pesoço sai pela gola").
        if textured {
            let dark = collar_uv(&fit, &src, src_tex)?;
            for s in segs.iter_mut() {
                if s.verts.iter().all(|v| tnames.get(v.bone()).is_some_and(|n| n.starts_with("neck") && !n.starts_with("neckla"))) {
                    s.tex = tex;
                    for v in s.verts.iter_mut() {
                        v.q2 = Some([dark[0].to_bits(), dark[1].to_bits(), 1.0f32.to_bits(), tex]);
                    }
                }
            }
        }
        segs.extend(body(&fit, &src, src_tex, if textured { tex } else { 0 }, textured)?);
        p.list_a = pack(&segs, fmt, gif, regs, max);
        if let Some(lb) = p.list_b.take() {
            let kept = head(&lb)?;
            if !kept.is_empty() {
                p.list_b = Some(pack(&kept, fmt, gif, regs, max));
            }
        }
        if textured {
            let mut n = [0u8; 32];
            n[..TEXTURE.len()].copy_from_slice(TEXTURE.as_bytes());
            p.textures.push(n);
        }
        let lists: Vec<&[crate::mdl::MeshPacket]> = std::iter::once(p.list_a.as_slice()).chain(p.list_b.as_deref()).collect();
        p.bounds = crate::keyblade::part_bounds(sk.bones.len(), &lists);
        *part = p.write_bytes()?;
    }
    Ok(join_parts(&parts))
}

/// Dark Riku's model and own pack: his coat tails' poses.
pub struct Dark {
    sk: RecomSkeleton,
    ann: crate::ann::Ann,
}

impl Dark {
    /// `PLAYER/0201/PL0201.MDL` and `.ANN`.
    pub fn parse(mdl: &[u8], ann: &[u8]) -> Result<Dark> {
        Ok(Dark { sk: RecomSkeleton::parse(mdl)?, ann: crate::ann::Ann::parse(ann)? })
    }

    pub(crate) fn bone(&self, n: &str) -> Result<usize> {
        self.sk.find(n).ok_or_else(|| Error::Format(format!("coat: Dark Riku has no bone {n}")))
    }
}

/// The coat's links below the hips (Vanitas's own skirt bones, levels 2..4) → the Sora bone that carries each: trunk bones
/// Vanitas's mesh leaves free (hood, jacket, chain, belt), placed by [`skirt`] in every clip of the group's pack.
const SKIRT: [(&str, &str); 20] = [
    ("L_sktA2", "hood4"), ("L_sktA3", "hood3"), ("L_sktA4", "hood2"), ("R_sktA2", "hood1"), ("R_sktA3", "l_jack1b"), ("R_sktA4", "l_jack1a"),
    ("L_sktB2", "l_jack2b"), ("L_sktB3", "l_jack2a"), ("R_sktB2", "l_jack3b"), ("R_sktB3", "l_jack3a"),
    ("L_sktC2", "l_jack4b"), ("L_sktC3", "l_jack4a"), ("R_sktC2", "r_jack1b"), ("R_sktC3", "r_jack1a"),
    ("L_sktD2", "r_jack2b"), ("L_sktD3", "r_jack2a"), ("R_sktD2", "r_jack3b"), ("R_sktD3", "r_jack3a"),
    ("B_skt2", "r_jack4b"), ("B_skt3", "r_jack4a"),
];

/// One strip of the coat: Vanitas's bones `name`1.., Dark Riku's tail chain, and what moves it in the clips he has none for.
struct Strip {
    name: &'static str,
    dark: &'static str,
    /// The thigh that pushes it (`l` / `r`), and how much of its forward / backward swing.
    leg: &'static str,
    push: (f64, f64),
    drag: f64,
    phase: f64,
}

const fn strip(name: &'static str, dark: &'static str, leg: &'static str, push: (f64, f64), drag: f64, phase: f64) -> Strip {
    Strip { name, dark, leg, push, drag, phase }
}

/// Front to back on each side (Vanitas A..D = Dark Riku's `skt1..4`, the same places around the hips), and the middle back.
const STRIPS: [Strip; 9] = [
    strip("L_sktA", "l_skt1", "l", (1.0, 0.0), 0.35, 0.0),
    strip("L_sktB", "l_skt2", "l", (0.7, 0.2), 0.6, 0.12),
    strip("L_sktC", "l_skt3", "l", (0.3, 0.6), 0.85, 0.24),
    strip("L_sktD", "l_skt4", "l", (0.0, 1.0), 1.0, 0.36),
    strip("R_sktA", "r_skt1", "r", (1.0, 0.0), 0.35, 0.5),
    strip("R_sktB", "r_skt2", "r", (0.7, 0.2), 0.6, 0.62),
    strip("R_sktC", "r_skt3", "r", (0.3, 0.6), 0.85, 0.74),
    strip("R_sktD", "r_skt4", "r", (0.0, 1.0), 1.0, 0.86),
    strip("B_skt", "s_skt1", "l", (0.0, 0.0), 1.0, 0.43),
];

/// (Dark Riku's slot, Sora's slots of the same role): idle, walk, run, jump take-off, top, fall, land. Sora's are Re:CoM's rows
/// 1..7 and the KH1 motions of the same requests (the asset step's manifest: walk 161 / 162 / 20, run 163..165, top 166,
/// fall 167); Dark Riku's as in `tails::COPY`.
const ROLES: [(usize, &[usize]); 7] = [(1, &[1, 31]), (2, &[2, 20, 161, 162]), (3, &[3, 163, 164, 165]), (4, &[4]), (6, &[5, 166]), (7, &[6, 167]), (8, &[7])];

/// How much of a strip's swing each link takes in the clips Dark Riku has none for (top to tip: the cloth curves).
const CURVE: [f64; 5] = [0.5, 0.75, 1.0, 1.15, 1.15];

/// The inverse of a rigid transform (rows orthonormal).
pub(crate) fn inverse(a: &Aff) -> Aff {
    let r = crate::math::tr(&a.r);
    let t = crate::math::vm(a.t, &r);
    Aff { r, t: [-t[0], -t[1], -t[2]] }
}

/// Where the link `a -> b` must end so it does not cross a leg (capsules: two ends and the radius, the coat's own margin in
/// it): while a point of the link is inside one, its far end is moved toward `out`, the strip's side of the body, keeping the
/// link's length.
fn clear(a: P, b: P, legs: &[Limb], out: P, reach: f64) -> P {
    let len = dot(sub(b, a), sub(b, a)).sqrt();
    let mut b = b;
    for _ in 0..24 {
        let mut worst: (f64, f64) = (0.0, 1.0);
        // points along the link, from a third of the way down (the top is at the hip, inside the thigh's root anyway)
        for step in 0..=6 {
            let t = 0.34 + 0.11 * step as f64;
            let p = add(a, mul(sub(b, a), t));
            for &(from, to, (top, bottom)) in legs {
                let axis = sub(to, from);
                let u = (dot(sub(p, from), axis) / dot(axis, axis).max(1e-9)).clamp(0.0, 1.0);
                let radius = top + (bottom - top) * u;
                let d = sub(p, add(from, mul(axis, u)));
                // how far the point is short of clearing the leg on the strip's side
                let along = dot(d, out);
                let across = dot(d, d) - along * along;
                if across >= radius * radius {
                    continue;
                }
                let short = (radius * radius - across).sqrt() - along;
                if short > worst.0 && along > -reach * radius {
                    worst = (short, t);
                }
            }
        }
        if worst.0 < 0.003 {
            break;
        }
        let moved = sub(add(b, mul(out, worst.0 / worst.1 * 0.7)), a);
        b = add(a, mul(norm(moved), len));
    }
    b
}

/// One column of a coat, hips to hem, as [`coat`] moves it.
pub(crate) struct Column {
    /// Its joints on Sora at rest; link `i` goes from joint `i` to the next.
    pub(crate) joints: Vec<P>,
    /// The Sora bone that carries link `i` (`None`: the link only leads to the next).
    pub(crate) carriers: Vec<Option<usize>>,
    /// Dark Riku's bone of each link; empty for a column in between.
    pub(crate) dark: Vec<usize>,
    /// The two columns (indices) this one hangs between: it takes the mean of their turns, then keeps off the legs by itself.
    pub(crate) between: Option<(usize, usize)>,
    /// The thigh and shin that push it, and how much of the thigh's forward / backward swing it takes.
    pub(crate) femur: usize,
    pub(crate) tibia: usize,
    pub(crate) push: (f64, f64),
    pub(crate) drag: f64,
    pub(crate) phase: f64,
}

/// A thigh or a shin: its two ends, and its radius at each.
type Limb = (P, P, (f64, f64));

/// How often a coat is taken off the legs, and the smoothing steps between two of those.
const SMOOTH: (usize, usize) = (4, 2);

/// The coat's hem and folds stay this far over the floor (metres).
const FLOOR: f64 = 0.015;

/// The body around a coat in one frame, in the strips' space (before the hips' motion), and that motion.
struct Around {
    legs: Vec<Limb>,
    hands: Vec<Limb>,
    hips: Aff,
}

/// Where the link `a -> b` must end so it does not go under the floor (height 0 of the clip): laid out along it, its length kept.
fn over_floor(a: P, b: P, hips: &Aff, out: P) -> P {
    let (from, to) = (hips.point(a), hips.point(b));
    if to[1] >= FLOOR {
        return b;
    }
    let link = sub(to, from);
    let len = dot(link, link).sqrt();
    let drop = (FLOOR - from[1]).clamp(-len, len);
    let mut flat = [link[0], 0.0, link[2]];
    if dot(flat, flat) < 1e-4 * len * len {
        let side = sub(hips.point(add(a, out)), from);
        flat = [side[0], 0.0, side[2]];
    }
    let end = add(add(from, mul(norm(flat), (len * len - drop * drop).max(0.0).sqrt())), [0.0, drop, 0.0]);
    inverse(hips).point(end)
}

/// A column's turns in one frame changed so that no link crosses a hand, a leg or the floor (the later wins).
fn off_legs(rig: &Column, pose: &mut [M3], around: &Around, hip: P, hands: bool) {
    use crate::math::{m3, vm};
    // the column's side of the body: where the legs may not push it through from
    let out = norm([rig.joints[0][0] - hip[0], 0.0, rig.joints[0][2] - hip[2]]);
    let mut at = rig.joints[0];
    for i in 0..rig.joints.len() - 1 {
        // the link to the next joint, turned about this one
        let seg = sub(rig.joints[i + 1], rig.joints[i]);
        let posed = vm(seg, &pose[i]);
        let end = add(at, posed);
        // a hand presses the cloth in only from outside: a hand well behind it is reaching under the coat
        let end = if hands { clear(at, end, &around.hands, mul(out, -1.0), 1.0) } else { end };
        let end = clear(at, end, &around.legs, out, 2.5);
        let turned = norm(sub(over_floor(at, end, &around.hips, out), at));
        let from = norm(posed);
        pose[i] = m3(&pose[i], &[turn([1.0, 0.0, 0.0], from, turned), turn([0.0, 1.0, 0.0], from, turned), turn([0.0, 0.0, 1.0], from, turned)]);
        at = add(at, vm(seg, &pose[i]));
    }
}

/// The turn half way between two (rows averaged, made orthonormal again).
fn halfway(a: &M3, b: &M3) -> M3 {
    let x = norm(add(a[0], b[0]));
    let y = add(a[1], b[1]);
    let y = norm(sub(y, mul(x, dot(x, y))));
    [x, y, cross(x, y)]
}

/// Vanitas's coat on Sora ([`coat`] with [`STRIPS`]).
pub fn skirt(ann: &[u8], mdl: &[u8], pmo: &[u8], dark: &Dark) -> Result<Vec<u8>> {
    let sk = RecomSkeleton::parse(mdl)?;
    let ssk = crate::pam::parse_skeleton(pmo)?;
    let bone = |n: &str| sk.find(n).ok_or_else(|| Error::Format(format!("Vanitas: Sora has no bone {n}")));
    let fit = Fit { sw: ssk.rest_world(), snames: ssk.bones.iter().map(|b| b.name.as_str()).collect(), tw: sk.rest_world(), tnames: sk.bones.iter().map(|b| b.name.as_str()).collect() };
    let mut columns = Vec::new();
    for st in &STRIPS {
        let (mut joints, mut carriers, mut darks) = (Vec::new(), Vec::new(), Vec::new());
        for (level, letter) in (1..=4).zip(['d', 'c', 'b', 'a']) {
            let name = format!("{}{level}", st.name);
            if !fit.snames.iter().any(|x| *x == name) {
                break;
            }
            joints.push(fit.hips(fit.s(&name)?)?);
            carriers.push(match SKIRT.iter().find(|x| x.0 == name) {
                Some(x) => Some(bone(x.1)?),
                None => None,
            });
            darks.push(dark.bone(&format!("{}{letter}", st.dark))?);
        }
        columns.push(Column { joints, carriers, dark: darks, between: None, femur: bone(&format!("{}_femur", st.leg))?, tibia: bone(&format!("{}_tibia", st.leg))?, push: st.push, drag: st.drag, phase: st.phase });
    }
    coat(ann, &sk, &columns, dark, [(LEG.0, LEG.0), (LEG.1, LEG.1)], None)
}

/// Writes frame `f` of a clip's rows so that the bones in `want` stand where it says (world), their children after them.
pub(crate) fn carry(sk: &RecomSkeleton, rows: &mut [Vec<[f64; 9]>], f: usize, want: &std::collections::HashMap<usize, Aff>) {
    use crate::math::{euler_xyz, unscale};
    let mut w: Vec<Aff> = Vec::with_capacity(sk.bones.len());
    for (i, b) in sk.bones.iter().enumerate() {
        let parent = if b.parent < 0 { Aff::IDENTITY } else { w[b.parent as usize] };
        if let Some(t) = want.get(&i) {
            let local = t.mul(&inverse(&parent));
            let near = if f > 0 { rows[f - 1][i] } else { rows[f][i] };
            let e = euler_xyz(&unscale(&local.r).0, Some([near[3], near[4], near[5]]));
            rows[f][i] = [local.t[0], local.t[1], local.t[2], e[0], e[1], e[2], 1.0, 1.0, 1.0];
            w.push(*t);
        } else {
            w.push(crate::tails::local(&rows[f][i]).mul(&parent));
        }
    }
}

/// A coat's motion, written on the group's own copy of Sora's pack: Dark Riku's coat tail rig, strip for strip and link for
/// link (fork owner, 2026-12-13: "preciso que fica mais parceido com a saia do riku no Darkmode... principalemnte em posições
/// de pulo"; "sim!" to the whole rig). In idle, walk, run, jump, top, fall and land each link turns as Dark Riku's does in his
/// own clip of the role, relative to the hips, and a strip in front of / behind a swung thigh goes at least as far; in the other
/// clips the strips take the wind of the run, a push by their leg and a sway, more at each link down, through a soft spring.
/// `leg`: the thigh's and the shin's radius at the top and at the bottom with the coat's margin. Constants: Assumption, from renders.
pub(crate) fn coat(ann: &[u8], sk: &RecomSkeleton, rigs: &[Column], dark: &Dark, leg: [(f64, f64); 2], hand: Option<(f64, f64)>) -> Result<Vec<u8>> {
    use crate::math::{m3, tr, unscale, vm};
    use std::f64::consts::TAU;
    let bone = |n: &str| sk.find(n).ok_or_else(|| Error::Format(format!("coat: Sora has no bone {n}")));
    let rest = sk.rest_world();
    let rot = |w: &Aff| unscale(&w.r).0;
    let hip = bone("hip")?;
    let feet = [bone("l_foot")?, bone("r_foot")?];
    let dk = &dark.sk;
    let dhip = dark.bone("hip")?;
    let drest = dk.rest_world();
    let legs = [[bone("l_femur")?, bone("l_tibia")?, bone("l_foot")?], [bone("r_femur")?, bone("r_tibia")?, bone("r_foot")?]];
    // the forearm's lower end to the fingers' middle
    let arms = [[bone("l_hand")?, bone("l_fing3a")?], [bone("r_hand")?, bone("r_fing3a")?]];
    let mut pack = crate::ann::Ann::parse(ann)?;
    for (index, slot) in pack.slots.iter_mut().enumerate() {
        let Some(c) = slot.clip.clone() else { continue };
        if c.bones as usize != sk.bones.len() {
            continue;
        }
        let mut rows = crate::tails::rows_of(&c);
        let n = rows.len();
        let worlds: Vec<Vec<Aff>> = rows.iter().map(|r| crate::tails::world(sk, r)).collect();
        let fps = (c.fps() as f64).max(1.0);
        let looped = c.looped();
        let from = if looped { (c.loop_start_clamped() as usize).saturating_sub(1).min(n - 1) } else { 0 };
        // the hips' turn from rest, and each thigh's forward swing from rest
        let turns: Vec<M3> = worlds.iter().map(|w| m3(&tr(&rot(&rest[hip])), &rot(&w[hip]))).collect();
        let swing = |f: usize, rig: &Column| {
            let leg = vm(sub(worlds[f][rig.tibia].t, worlds[f][rig.femur].t), &tr(&turns[f]));
            let at_rest = sub(rest[rig.tibia].t, rest[rig.femur].t);
            leg[2].atan2(-leg[1]) - at_rest[2].atan2(-at_rest[1])
        };
        let role = ROLES.iter().find(|r| r.1.contains(&index)).and_then(|r| dark.ann.slots.get(r.0)).and_then(|s| s.clip.as_ref());
        // per strip, per frame, per link: the link's turn relative to the hips
        let mut poses: Vec<Vec<Vec<M3>>> = Vec::new();
        if let Some(src) = role {
            let m = src.frames.max(1) as f64;
            let source = crate::tails::rows_of(src);
            for rig in rigs.iter().filter(|r| r.between.is_none()) {
                poses.push((0..n).map(|f| {
                    let t = if looped && src.looped() { (f as f64 * m / n as f64).floor() } else if n > 1 { (f as f64 * (m - 1.0) / (n as f64 - 1.0)).round() } else { 0.0 };
                    let dw = crate::tails::world(dk, &source[(t as usize).min(source.len() - 1)]);
                    let hips = m3(&tr(&rot(&drest[dhip])), &rot(&dw[dhip]));
                    let turn: Vec<M3> = rig.dark.iter().map(|&b| m3(&m3(&tr(&rot(&drest[b])), &rot(&dw[b])), &tr(&hips))).collect();
                    // the thigh: the strip goes at least as far as it on its side
                    let tip = *rig.joints.last().unwrap_or(&rig.joints[0]);
                    let along = vm(sub(tip, rig.joints[0]), &turn[0]);
                    let base = sub(tip, rig.joints[0]);
                    let pitch = along[2].atan2(-along[1]) - base[2].atan2(-base[1]);
                    let s = swing(f, rig);
                    let extra = if rig.push.0 >= 0.7 { (s * rig.push.0).min(PUSH.0.to_radians()) - pitch } else if rig.push.1 >= 0.7 { (s * rig.push.1).max(-PUSH.1.to_radians()) - pitch } else { 0.0 };
                    let extra = if rig.push.0 >= 0.7 { extra.max(0.0) } else { extra.min(0.0) };
                    let q = crate::tails::axis_angle([1.0, 0.0, 0.0], -extra);
                    turn.iter().map(|t| m3(t, &q)).collect()
                }).collect());
            }
        } else {
            // speed: the lower foot's way backward per second, smoothed over about a quarter of a second
            let step: Vec<f64> = (0..n)
                .map(|f| {
                    let g = if f + 1 < n { f + 1 } else if looped { from } else { f };
                    let low = if worlds[f][feet[0]].t[1] <= worlds[f][feet[1]].t[1] { feet[0] } else { feet[1] };
                    ((worlds[f][low].t[2] - worlds[g][low].t[2]) * fps).clamp(0.0, 8.0)
                })
                .collect();
            let half = (fps / 8.0).round() as i64;
            let speed: Vec<f64> = (0..n as i64)
                .map(|f| {
                    let at = |i: i64| step[if looped { i.rem_euclid(n as i64) } else { i.clamp(0, n as i64 - 1) } as usize];
                    (f - half..=f + half).map(at).sum::<f64>() / (2 * half + 1) as f64
                })
                .collect();
            let seconds = (n - from) as f64 / fps;
            // whole cycles in the loop, so it closes
            let cycles = |hz: f64| (hz * seconds).round().max(1.0);
            let (flutter, breeze) = (cycles(2.6), cycles(0.6));
            for rig in rigs.iter().filter(|r| r.between.is_none()) {
                let target: Vec<f64> = (0..n)
                    .map(|f| {
                        let s = swing(f, rig);
                        let push = s.max(0.0) * rig.push.0 + s.min(0.0) * rig.push.1;
                        let wind = (speed[f] * WIND.0).min(WIND.1).to_radians() * rig.drag;
                        let t = (f as f64 - from as f64) / fps / seconds;
                        let wave = (TAU * (flutter * t + rig.phase)).sin() * wind * 0.4 + (TAU * (breeze * t + rig.phase)).sin() * SWAY.to_radians();
                        (if push > 0.01 { push - wind * 0.3 } else { push - wind } + wave).clamp(-PUSH.1.to_radians(), PUSH.0.to_radians())
                    })
                    .collect();
                // the soft spring: the strip lags and overshoots; a loop runs until it repeats
                let (k, d, dt) = ((TAU * SPRING.0).powi(2), 2.0 * SPRING.1 * TAU * SPRING.0, 1.0 / fps);
                let (mut x, mut v) = (target[0], 0.0);
                let mut run = |f: usize| {
                    for _ in 0..4 {
                        v += (k * (target[f] - x) - d * v) * dt / 4.0;
                        x += v * dt / 4.0;
                    }
                    x
                };
                let mut angle: Vec<f64> = (0..n).map(&mut run).collect();
                if looped {
                    for _ in 0..6 {
                        for f in from..n {
                            angle[f] = run(f);
                        }
                    }
                }
                poses.push((0..n).map(|f| (0..rig.dark.len()).map(|i| crate::tails::axis_angle([1.0, 0.0, 0.0], -angle[f] * CURVE[i])).collect()).collect());
            }
        }
        // the columns in between come after all the others
        for rig in rigs {
            if let Some((a, b)) = rig.between {
                let mid = (0..n).map(|f| (0..rig.joints.len()).map(|i| halfway(&poses[a][f][i], &poses[b][f][i])).collect()).collect();
                poses.push(mid);
            }
        }
        // every link off the legs, then the turns smoothed over time (a push that starts in one frame would jolt the cloth), then
        // off the legs again where the smoothing gave way
        let around: Vec<Around> = worlds
            .iter()
            .map(|w| {
                // the strips' space: before the hips' motion
                let hips = inverse(&rest[hip]).mul(&w[hip]);
                let back = inverse(&hips);
                let legs = legs
                    .iter()
                    .flat_map(|l| {
                        let at = |i: usize| back.point(w[l[i]].t);
                        [(at(0), at(1), leg[0]), (at(1), at(2), leg[1])]
                    })
                    .collect();
                let hands = hand.map_or(Vec::new(), |r| arms.iter().map(|a| (back.point(w[a[0]].t), back.point(w[a[1]].t), (r.1, r.0))).collect());
                Around { legs, hands, hips }
            })
            .collect();
        for (rig, pose) in rigs.iter().zip(poses.iter_mut()) {
            // the hands not in the last pass: they come and go behind the cloth, unsmoothed that is a jolt
            for pass in 0..SMOOTH.0 {
                for f in 0..n {
                    off_legs(rig, &mut pose[f], &around[f], rest[hip].t, pass + 1 < SMOOTH.0);
                }
                if pass + 1 < SMOOTH.0 {
                    for _ in 0..SMOOTH.1 {
                        let old = pose.clone();
                        for f in 0..n {
                            let before = if f > 0 { f - 1 } else if looped && from == 0 { n - 1 } else { 0 };
                            let after = if f + 1 < n { f + 1 } else if looped { from } else { f };
                            for i in 0..pose[f].len() {
                                pose[f][i] = halfway(&old[f][i], &halfway(&old[before][i], &old[after][i]));
                            }
                        }
                    }
                }
            }
        }
        for f in 0..n {
            // where each carrier must be: its rest, then the vertex map of its link (rest joint -> posed joint), then the hips
            let hips = inverse(&rest[hip]).mul(&worlds[f][hip]);
            let mut want: std::collections::HashMap<usize, Aff> = std::collections::HashMap::new();
            for (rig, pose) in rigs.iter().zip(&poses) {
                let mut at = rig.joints[0];
                for i in 0..rig.joints.len() {
                    let q = pose[f][i];
                    if let Some(b) = rig.carriers[i] {
                        let link = Aff { r: q, t: sub(at, vm(rig.joints[i], &q)) };
                        want.insert(b, rest[b].mul(&link).mul(&hips));
                    }
                    if i + 1 < rig.joints.len() {
                        at = add(at, vm(sub(rig.joints[i + 1], rig.joints[i]), &q));
                    }
                }
            }
            carry(sk, &mut rows, f, &want);
        }
        slot.clip = Some(crate::riku_skin::encode_rows(&c, &rows));
    }
    Ok(pack.to_bytes())
}

/// The model and its atlas's DDS from the player's BBS archives.
fn source(game: &Path, keys: &kh1_formats::egs::KeyTable) -> Result<(Vec<u8>, Vec<u8>)> {
    for a in crate::terra::ARCHIVES {
        let hed = game.join("Image").join("dt").join(format!("{a}.hed"));
        if !hed.is_file() {
            continue;
        }
        let arc = kh1_formats::egs::Archive::open(&hed)?;
        if let Some(e) = arc.find(MODEL) {
            let (pmo, assets) = kh1_formats::egs::decode_entry_full(keys, &arc.read_raw_entry(e)?)?;
            let dds = assets.into_iter().find(|x| x.name == ATLAS_ASSET).ok_or_else(|| Error::Format(format!("BBS: {MODEL} has no {ATLAS_ASSET}")))?.data;
            return Ok((pmo, dds));
        }
    }
    bad(format!("BBS: {MODEL} in none of the bbs archives"))
}

/// The group's files, relative to the mod's `recom` root: the `.MDL` loose, the `.RTM` as a raw entry with its PC textures.
pub fn build(arc: &kh1_formats::egs::Archive, keys: &kh1_formats::egs::KeyTable, game: &Path, sora_pack: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mdl_name = crate::keyblade::resource_path(GROUP, "MDL");
    if arc.find(&mdl_name).is_some() {
        return bad(format!("{mdl_name} is already in Recom.hed"));
    }
    let (pmo, dds) = source(game, keys)?;
    let own = crate::install::read_recom(arc, keys, &crate::keyblade::resource_path(1, "MDL"))?;
    let mut mdl = model(&own, &pmo)?;
    if rename(&mut mdl) == 0 {
        return bad("Vanitas: Sora's model names none of his textures");
    }
    let rd = |p: &str| crate::install::read_recom(arc, keys, p);
    let dark = Dark::parse(&rd("PLAYER/0201/PL0201.MDL")?, &rd("PLAYER/0201/PL0201.ANN")?)?;
    let ann = skirt(sora_pack, &own, &pmo, &dark)?;
    let (rtm, mut hd, date) = raw_of(arc, keys, "RTM")?;
    let (txa, txa_hd, txa_date) = raw_of(arc, keys, "TXA")?;
    let mut pack = crate::rtm::Rtm::parse(&rtm)?;
    let (entry, asset, _) = crate::keyblade::texture_entry(TEXTURE, &dds)?;
    pack.entries.push(entry);
    hd.push(asset);
    Ok(vec![(mdl_name, mdl), (crate::keyblade::resource_path(GROUP, "ANN"), ann), (format!("raw/{}", crate::keyblade::resource_path(GROUP, "RTM")), kh1_formats::egs::build_plain_entry(&pack.write(), &hd, date)?), (format!("raw/{}", crate::keyblade::resource_path(GROUP, "TXA")), kh1_formats::egs::build_plain_entry(&txa, &txa_hd, txa_date)?)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Owner's install (`RECOM_GAME`): the group builds and parses; the posed triangles are dumped for renders
    /// (`VANITAS_OUT`, default none).
    #[test]
    fn builds_sora_in_vanitas_attire() {
        let Ok(g) = std::env::var("RECOM_GAME") else { return };
        let g = std::path::PathBuf::from(g);
        let keys = crate::install::keys(&g).unwrap();
        let arc = crate::install::recom_archive(&g).unwrap();
        let own = crate::install::read_recom(&arc, &keys, "PLAYER/0001/PL0001.ANN").unwrap();
        // the built pack (with the KH1 motions), when given
        let own = std::env::var("VANITAS_PACK").ok().map_or(own, |p| std::fs::read(p).unwrap());
        let files = build(&arc, &keys, &g, &own).unwrap();
        let mdl = &files[0].1;
        Mdl::parse(mdl).unwrap();
        let p0 = MdlPart::parse_bytes(&split_parts(mdl).unwrap()[0]).unwrap();
        assert_eq!(p0.textures.len(), 3);
        assert!(!mdl.windows(8).any(|w| w == OWN_NAMES.0), "none of Sora's texture names left in the model");
        for f in &files[2..] {
            let (d, a) = kh1_formats::egs::decode_entry_full(&keys, &f.1).unwrap();
            let names: Vec<&str> = a.iter().map(|x| x.name.as_str()).collect();
            eprintln!("{}: {} bytes, own names left {}, new names {}, assets {names:?}", f.0, d.len(), d.windows(8).filter(|w| *w == OWN_NAMES.0).count(), d.windows(8).filter(|w| *w == OWN_NAMES.1).count());
        }
        let Ok(out) = std::env::var("VANITAS_OUT") else { return };
        let sk = RecomSkeleton::parse(mdl).unwrap();
        let ann = crate::ann::Ann::parse(&files[1].1).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        for (slot, f) in [(1usize, 0.0), (3, 0.0), (3, 6.0), (3, 12.0), (3, 17.0), (14, 5.0), (20, 8.0), (4, 4.0), (4, 10.0), (166, 7.0), (167, 10.0), (163, 9.0)] {
            let Some(c) = ann.slots.get(slot).and_then(|s| s.clip.as_ref()) else { continue };
            let mut w: Vec<Aff> = Vec::new();
            for (i, b) in sk.bones.iter().enumerate() {
                let local = if i < c.bones as usize {
                    let m = c.sample(i, f);
                    Aff { r: crate::math::rot_xyz(m.r[0], m.r[1], m.r[2]), t: m.t }
                } else {
                    b.local
                };
                w.push(if b.parent < 0 { local } else { local.mul(&w[b.parent as usize]) });
            }
            let mut txt = String::new();
            for t in extract(&p0.list_a).unwrap() {
                let line: Vec<String> = t.v.iter().map(|v| {
                    let q = w[v.bone()].point(v.pos().map(|x| x as f64));
                    let u = v.uv().unwrap();
                    format!("{} {} {} {} {}", q[0], q[1], q[2], u[0], u[1])
                }).collect();
                txt += &format!("{} {} {}\n", t.tex, t.v[2].q0[0], line.join(" "));
            }
            std::fs::write(format!("{out}/c{slot}_f{f}.txt"), txt).unwrap();
        }
    }

    use crate::mdl::Mdl;
}



