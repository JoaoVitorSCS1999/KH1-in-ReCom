//! Sora in Riku's Dark Mode outfit (fork owner, 2026-12-23: "instead of implementing Vanitas outfit id like to implement Riku
//! Darkmode outfit for Sora"): Sora keeps his head and hair, the rest of his body is Re:CoM's own Dark Riku.
//!
//! - Source (Checked (files)): `PLAYER/0201/PL0201.MDL`, its textured part (the last of 4; textures `n_zz120_03` body, `_02` coat,
//!   `_01` head), one bone per vertex. The weapon (part 1) and the head are not taken.
//! - Target: `PLAYER/0001/PL0001.MDL`, 135 bones, as `vanitas` does it: every motion and event of Sora's still plays.
//! - Fit (Assumption, the renders are the check): both skeletons name the body's bones alike; a vertex follows its bone's segment
//!   onto Sora's (length scaled, thickness by region).
//! - Coat: Dark Riku's has 45 vertices, one per bone, in flat panels wider than a leg; no motion of those keeps the legs out of the
//!   middle of a panel (`knowledge/ReCoM/recom-mdl-skinning.md`). So each panel is cut in two and the new column has bones of its
//!   own ([`BETWEEN`]). The coat's 43 bones are ones this outfit leaves free: trouser cuffs, jacket, hood, belt, chain. Never the
//!   sleeves: Re:CoM's event motions would swing the coat with his arms.
//! - Output: player group [`GROUP`]: `.MDL`, `.RTM`, `.TXA`, `.ANN` (Sora's pack with the coat's motion, `vanitas::coat`).

use crate::ddd_hair::{extract, max_vertices, pack, segments, RTri};
use crate::math::Aff;
use crate::mdl::{join_parts, split_parts, MdlPart, MeshPacket, MeshVertex, RecomSkeleton, FMT_PLAIN, FMT_TEXTURED};
use crate::vanitas::{add, coat, mul, raw_of, rename, sub, Column, Dark, Fit, P};
use crate::{bad, Error, Result};
use kh1_formats::egs::{build_plain_entry, decode_entry_full, Archive, HdAsset, KeyTable};

/// The new player group (not in `Recom.hed`: checked by [`build`]); the one Vanitas's attire had.
pub const GROUP: u16 = crate::vanitas::GROUP;
/// Dark Riku's group.
const DARK: u16 = 201;
/// (his texture, ours): a name of its own, or Re:CoM draws one group with the other's (Stage 471).
const TEXTURES: [(&str, &str); 2] = [("n_zz120_03", "sr_dark_body"), ("n_zz120_02", "sr_dark_coat")];
/// A black texel of the body texture, for Sora's neck: Dark Riku's suit closes in a black collar.
const COLLAR_UV: [f32; 2] = [0.117, 0.2];

/// How another character's body is made Sora's size: the thickness against his, by region. The joints are Sora's already.
pub(crate) struct Shape {
    pub hips: f64,
    pub chest: f64,
    /// The neck's foot, up to the head.
    pub neck: f64,
    /// The upper arm at the shoulder, and from its middle to the elbow.
    pub shoulder: f64,
    pub uparm: f64,
    /// The forearm; toward the wrist it goes over into `hand`.
    pub foarm: f64,
    pub hand: f64,
    /// The thigh at its top, and from its middle to the knee.
    pub thigh_top: f64,
    pub thigh: f64,
    pub shin: f64,
    /// The foot's width at the sole, and the length of what is before the toes' joint.
    pub foot: f64,
    pub toe: f64,
    /// The height of his soles at rest (Sora's are at 0).
    pub sole: f64,
    /// (height on Sora, depth of what is behind the spine's joints against the rest of the fit), upward; 1 outside.
    pub back: &'static [(f64, f64)],
}
/// Dark Riku's: older and more muscular than Sora, so slimmer arms, chest and legs and wider feet (fork owner, 2026-12-23: "we need
/// to fix the body proportions according to soras ones"; from cross-sections of Sora's model, `dumps_sora_himself`). His clips lift
/// his soles by their height at rest (Checked (files)).
const SHAPE: Shape = Shape {
    hips: 0.9, chest: 0.74, neck: 0.85, shoulder: 0.64, uparm: 0.56, foarm: 0.56, hand: 0.74,
    thigh_top: 0.74, thigh: 0.72, shin: 0.76, foot: 1.22, toe: 1.25, sole: -0.0349,
    back: &[(0.87, 1.0), (0.93, 1.15), (0.96, 1.28), (0.99, 1.22), (1.03, 1.0)],
};
/// The radius of the thigh and of the shin, top and bottom, that the coat keeps off, its margin in it (metres).
const KEEP_OFF: [(f64, f64); 2] = [(0.1, 0.067), (0.066, 0.056)];
/// The coat on Sora's size: from the height of its top down, its width at the hem and its length against the hips' fit (fork owner,
/// 2026-12-23: "skirt is too large"). Assumption, from renders.
const COAT: Coat = Coat { top: 0.93, hem: 0.36, width: 0.76, length: 0.84 };
struct Coat {
    top: f64,
    hem: f64,
    width: f64,
    length: f64,
}
/// The radius of a hand and of the forearm above it that the coat gives way to.
const HAND: (f64, f64) = (0.045, 0.06);

