//! Donald's and Goofy's KH1 field motions, baked from the player's installed archives.

use std::path::Path;
use kh1_anim::Rig;
use kh1_formats::{mdls::Skeleton, mset::MotionSet};
use crate::{
    bad, install, Result,
    ann::{name16, Ann, Slot},
    convert::{bone_map, encode_clip, locals_for, ClipSpec, Target},
    math::{tr, unscale, vm, Aff, I3},
    mdl::RecomSkeleton,
};

/// KH1 motion requests baked: idle, walk, run, jump, apex, fall, land, swing, leap swing, flinch,
/// knock-back, air flinch, air knock-back, knocked out, get up, second swing, second leap swing, Fire's wind-up and release,
/// Thunder, Cure, Charge, Rocket, Tornado, Blizzard; with whether each loops.
pub const REQUESTS: [(u16, bool); 25] = [
    (0, true), (1, true), (2, true), (4, false), (5, false), (6, true), (7, false), (200, false),
    (204, false), (0x48, false), (0x4C, false), (0x4E, false), (0x50, false), (0x43, false),
    (0x44, false), (201, false), (205, false), (0x36, false), (0x3D, false), (0x38, false),
    (0x39, false), (202, false), (203, false), (207, false),
    (0x37, false),
];
/// Slot of the first appended clip, after Re:CoM's own 13; the others follow in request order.
pub const FIRST_SLOT: u32 = 13;
/// Re:CoM's idle, which holds the weapon by its grip (slot 8 is an airborne attack).
const GRIP_SLOT: usize = 1;

/// The first clips (idle .. land) come again after [`REQUESTS`], with the weapon hidden: KH1's
/// members hold nothing outside battle.
pub const FIELD_CLIPS: usize = 7;
/// Every clip appended.
pub const CLIPS: usize = REQUESTS.len() + FIELD_CLIPS;

/// One party member's files and rig.
pub struct Friend {
    /// For log lines.
    pub name: &'static str,
    /// Re:CoM's PLAYER group.
    pub group: u32,
    /// The motion pack Re:CoM's entity loads.
    pub ann: &'static str,
    mdl: &'static str,
    kh1: &'static str,
    bones: (usize, usize),
    /// First of the three weapon bones (parent the root).
    weapon: usize,
    /// Re:CoM bone to KH1 bone, where the rest positions do not decide it.
    map: &'static [(usize, usize)],
    /// Bones that keep their Re:CoM local transform.
    keep: &'static [usize],
}

/// Donald, then Goofy.
pub const FRIENDS: [Friend; 2] = [
    Friend {
        name: "Donald",
        group: 401,
        ann: "PLAYER/0401/PL0401.ANN",
        mdl: "PLAYER/0401/PL0401.MDL",
        kh1: "xa_ex_0040",
        bones: (90, 189),
        weapon: 87,
        // Measured rest positions and parent chains.
        map: &[
            (22, 44), (23, 103), (24, 106), (25, 107), (26, 110), (27, 113), (28, 116),
            (29, 117), (30, 120), (31, 121), (32, 124), (33, 125), (34, 128), (35, 129),
            (36, 47), (37, 48), (38, 136), (39, 137), (40, 51), (41, 52), (42, 53), (43, 56),
            (44, 59), (45, 62), (46, 65), (47, 68), (48, 87), (49, 88), (50, 89), (51, 90),
            (52, 91), (53, 71), (54, 74), (55, 77), (56, 80),
            (59, 100), (60, 94), (61, 95), (62, 96), (63, 97), (64, 140), (65, 143),
            (66, 144), (67, 147), (68, 150), (69, 151), (70, 158), (71, 159), (72, 154),
            (73, 155), (74, 162), (75, 163), (76, 166), (77, 167), (78, 132), (79, 133),
        ],
        // The KH1 ribbon channels do not fit these two hat joints.
        keep: &[57, 58],
    },
    Friend {
        name: "Goofy",
        group: 402,
        ann: "PLAYER/0402/PL0402.ANN",
        mdl: "PLAYER/0402/PL0402.MDL",
        kh1: "xa_ex_0050",
        bones: (92, 191),
        weapon: 89,
        map: &[],
        keep: &[],
    },
];

/// Generate a member's extended motion pack from the installed files.
pub fn build(game: &Path, friend: &Friend) -> Result<Vec<u8>> {
    let keys = install::keys(game)?;
    let recom = install::recom_archive(game)?;
    let kh1 = install::kh1(game, keys.clone())?;
    let source = kh1.read(&format!("{}.mdls", friend.kh1))?;
    let motion = kh1.read(&format!("{}.mset", friend.kh1))?;
    let target = install::read_recom(&recom, &keys, friend.mdl)?;
    let ann = install::read_recom(&recom, &keys, friend.ann)?;
    bake(friend, &source, &motion, &target, &ann)
}

/// KH1's battle table from the installed files (the party's growth).
pub fn btltbl(game: &Path) -> Result<Vec<u8>> {
    let kh1 = install::kh1(game, install::keys(game)?)?;
    Ok(kh1.read("btltbl.bin")?)
}

/// Whether `pack` is a pack this module made (any version), so it may be replaced.
pub fn is_ours(pack: &[u8]) -> bool {
    Ann::parse(pack).is_ok_and(|ann| {
        ann.slots.get(FIRST_SLOT as usize).is_some_and(|s| s.name.starts_with(b"f00"))
    })
}

fn inverse_rigid(matrix: Aff) -> Aff {
    let (rotation, _) = unscale(&matrix.r);
    let r = tr(&rotation);
    let t = vm(matrix.t.map(|coordinate| -coordinate), &r);
    Aff { r, t }
}

fn bake(friend: &Friend, mdls: &[u8], mset: &[u8], mdl: &[u8], ann: &[u8]) -> Result<Vec<u8>> {
    let name = friend.name;
    let mset = MotionSet::parse(mset)?;
    let skel = RecomSkeleton::parse(mdl)?;
    let mut ann = Ann::parse(ann)?;
    if skel.bones.len() != friend.bones.0 || ann.slots.len() != FIRST_SLOT as usize {
        return bad(format!("{name}: unexpected Re:CoM rig or original motion slots"));
    }
    let source = Skeleton::parse(mdls)?;
    if source.bones.len() != friend.bones.1 {
        return bad(format!("{name}: unexpected KH1 source rig"));
    }
    let mut map = bone_map(&source, &skel);
    for &(target, source) in friend.map {
        map[target] = Some(source);
    }
    for &index in friend.keep {
        map[index] = None;
    }
    if (1..friend.weapon).any(|i| map[i].is_none() && !friend.keep.contains(&i)) {
        return bad(format!("{name}: incomplete body bone map"));
    }
    let Some(hand) = skel.bones.iter().position(|b| b.name == "WeaponR") else {
        return bad(format!("{name}: no WeaponR bone"));
    };
    let Some(sample) = ann.slots[GRIP_SLOT].clip.clone() else {
        return bad(format!("{name}: missing the original ready pose"));
    };
    if sample.bones as usize != skel.bones.len() {
        return bad(format!("{name}: model and ANN bone counts differ"));
    }
    let sample_world = {
        let mut world = Vec::new();
        for (i, bone) in skel.bones.iter().enumerate() {
            let local = sample.sample(i, 0.);
            let r = crate::math::rot_xyz(local.r[0], local.r[1], local.r[2]);
            let pose = Aff { r, t: local.t };
            world.push(if bone.parent < 0 { pose } else { pose.mul(&world[bone.parent as usize]) });
        }
        world
    };
    let grip = sample_world[friend.weapon].mul(&inverse_rigid(sample_world[hand]));
    let original_count = ann.slots.len();
    let all = REQUESTS.into_iter().chain(REQUESTS.into_iter().take(FIELD_CLIPS));
    for (n, (id, looped)) in all.enumerate() {
        let hidden = n >= REQUESTS.len();
        // Donald has one swing of each kind: the second's slot takes the first.
        // Goofy casts nothing: his idle fills the casts' slots.
        let same_kind = match id {
            201 => 200,
            205 => 204,
            0x36..=0x39 | 0x3D => 0,
            // Donald has no shield moves.
            202 | 203 | 207 => 0,
            _ => id,
        };
        let Some((entry, motion)) = mset.motion_for(id.into()).or_else(|| mset.motion_for(same_kind.into())) else {
            return bad(format!("{name}: KH1 motion request {id} is missing"));
        };
        let mut rig = Rig::from_mdls(mdls)?;
        rig.start_motion(motion);
        let spec = ClipSpec {
            name: format!("f{:03}_{:03}", friend.group % 100, original_count + n),
            looped,
            root_motion: entry.root_motion(),
            blend: 8,
        };
        let mut rows: Vec<Vec<[f64; 9]>> = Vec::new();
        for f in 0..motion.frames {
            let pose = rig.pose(motion, f as f32);
            let mut world = vec![Aff::IDENTITY];
            if entry.root_motion() {
                let rt = pose.root_travel;
                world[0].t = [rt[0] as f64 * 0.01, -rt[1] as f64 * 0.01, -rt[2] as f64 * 0.01];
            }
            for (i, bone) in skel.bones.iter().enumerate().skip(1) {
                let candidate = match (i, map[i]) {
                    (i, _) if i == friend.weapon => grip.mul(&world[hand]),
                    (i, _) if i == friend.weapon + 1 || i == friend.weapon + 2 => {
                        let local = sample.sample(i, 0.);
                        Aff { r: crate::math::rot_xyz(local.r[0], local.r[1], local.r[2]), t: local.t }.mul(&world[bone.parent as usize])
                    }
                    (_, Some(j)) => {
                        let mut target = Aff::kh1_to_recom(&pose.world[j]);
                        if i == 1 {
                            target.r = I3;
                        }
                        target
                    }
                    _ => bone.local.mul(&world[bone.parent as usize]),
                };
                world.push(candidate);
            }
            let targets = world.iter().map(|w| {
                let (u, s) = unscale(&w.r);
                Target { u, s, p: w.t }
            }).collect::<Vec<_>>();
            let mut row = locals_for(&skel, &targets, None, rows.last().map(Vec::as_slice));
            if hidden {
                // The weapon's root shrunk to nothing takes its child bones with it.
                row[friend.weapon][6..9].fill(0.001);
            }
            if !row.iter().flatten().all(|value| value.is_finite()) {
                return bad(format!("{name}: invalid pose in request {id}, frame {f}"));
            }
            rows.push(row);
        }
        let clip = encode_clip(&spec, &rows);
        ann.slots.push(Slot { name: name16(&spec.name), clip: Some(clip) });
    }
    Ok(ann.to_bytes())
}