/// His corners sit at the lower end of their bone's link (`l_skt1d`'s at the height of `l_skt1c`'s joint; Checked (files)), so a
/// corner of link d goes with the bone that starts there, c's with b, b's and the hem with a.
///
/// A column of Dark Riku's coat: his chain, the leg that pushes it, the push, the drag, the phase, and the Sora bones that carry
/// its links c, b, a (d is at the hips).
type Tail = (&'static str, &'static str, (f64, f64), f64, f64, [&'static str; 3]);
const TAILS: [Tail; 9] = [
    ("l_skt1", "l", (1.0, 0.0), 0.35, 0.0, ["l_cuffs2", "l_cuffs1", "l_cuffs4"]),
    ("l_skt2", "l", (0.7, 0.2), 0.6, 0.12, ["l_cuffs3", "l_cuffs6", "l_cuffs5"]),
    ("l_skt3", "l", (0.3, 0.6), 0.85, 0.24, ["l_jack1b", "l_jack1a", "l_jack2b"]),
    ("l_skt4", "l", (0.0, 1.0), 1.0, 0.36, ["l_jack2a", "l_jack3b", "l_jack3a"]),
    ("r_skt1", "r", (1.0, 0.0), 0.35, 0.5, ["r_cuffs2", "r_cuffs1", "r_cuffs4"]),
    ("r_skt2", "r", (0.7, 0.2), 0.6, 0.62, ["r_cuffs3", "r_cuffs6", "r_cuffs5"]),
    ("r_skt3", "r", (0.3, 0.6), 0.85, 0.74, ["r_jack1b", "r_jack1a", "r_jack2b"]),
    ("r_skt4", "r", (0.0, 1.0), 1.0, 0.86, ["r_jack2a", "r_jack3b", "r_jack3a"]),
    ("s_skt1", "l", (0.0, 0.0), 1.0, 0.43, ["b_jack1b", "b_jack1a", "chain2"]),
];
/// The columns added between two of [`TAILS`], and the Sora bones of their links c and b (the hem below goes with b).
const BETWEEN: [(usize, usize, [&str; 2]); 8] = [
    (0, 1, ["l_cuffs8", "l_cuffs7"]),
    (1, 2, ["l_jack4b", "l_jack4a"]),
    (2, 3, ["hood4", "hood3"]),
    (3, 8, ["belt2", "chain4"]),
    (4, 5, ["r_cuffs8", "r_cuffs7"]),
    (5, 6, ["r_jack4b", "r_jack4a"]),
    (6, 7, ["hood2", "hood1"]),
    (7, 8, ["belt1", "chain3"]),
];
const LINKS: [char; 4] = ['d', 'c', 'b', 'a'];

/// `l_skt2c` → (column 1, link 1).
fn tail_of(bone: &str) -> Option<(usize, usize)> {
    let link = LINKS.iter().position(|c| bone.ends_with(*c))?;
    let column = TAILS.iter().position(|t| t.0 == &bone[..bone.len() - 1])?;
    Some((column, link))
}

/// The head's, neck's and hair's bones (the necklace is not).
pub(crate) fn is_head(n: &str) -> bool {
    n == "head" || n.starts_with("neck") && !n.starts_with("neckla") || n.contains("hair")
}

/// `p` on Sora with the depth of the back's hollow evened out ([`Shape::back`]): Riku's waist caves in, Sora's does not.
fn back(fit: &Fit, shape: &Shape, p: P) -> Result<P> {
    let mix = |t: &[(f64, f64)], y: f64| match t.iter().position(|a| a.0 > y) {
        Some(0) => t[0].1,
        Some(i) => t[i - 1].1 + (t[i].1 - t[i - 1].1) * (y - t[i - 1].0) / (t[i].0 - t[i - 1].0),
        None => t[t.len() - 1].1,
    };
    let mut spine = Vec::with_capacity(4);
    for n in ["hip", "chest2", "chest1", "neck3"] {
        let t = fit.t(n)?;
        spine.push((t[1], t[2]));
    }
    let axis = mix(&spine, p[1]);
    Ok(if p[2] < axis { [p[0], p[1], axis + (p[2] - axis) * mix(shape.back, p[1])] } else { p })
}

/// A place of the coat (or a joint of it): the hips' fit, narrower and shorter toward the hem.
fn skirt(fit: &Fit, p: P) -> Result<P> {
    let q = hips(fit, &SHAPE, p)?;
    let down = (COAT.top - q[1]).max(0.0);
    let g = 1.0 + (COAT.width - 1.0) * (down / (COAT.top - COAT.hem)).min(1.0);
    let z = fit.t("hip")?[2];
    Ok([q[0] * g, q[1] + down * (1.0 - COAT.length), z + (q[2] - z) * g])
}

/// Hips and coat: Sora's legs are as long as his, so heights stay; the rest about the hips' axis.
fn hips(fit: &Fit, g: &Shape, p: P) -> Result<P> {
    let (a, b) = (fit.s("hip")?, fit.t("hip")?);
    back(fit, g, [p[0] * g.hips, b[1] + (p[1] - a[1]) * (b[1] - 0.0) / a[1], b[2] + (p[2] - a[2]) * g.hips])
}

/// The trunk, hips to head: one continuous map between the joints' heights.
fn trunk(fit: &Fit, shape: &Shape, p: P) -> Result<P> {
    let mut at = Vec::with_capacity(5);
    for (n, g) in [("hip", shape.hips), ("chest2", (shape.hips + shape.chest) / 2.0), ("chest1", shape.chest), ("neck3", shape.neck), ("head", shape.neck)] {
        let (s, t) = (fit.s(n)?, fit.t(n)?);
        at.push((s[1], t[1], g, t[2] - g * s[2]));
    }
    if p[1] <= at[0].0 {
        return hips(fit, shape, p);
    }
    let i = (0..at.len() - 1).find(|&i| p[1] <= at[i + 1].0).unwrap_or(at.len() - 2);
    let (a, b) = (at[i], at[i + 1]);
    let u = (p[1] - a.0) / (b.0 - a.0);
    let mix = |x: f64, y: f64| x + (y - x) * u.clamp(0.0, 1.0);
    let g = mix(a.2, b.2);
    back(fit, shape, [p[0] * g, a.1 + (b.1 - a.1) * u, p[2] * g + mix(a.3, b.3)])
}

/// His bone `n` with a vertex at `p` (both at rest) → its place on Sora at rest, and Sora's bone.
pub(crate) fn place(fit: &Fit, shape: &Shape, n: &str, p: P) -> Result<(P, String)> {
    let (side, rest) = match n.split_once('_') {
        Some((s @ ("l" | "r"), r)) => (s, r),
        _ => ("", n),
    };
    let t = |x: &str| format!("{side}_{x}");
    let seg = |a: &str, b: &str, g: f64| fit.segment(p, &t(a), &t(b), &t(a), &t(b), g);
    // along a limb of his, 0 at its start; from one thickness to another
    let along = |a: &str, b: &str| -> Result<f64> {
        let (a, b) = (fit.s(a)?, fit.s(b)?);
        let d = sub(b, a);
        Ok(crate::vanitas::dot(sub(p, a), d) / crate::vanitas::dot(d, d))
    };
    let ease = |x: f64, y: f64, u: f64| x + (y - x) * u.clamp(0.0, 1.0);
    let wrist = |u: f64| ease(shape.foarm, (shape.foarm + shape.hand) / 2.0, (u - 0.75) / 0.25);
    Ok(match rest {
        "collar" => {
            // from the trunk's own map at the neck to the arm's at the shoulder, or the two meet in a ledge
            let u = along(&t("collar"), &t("uparm"))?.clamp(0.0, 1.0);
            let (a, b) = (trunk(fit, shape, p)?, seg("collar", "uparm", ease(shape.chest, shape.shoulder, u))?);
            (add(mul(a, 1.0 - u), mul(b, u)), n.into())
        }
        "uparm" | "uparm2" => (seg("uparm", "foarm", ease(shape.shoulder, shape.uparm, along(&t("uparm"), &t("foarm"))? / 0.5))?, t("uparm")),
        "foarm" => (seg("foarm", "hand", wrist(along(&t("foarm"), &t("hand"))?))?, n.into()),
        _ if n.ends_with("x_rot") => {
            let s = &n[..1];
            let f = |x: &str| format!("{s}_{x}");
            (fit.segment(p, &f("foarm"), &f("hand"), &f("foarm"), &f("hand"), wrist(along(&f("foarm"), &f("hand"))?))?, n.into())
        }
        "hand" => (seg("hand", "fing3c", shape.hand)?, n.into()),
        f if f.starts_with("fing") => {
            let root = &f[..5];
            let j = |l: char| t(&format!("{root}{l}"));
            // the tip turns and scales as the middle one, about its own joint
            let q = match f.as_bytes()[5] {
                b'c' => fit.segment(p, &j('c'), &j('b'), &j('c'), &j('b'), shape.hand)?,
                b'b' => fit.segment(p, &j('b'), &j('a'), &j('b'), &j('a'), shape.hand)?,
                _ => add(fit.t(n)?, sub(fit.segment(add(fit.s(&j('b'))?, sub(p, fit.s(n)?)), &j('b'), &j('a'), &j('b'), &j('a'), shape.hand)?, fit.t(&j('b'))?)),
            };
            (q, n.into())
        }
        "femur" => {
            let (top, knee) = (fit.s(n)?[1], fit.s(&t("tibia"))?[1]);
            let u = ((top - p[1]) / (0.6 * (top - knee))).clamp(0.0, 1.0);
            (seg("femur", "tibia", shape.thigh_top + (shape.thigh - shape.thigh_top) * u)?, n.into())
        }
        "tibia" => (seg("tibia", "foot", ease(shape.thigh, shape.shin, along(&t("tibia"), &t("foot"))? / 0.3))?, n.into()),
        "foot" | "toes" => {
            // his soles to Sora's floor; the foot as long as Sora's, his clips roll it about his toes
            let (a, b) = (fit.s(&t("foot"))?, fit.s(&t("toes"))?);
            let (ta, tb) = (fit.t(&t("foot"))?, fit.t(&t("toes"))?);
            // the length goes into the sole, less and less up to the ankle: a shaft as wide as his own
            let k = (tb[2] - ta[2]) / (b[2] - a[2]);
            let high = (p[1] - shape.sole) / (a[1] - shape.sole);
            let up = high.clamp(0.0, 1.0);
            let z = if p[2] < a[2] { ta[2] + (p[2] - a[2]) } else if p[2] > b[2] { tb[2] + (p[2] - b[2]) * shape.toe } else { ta[2] + (p[2] - a[2]) * k };
            let shaft = ta[2] + (p[2] - a[2]) * shape.shin;
            ([ta[0] + (p[0] - a[0]) * ease(shape.foot, shape.shin, up), high * ta[1], z + (shaft - z) * up.powf(0.7)], n.into())
        }
        "chest2" | "chest1" | "waist" => (trunk(fit, shape, p)?, n.into()),
        _ if is_head(n) => (trunk(fit, shape, p)?, n.into()),
        _ => (trunk(fit, shape, p)?, "hip".into()),
    })
}

/// A corner at `at` (Sora at rest) on his bone, the rest of the words from `like`.
pub(crate) fn corner(fit: &Fit, like: &MeshVertex, at: P, bone: usize, uv: [f32; 2], tex: u32) -> MeshVertex {
    let m: &Aff = &fit.tw[bone];
    let d = sub(at, m.t);
    let local = [0, 1, 2].map(|k| ((0..3).map(|j| d[j] * m.r[k][j]).sum::<f64>() as f32).to_bits());
    MeshVertex { q0: like.q0, q1: [local[0], local[1], local[2], (bone as u32) << 16 | (bone as u32 * 4)], q2: Some([uv[0].to_bits(), uv[1].to_bits(), 1.0f32.to_bits(), tex]) }
}

/// One of his corners on its way: its bone's name, its place on Sora, its texture place.
#[derive(Clone)]
struct Corner {
    tail: Option<(usize, usize)>,
    at: P,
    bone: usize,
    uv: [f32; 2],
}

/// The corner half way along an edge between two neighbouring columns of the coat, on the column in between.
fn middle(fit: &Fit, a: &Corner, b: &Corner) -> Result<Option<Corner>> {
    let (Some((ca, la)), Some((cb, lb))) = (a.tail, b.tail) else { return Ok(None) };
    let Some(m) = BETWEEN.iter().find(|m| (m.0, m.1) == (ca, cb) || (m.0, m.1) == (cb, ca)) else { return Ok(None) };
    let bone = m.2[la.min(lb).min(1)];
    Ok(Some(Corner { tail: None, at: mul(add(a.at, b.at), 0.5), bone: fit.ti(bone)?, uv: [(a.uv[0] + b.uv[0]) / 2.0, (a.uv[1] + b.uv[1]) / 2.0] }))
}

/// A draw list of his, on Sora: the head, its hair and any weapon left out (the suit's collar up to the jaw is on the body's
/// texture: kept, or the background shows between Sora's neck and the chest), the coat's panels cut in two.
fn body(fit: &Fit, list: &[MeshPacket], head_tex: usize) -> Result<Vec<RTri>> {
    let mut out: Vec<RTri> = Vec::new();
    let mut strip = 1 << 20;
    for t in extract(list)? {
        let names = t.v.map(|v| fit.snames.get(v.bone()).copied().unwrap_or(""));
        if t.tex as usize == head_tex || names.iter().any(|n| n.contains("hair")) || names.contains(&"head") && t.tex != 0 || names.iter().any(|n| n.starts_with("wep") || n.is_empty()) {
            continue;
        }
        let tex = t.tex + 2;
        let mut c = Vec::with_capacity(3);
        for (v, n) in t.v.iter().zip(names) {
            let p = fit.sw[v.bone()].point(v.pos().map(|x| x as f64));
            let (at, bone) = match tail_of(n) {
                Some((c, link)) => (skirt(fit, p)?, TAILS[c].5[link.min(2)].into()),
                None => place(fit, &SHAPE, n, p)?,
            };
            c.push(Corner { tail: tail_of(n), at, bone: fit.ti(&bone)?, uv: v.uv().unwrap_or([0.0; 2]) });
        }
        let mid = [middle(fit, &c[0], &c[1])?, middle(fit, &c[1], &c[2])?, middle(fit, &c[2], &c[0])?];
        let word = |k: &Corner| corner(fit, &t.v[2], k.at, k.bone, k.uv, tex);
        if mid.iter().all(|m| m.is_none()) {
            let v = [0, 1, 2].map(|i| MeshVertex { q0: t.v[i].q0, ..word(&c[i]) });
            out.push(RTri { v, tex, ..t });
            continue;
        }
        // the outline with the new corners, in the same order; fanned from a new corner, so no piece spans a whole panel
        let mut ring: Vec<(Corner, bool)> = Vec::new();
        for i in 0..3 {
            ring.push((c[i].clone(), false));
            if let Some(m) = &mid[i] {
                ring.push((m.clone(), true));
            }
        }
        let first = ring.iter().position(|x| x.1).unwrap_or(0);
        ring.rotate_left(first);
        for i in 1..ring.len() - 1 {
            strip += 1;
            out.push(RTri { v: [word(&ring[0].0), word(&ring[i].0), word(&ring[i + 1].0)], strip, pos: 0, tex });
        }
    }
    Ok(out)
}

pub(crate) fn fit<'a>(sora: &'a RecomSkeleton, dark: &'a RecomSkeleton) -> Fit<'a> {
    Fit { sw: dark.rest_world(), snames: dark.bones.iter().map(|b| b.name.as_str()).collect(), tw: sora.rest_world(), tnames: sora.bones.iter().map(|b| b.name.as_str()).collect() }
}

/// The group's model: `PL0001.MDL` with the body of `PL0201.MDL`.
pub fn model(mdl: &[u8], dark: &[u8]) -> Result<Vec<u8>> {
    let (sk, dk) = (RecomSkeleton::parse(mdl)?, RecomSkeleton::parse(dark)?);
    let fit = fit(&sk, &dk);
    let source = split_parts(dark)?.iter().map(|p| MdlPart::parse_bytes(p)).collect::<Result<Vec<_>>>()?;
    let source = source.into_iter().find(|p| p.textures.len() == 3).ok_or_else(|| Error::Format("Dark Riku: no part with three textures".into()))?;
    let names = source.texture_names();
    for (i, (n, _)) in TEXTURES.iter().enumerate() {
        if names[i] != *n {
            return bad(format!("Dark Riku: texture {i} is {}, not {n}", names[i]));
        }
    }
    let list_a = body(&fit, &source.list_a, 2)?;
    let list_b = body(&fit, source.list_b.as_deref().unwrap_or_default(), 2)?;
    if list_a.is_empty() || list_a.len() + list_b.len() < 500 {
        return bad("Dark Riku: no body in his model");
    }
    assemble(mdl, &sk, &fit, &list_a, &list_b, &TEXTURES.map(|t| t.1), Neck::Painted(COLLAR_UV))
}

/// What becomes of Sora's own neck, below his jaw.
pub(crate) enum Neck {
    /// Drawn with this place of texture 2.
    Painted([f32; 2]),
    /// His own, as it is: the body is joined to it.
    Whole,
}

/// Sora's model with his head and neck kept and the triangles `list_a` / `list_b` (`tex` 2 and up: `textures`) for the rest.
pub(crate) fn assemble(mdl: &[u8], sk: &RecomSkeleton, fit: &Fit, list_a: &[RTri], list_b: &[RTri], textures: &[&str], neck: Neck) -> Result<Vec<u8>> {
    let mut parts = split_parts(mdl)?;
    for part in parts.iter_mut() {
        let mut p = MdlPart::parse_bytes(part)?;
        let first = p.list_a.first().ok_or_else(|| Error::Format("Sora: a part with no draw list".into()))?;
        let (fmt, gif, regs) = (first.fmt, first.gif, first.regs);
        if fmt != FMT_TEXTURED && fmt != FMT_PLAIN {
            return bad("Sora: unknown packet format");
        }
        let textured = fmt == FMT_TEXTURED;
        if textured && p.textures.len() != 2 {
            return bad("Sora: not two textures");
        }
        let max = max_vertices(&p.list_a, if textured { 3 } else { 2 });
        let head = |list: &[MeshPacket]| -> Result<Vec<RTri>> {
            Ok(extract(list)?
                .into_iter()
                .filter(|t| t.v.iter().all(|v| fit.tnames.get(v.bone()).is_some_and(|n| is_head(n))))
                .map(|mut t| {
                    // his neck (not his jaw) in the collar's black
                    if let (true, Neck::Painted(uv), true) = (textured, &neck, t.v.iter().all(|v| fit.tnames[v.bone()].starts_with("neck"))) {
                        t.tex = 2;
                        for v in t.v.iter_mut() {
                            v.q2 = Some([uv[0].to_bits(), uv[1].to_bits(), 1.0f32.to_bits(), 2]);
                        }
                    }
                    t
                })
                .collect())
        };
        let done = |mut own: Vec<RTri>, his: &[RTri]| {
            own.extend(his.iter().cloned());
            own.sort_by_key(|t| if textured { t.tex } else { 0 });
            pack(&segments(&own.iter().collect::<Vec<_>>()), fmt, gif, regs, max)
        };
        let own_b = p.list_b.as_deref().map(head).transpose()?.unwrap_or_default();
        if textured {
            p.list_a = done(head(&p.list_a)?, list_a);
            let b = done(own_b, list_b);
            p.list_b = if b.is_empty() { None } else { Some(b) };
        } else {
            // the coat with the body: no plain part of the game's player models has a second list (Checked (files)), and with
            // one the game drew a huge see-through shape around him (fork owner, 2026-12-23, 0.198.75)
            let mut all = list_a.to_vec();
            all.extend(list_b.iter().cloned());
            all.extend(own_b);
            p.list_a = done(head(&p.list_a)?, &all);
            p.list_b = None;
        }
        if textured {
            for ours in textures {
                let mut n = [0u8; 32];
                n[..ours.len()].copy_from_slice(ours.as_bytes());
                p.textures.push(n);
            }
        }
        let lists: Vec<&[MeshPacket]> = std::iter::once(p.list_a.as_slice()).chain(p.list_b.as_deref()).collect();
        p.bounds = crate::keyblade::part_bounds(sk.bones.len(), &lists);
        *part = p.write_bytes()?;
    }
    Ok(join_parts(&parts))
}

/// Sora's pack `ann` with the coat's motion.
pub fn motion(ann: &[u8], mdl: &[u8], dark_mdl: &[u8], dark: &Dark) -> Result<Vec<u8>> {
    let (sk, dk) = (RecomSkeleton::parse(mdl)?, RecomSkeleton::parse(dark_mdl)?);
    let fit = fit(&sk, &dk);
    let mut columns: Vec<Column> = Vec::new();
    for (chain, leg, push, drag, phase, carriers) in &TAILS {
        let mut joints = Vec::new();
        let mut his = Vec::new();
        for l in LINKS {
            let n = format!("{chain}{l}");
            joints.push(skirt(&fit, fit.s(&n)?)?);
            his.push(dark.bone(&n)?);
        }
        // the hem: as far below the last joint as that is below the one before
        joints.push(add(joints[3], sub(joints[3], joints[2])));
        his.push(his[3]);
        let mut c = vec![None];
        for n in carriers {
            c.push(Some(fit.ti(n)?));
        }
        c.push(None);
        columns.push(Column { joints, carriers: c, dark: his, between: None, femur: fit.ti(&format!("{leg}_femur"))?, tibia: fit.ti(&format!("{leg}_tibia"))?, push: *push, drag: *drag, phase: *phase });
    }
    for (a, b, carriers) in &BETWEEN {
        // its second link reaches down to the hem
        let joints = [0, 1, 2, 4].map(|i| mul(add(columns[*a].joints[i], columns[*b].joints[i]), 0.5)).to_vec();
        let c = vec![None, Some(fit.ti(carriers[0])?), Some(fit.ti(carriers[1])?), None];
        let (femur, tibia) = (columns[*a].femur, columns[*a].tibia);
        columns.push(Column { joints, carriers: c, dark: Vec::new(), between: Some((*a, *b)), femur, tibia, push: (0.0, 0.0), drag: 0.0, phase: 0.0 });
    }
    coat(ann, &sk, &columns, dark, KEEP_OFF, Some(HAND))
}

/// The group's files, relative to the mod's `recom` root, all from the player's `Recom` archive.
pub fn build(arc: &Archive, keys: &KeyTable, sora_pack: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let (own, dark_mdl) = (read(arc, keys, 1, "MDL")?, read(arc, keys, DARK, "MDL")?);
    let mdl = model(&own, &dark_mdl)?;
    let ann = motion(sora_pack, &own, &dark_mdl, &Dark::parse(&dark_mdl, &read(arc, keys, DARK, "ANN")?)?)?;
    let his = pictures(arc, keys, DARK)?;
    let dds = TEXTURES.iter().map(|(from, to)| Ok((*to, picture(&his, from)?.to_vec()))).collect::<Result<Vec<_>>>()?;
    group_files(arc, keys, GROUP, mdl, ann, &dds)
}

/// A file of player group `g`.
pub(crate) fn read(arc: &Archive, keys: &KeyTable, g: u16, ext: &str) -> Result<Vec<u8>> {
    crate::install::read_recom(arc, keys, &crate::keyblade::resource_path(g, ext))
}

/// The PC textures of player group `g`.
pub(crate) fn pictures(arc: &Archive, keys: &KeyTable, g: u16) -> Result<Vec<HdAsset>> {
    let name = crate::keyblade::resource_path(g, "RTM");
    let entry = arc.find(&name).ok_or_else(|| Error::Format(format!("{name} not in Recom.hed")))?;
    Ok(decode_entry_full(keys, &arc.read_raw_entry(entry)?)?.1)
}

pub(crate) fn picture<'a>(all: &'a [HdAsset], name: &str) -> Result<&'a [u8]> {
    all.iter().find(|a| a.name.starts_with(name)).map(|a| a.data.as_slice()).ok_or_else(|| Error::Format(format!("no PC texture {name}")))
}

/// An outfit of Sora's as player group `group`: the model `mdl` (with his textures' names, given the group's own here), the pack
/// `ann`, his textures and the new ones (name, DDS).
pub(crate) fn group_files(arc: &Archive, keys: &KeyTable, group: u16, mut mdl: Vec<u8>, ann: Vec<u8>, dds: &[(&str, Vec<u8>)]) -> Result<Vec<(String, Vec<u8>)>> {
    use crate::keyblade::resource_path;
    let mdl_name = resource_path(group, "MDL");
    if arc.find(&mdl_name).is_some() {
        return bad(format!("{mdl_name} is already in Recom.hed"));
    }
    if rename(&mut mdl) == 0 {
        return bad("Sora's model names none of his textures");
    }
    let (rtm, mut hd, date) = raw_of(arc, keys, "RTM")?;
    let (txa, txa_hd, txa_date) = raw_of(arc, keys, "TXA")?;
    let mut textures = crate::rtm::Rtm::parse(&rtm)?;
    for (to, dds) in dds {
        let (e, a, _) = crate::keyblade::texture_entry(to, dds)?;
        textures.entries.push(e);
        hd.push(a);
    }
    Ok(vec![
        (mdl_name, mdl),
        (resource_path(group, "ANN"), ann),
        (format!("raw/{}", resource_path(group, "RTM")), build_plain_entry(&textures.write(), &hd, date)?),
        (format!("raw/{}", resource_path(group, "TXA")), build_plain_entry(&txa, &txa_hd, txa_date)?),
    ])
}

/// The bones' world matrices in frame `f` of a clip.
#[cfg(test)]
pub(crate) fn posed(sk: &RecomSkeleton, c: &crate::ann::Clip, f: f64) -> Vec<Aff> {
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
    w
}

/// `<prefix>_OUT`: the triangles posed in the frames of `<prefix>_SHOTS` (slot:frame,...), for renders (`kh outfit`).
#[cfg(test)]
pub(crate) fn dump(sk: &RecomSkeleton, ann: &crate::ann::Ann, tris: &[RTri], prefix: &str) {
    let Ok(out) = std::env::var(format!("{prefix}_OUT")) else { return };
    std::fs::create_dir_all(&out).unwrap();
    // at rest, with the bones: for measuring the proportions
    let rest = sk.rest_world();
    let mut txt: String = sk.bones.iter().zip(&rest).map(|(b, m)| format!("bone {} {} {} {}\n", b.name, m.t[0], m.t[1], m.t[2])).collect();
    for t in tris {
        let v: Vec<String> = t.v.iter().map(|v| {
            let q = rest[v.bone()].point(v.pos().map(|x| x as f64));
            format!("{} {} {} {}", sk.bones[v.bone()].name, q[0], q[1], q[2])
        }).collect();
        txt += &format!("tri {} {}\n", t.tex, v.join(" "));
    }
    std::fs::write(format!("{out}/rest.txt"), txt).unwrap();
    let shots = std::env::var(format!("{prefix}_SHOTS")).unwrap_or("1:0,2:8,3:6,163:9,4:10,166:7,167:10,7:4".into());
    for s in shots.split(',') {
        let (slot, f) = s.split_once(':').unwrap();
        let Some(c) = ann.slots.get(slot.parse::<usize>().unwrap()).and_then(|s| s.clip.as_ref()) else { continue };
        let w = posed(sk, c, f.parse().unwrap());
        let mut txt = String::new();
        for t in tris {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the segment `a..b` goes through the triangle `t`.
    fn crosses(a: P, b: P, t: [P; 3]) -> bool {
        let cross = |x: P, y: P| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
        let dot = |x: P, y: P| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
        let (d, e, g) = (sub(b, a), sub(t[1], t[0]), sub(t[2], t[0]));
        let h = cross(d, g);
        let k = dot(e, h);
        if k.abs() < 1e-12 { return false; }
        let s = sub(a, t[0]);
        let u = dot(s, h) / k;
        let q = cross(s, e);
        let (v, w) = (dot(d, q) / k, dot(g, q) / k);
        u >= 0.0 && v >= 0.0 && u + v <= 1.0 && (0.0..=1.0).contains(&w)
    }

    /// Sora as he is, the measure for the outfits' proportions. Owner's install (`RECOM_GAME`), `SORA_OUT`.
    #[test]
    fn dumps_sora_himself() {
        let (Ok(g), Ok(out)) = (std::env::var("RECOM_GAME"), std::env::var("SORA_OUT")) else { return };
        let g = std::path::PathBuf::from(g);
        let keys = crate::install::keys(&g).unwrap();
        let arc = crate::install::recom_archive(&g).unwrap();
        let mdl = read(&arc, &keys, 1, "MDL").unwrap();
        let ann = std::env::var("SORA_PACK").ok().map_or_else(|| read(&arc, &keys, 1, "ANN").unwrap(), |p| std::fs::read(p).unwrap());
        let sk = RecomSkeleton::parse(&mdl).unwrap();
        let parts: Vec<MdlPart> = split_parts(&mdl).unwrap().iter().map(|p| MdlPart::parse_bytes(p).unwrap()).collect();
        let part = parts.iter().find(|p| p.list_a[0].fmt == FMT_TEXTURED).unwrap();
        let mut tris = extract(&part.list_a).unwrap();
        tris.extend(extract(part.list_b.as_deref().unwrap_or_default()).unwrap());
        dump(&sk, &crate::ann::Ann::parse(&ann).unwrap(), &tris, "SORA");
        let own = pictures(&arc, &keys, 1).unwrap();
        for (i, n) in part.texture_names().iter().enumerate() {
            eprintln!("texture {i} {n}");
            std::fs::write(format!("{out}/{n}.dds"), picture(&own, n).unwrap()).unwrap();
        }
    }

    #[test]
    fn every_carrier_is_used_once_and_none_is_a_sleeve() {
        let mut all: Vec<&str> = TAILS.iter().flat_map(|t| t.5).chain(BETWEEN.iter().flat_map(|b| b.2)).collect();
        assert_eq!(all.len(), 43);
        assert!(all.iter().all(|n| !n.contains("sleev") && !n.contains("arm")));
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), 43);
    }

    #[test]
    fn tail_names() {
        assert_eq!(tail_of("l_skt2c"), Some((1, 1)));
        assert_eq!(tail_of("s_skt1a"), Some((8, 3)));
        assert_eq!(tail_of("s_skt2a"), None);
        assert_eq!(tail_of("l_hand"), None);
    }

    /// Owner's install (`RECOM_GAME`): the part without textures has one draw list, as in every player model of the game.
    #[test]
    fn the_plain_part_has_one_list() {
        let Ok(g) = std::env::var("RECOM_GAME") else { return };
        let g = std::path::PathBuf::from(g);
        let keys = crate::install::keys(&g).unwrap();
        let arc = crate::install::recom_archive(&g).unwrap();
        let read = |n: &str| crate::install::read_recom(&arc, &keys, n).unwrap();
        let ours = model(&read("PLAYER/0001/PL0001.MDL"), &read("PLAYER/0201/PL0201.MDL")).unwrap();
        let parts: Vec<MdlPart> = split_parts(&ours).unwrap().iter().map(|p| MdlPart::parse_bytes(p).unwrap()).collect();
        let plain: Vec<&MdlPart> = parts.iter().filter(|p| p.list_a[0].fmt == FMT_PLAIN).collect();
        assert_eq!(plain.len(), 1);
        assert!(plain[0].list_b.is_none());
    }

    /// Owner's install (`RECOM_GAME`): the group builds, and the coat's triangles against the legs are measured in every clip
    /// (`DARK_REPORT`: a line per clip); `DARK_OUT`: posed triangles of some frames, for renders. `DARK_PACK`: the built
    /// `PL0001.ANN` (with the KH1 motions).
    #[test]
    fn builds_sora_in_dark_rikus_outfit() {
        let Ok(g) = std::env::var("RECOM_GAME") else { return };
        let g = std::path::PathBuf::from(g);
        let keys = crate::install::keys(&g).unwrap();
        let arc = crate::install::recom_archive(&g).unwrap();
        let own = std::env::var("DARK_PACK").ok().map_or_else(|| crate::install::read_recom(&arc, &keys, "PLAYER/0001/PL0001.ANN").unwrap(), |p| std::fs::read(p).unwrap());
        let files = build(&arc, &keys, &own).unwrap();
        let mdl = &files[0].1;
        crate::mdl::Mdl::parse(mdl).unwrap();
        let p0 = MdlPart::parse_bytes(&split_parts(mdl).unwrap()[0]).unwrap();
        assert_eq!(p0.texture_names().len(), 4);
        assert!(!mdl.windows(8).any(|w| w == b"n_zz100_" || w == b"n_zz120_"), "no texture name shared with Sora or Dark Riku");
        let sk = RecomSkeleton::parse(mdl).unwrap();
        let ann = crate::ann::Ann::parse(&files[1].1).unwrap();
        let mut tris = extract(&p0.list_a).unwrap();
        let in_a = tris.len();
        tris.extend(extract(p0.list_b.as_deref().unwrap_or_default()).unwrap());
        eprintln!("triangles: list A {in_a}, list B {}", tris.len() - in_a);
        let world = |c: &crate::ann::Clip, f: f64| posed(&sk, c, f);
        let carriers: Vec<usize> = TAILS.iter().flat_map(|t| t.5).chain(BETWEEN.iter().flat_map(|b| b.2)).map(|n| sk.find(n).unwrap()).collect();
        let cloth: Vec<&RTri> = tris.iter().filter(|t| t.v.iter().filter(|v| carriers.contains(&v.bone())).count() >= 2).collect();
        assert!(!cloth.is_empty());
        if let Ok(out) = std::env::var("DARK_REPORT") {
            let mut places = std::collections::HashMap::new();
            let b = |n: &str| sk.find(n).unwrap();
            let rest = sk.rest_world();
            // each leg bone's own radius along it, from the mesh as drawn (10 slices, the mean of its corners)
            let slices = |a: usize, e: usize| {
                let ax = sub(rest[e].t, rest[a].t);
                let l2 = (0..3).map(|k| ax[k] * ax[k]).sum::<f64>();
                let mut sums = [(0.0f64, 0usize); 10];
                for v in tris.iter().flat_map(|t| t.v.iter()).filter(|v| v.bone() == a) {
                    let q = sub(rest[a].point(v.pos().map(|x| x as f64)), rest[a].t);
                    let u = (0..3).map(|k| q[k] * ax[k]).sum::<f64>() / l2;
                    if (0.0..1.0).contains(&u) {
                        let d = sub(q, mul(ax, u));
                        let s = &mut sums[(u * 10.0) as usize];
                        *s = (s.0 + (0..3).map(|k| d[k] * d[k]).sum::<f64>().sqrt(), s.1 + 1);
                    }
                }
                let mut out = [0.0f64; 10];
                for i in 0..10 {
                    out[i] = if sums[i].1 > 0 { sums[i].0 / sums[i].1 as f64 } else if i > 0 { out[i - 1] } else { 0.0 };
                }
                out
            };
            let legs = [("l_femur", "l_tibia"), ("l_tibia", "l_foot"), ("r_femur", "r_tibia"), ("r_tibia", "r_foot")].map(|(x, y)| (b(x), b(y), slices(b(x), b(y))));
            eprintln!("inside a leg: radius of the thigh {:.3?} shin {:.3?}", legs[0].2, legs[1].2);
            let mut report = String::new();
            for (i, s) in ann.slots.iter().enumerate() {
                let Some(c) = s.clip.as_ref().filter(|c| c.bones as usize == sk.bones.len()) else { continue };
                let (mut n, mut inside, mut worst, mut jolt) = (0usize, 0usize, (0.0f64, 0), (0.0f64, 0));
                let mut before: Vec<P> = Vec::new();
                let (mut under, mut hands) = (0.0f64, (0usize, 0usize));
                for f in 0..c.frames as usize {
                    let w = world(c, f as f64);
                    let sides = [("l_hand", "l_fing3a"), ("r_hand", "r_fing3a")];
                    let hip = w[b("hip")];
                    let mut now = Vec::new();
                    for t in &cloth {
                        let p = t.v.map(|v| w[v.bone()].point(v.pos().map(|x| x as f64)));
                        // in the hips' space, so only the coat's own jolts count
                        for q in p { under = under.max(-q[1]); }
                        for (h, e) in sides {
                            // the hand's axis against the triangle
                            hands.1 += 1;
                            if crosses(w[b(h)].t, w[b(e)].t, p) { hands.0 += 1; }
                        }
                        now.push(crate::math::vm(sub(p[2], hip.t), &crate::math::tr(&hip.r)));
                        for (x, y) in [(0.33, 0.33), (0.5, 0.0), (0.0, 0.5), (0.5, 0.5), (0.15, 0.7), (0.7, 0.15), (0.15, 0.15)] {
                            let q = add(add(mul(p[0], x), mul(p[1], y)), mul(p[2], 1.0 - x - y));
                            n += 1;
                            let deep = legs.iter().map(|(a, e, r)| {
                                let (a, e) = (*a, *e);
                                let ax = sub(w[e].t, w[a].t);
                                let u = (0..3).map(|k| (q[k] - w[a].t[k]) * ax[k]).sum::<f64>() / (0..3).map(|k| ax[k] * ax[k]).sum::<f64>();
                                // the thigh's root is inside the coat's top anyway
                                if !(0.1..1.0).contains(&u) { return 0.0; }
                                let d = sub(q, add(w[a].t, mul(ax, u)));
                                r[(u * 10.0) as usize] - (0..3).map(|k| d[k] * d[k]).sum::<f64>().sqrt()
                            }).fold(0.0, f64::max);
                            if deep > 0.01 {
                                inside += 1;
                                let mut names = t.v.map(|v| sk.bones[v.bone()].name.as_str());
                                names.sort_unstable();
                                *places.entry(format!("{} {} {}", names[0], names[1], names[2])).or_insert(0usize) += 1;
                            }
                            if deep > worst.0 { worst = (deep, f); }
                        }
                    }
                    for (x, y) in before.iter().zip(&now) {
                        let d = sub(*x, *y);
                        let d = (0..3).map(|k| d[k] * d[k]).sum::<f64>().sqrt();
                        if d > jolt.0 { jolt = (d, f); }
                    }
                    before = now;
                }
                report += &format!("{i:4} {:10} {:4}f  inside {:5.2} %  deepest {:4.1} cm (f{})  fastest {:5.1} cm/f (f{})  under the floor {:4.1} cm  hand through {:4} times\n", String::from_utf8_lossy(&c.name).trim_end_matches('\0'), c.frames, 100.0 * inside as f64 / n as f64, worst.0 * 100.0, worst.1, jolt.0 * 100.0, jolt.1, under * 100.0, hands.0);
            }
            std::fs::write(out, report).unwrap();
            let mut places: Vec<_> = places.into_iter().collect();
            places.sort_by_key(|x| std::cmp::Reverse(x.1));
            for (k, n) in places.iter().take(14) {
                eprintln!("inside a leg: {n:6} {k}");
            }
        }
        dump(&sk, &ann, &tris, "DARK");
    }
}
