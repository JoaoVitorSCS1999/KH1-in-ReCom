//! KH1 FM's party battle AI, regular attacks: engine-free, KH1 units (y down), 60 Hz frames.
//! Source: workspace `knowledge/KH1/kh1-party-battle.md` (§ Target, § Regular attacks, §
//! Movement in battle). Magic, items, special attacks and knock-out are not here.

use crate::follow::Motion;
use kh1_core::params::GRAVITY;
use kh1_core::Vec3;

/// Target search radius, and the distance at which a target is dropped.
const SEARCH: f32 = 500.0;
const DROP: f32 = 600.0;
/// Sora this far away: the member goes back to him.
const LEASH: f32 = 1400.0;
/// Rows from here are [`SPECIALS`]; the Tornado's.
const SPECIAL: usize = 16;
/// Hop away after an attack: speed (units / frame); its length is an Assumption.
const HOP_SPEED: f32 = 14.0;
const HOP_FRAMES: f32 = 8.0;
/// A leap attack's height is capped here; the landing motion after it, frames.
const LEAP_MAX: f32 = 190.0;
const LAND_FRAMES: f32 = 20.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Enemy {
    pub id: u32,
    pub pos: Vec3,
}

/// Donald's spells built so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spell {
    Fire,
    Blizzard,
    Thunder,
    Cure,
    /// Goofy's: heals (3 MP), gives MP (2 MP).
    Evolution,
    MpGift,
}

/// What a member's magic may do this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Magic {
    /// MP points and maximum (each of these spells costs one).
    pub mp: u32,
    pub max: u32,
    /// Sora at 33 % HP or less.
    pub sora_low: bool,
    /// The enemy Sora has locked on: the members take it.
    pub focus: Option<u32>,
    /// Goofy's equipped actions.
    pub kit: Kit,
}

/// Goofy's equipped special attacks and support actions.
#[derive(Clone, Copy, Debug, Default)]
pub struct Kit {
    pub charge: bool,
    pub rocket: bool,
    pub tornado: bool,
    pub evolution: bool,
    pub mp_gift: bool,
    /// Another member at 33 % MP or less.
    pub ally_needs_mp: bool,
}

/// Assumption: a cast's frames, and the one it lets go on.
const CAST_FRAMES: f32 = 60.0;
const RELEASE_AT: f32 = 30.0;

/// One of KH1's regular swings: its reach (horizontal; height is target − self, negative above),
/// its clip's frames, the frame the blow is first live, and for a leap how much of the height gap
/// it does not rise (`knowledge/KH1/kh1-party-battle.md` § 5.1).
struct Swing {
    motion: Motion,
    far: f32,
    height: (f32, f32),
    frames: f32,
    /// The blow is live in `[hit, off)`.
    hit: f32,
    off: f32,
    leap: Option<f32>,
}

/// Goofy's specials (row power +4 / +8 / −10; 1 MP each). Assumption: their live frames (the clips
/// are 134, 68 and 80 frames long).
const SPECIALS: [(Swing, i32); 3] = [
    (Swing { motion: Motion::Charge, far: 450.0, height: (-200.0, 0.0), frames: 134.0, hit: 40.0, off: 100.0, leap: None }, 4),
    (Swing { motion: Motion::Rocket, far: 300.0, height: (-450.0, -50.0), frames: 68.0, hit: 16.0, off: 48.0, leap: None }, 8),
    (Swing { motion: Motion::Tornado, far: 600.0, height: (-500.0, 0.0), frames: 80.0, hit: 16.0, off: 68.0, leap: None }, -10),
];


/// Donald (member 0), then Goofy.
const SWINGS: [&[Swing]; 2] = [
    &[
        Swing { motion: Motion::Swing, far: 200.0, height: (-120.0, 0.0), frames: 64.0, hit: 38.0, off: 44.0, leap: None },
        Swing { motion: Motion::LeapSwing, far: 300.0, height: (-400.0, -120.0), frames: 50.0, hit: 6.0, off: 24.0, leap: Some(30.0) },
    ],
    &[
        Swing { motion: Motion::Swing, far: 200.0, height: (-160.0, 0.0), frames: 80.0, hit: 28.0, off: 40.0, leap: None },
        Swing { motion: Motion::Swing2, far: 250.0, height: (-160.0, 0.0), frames: 84.0, hit: 28.0, off: 46.0, leap: None },
        Swing { motion: Motion::LeapSwing, far: 350.0, height: (-350.0, -160.0), frames: 48.0, hit: 6.0, off: 20.0, leap: Some(50.0) },
        Swing { motion: Motion::LeapSwing2, far: 350.0, height: (-550.0, -160.0), frames: 48.0, hit: 10.0, off: 22.0, leap: Some(50.0) },
    ],
];
/// Assumption: the enemy's part radius.
const RADIUS: f32 = 40.0;

/// KH1's leap at frame `t`: height above the take-off for a leap of `h` (`0x1402AF960`), rising
/// for `T = sqrt(2h/g)` frames, then falling at most 20 a frame.
fn leap_height(h: f32, t: f32) -> f32 {
    use std::f32::consts::FRAC_PI_2;
    let top = (2.0 * h / GRAVITY).sqrt();
    if h <= 0.0 {
        0.0
    } else if t <= top {
        h * ((t / top * FRAC_PI_2).sin() * FRAC_PI_2).sin()
    } else {
        let fallen = t - top;
        let capped = 20.0 / GRAVITY;
        let drop = if fallen <= capped { GRAVITY * fallen * fallen / 2.0 } else { 200.0 / GRAVITY + 20.0 * (fallen - capped) };
        (h - drop).max(0.0)
    }
}

fn cast_motion(spell: Spell, t: f32) -> Motion {
    match spell {
        Spell::Fire if t < RELEASE_AT => Motion::FireWindup,
        Spell::Fire => Motion::FireRelease,
        Spell::Blizzard => Motion::Blizzard,
        Spell::Thunder => Motion::Thunder,
        // Goofy's support plays his cast slot (his idle) until its motion is known.
        Spell::Cure | Spell::Evolution | Spell::MpGift => Motion::Cure,
    }
}

fn flat(a: Vec3, b: Vec3) -> f32 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// The nearest enemy to the member within the search radius, else the one nearest Sora.
pub fn pick(me: Vec3, sora: Vec3, enemies: &[Enemy]) -> Option<Enemy> {
    let nearest = |from: Vec3| {
        enemies
            .iter()
            .filter(|e| flat(e.pos, from) <= SEARCH)
            .min_by(|a, b| flat(a.pos, from).total_cmp(&flat(b.pos, from)))
            .copied()
    };
    nearest(me).or_else(|| nearest(sora))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// No target: the field follow.
    Follow,
    /// Walk or run at the target.
    Approach(Vec3),
    /// Play `motion` facing `yaw`, moving at `velocity`; `hit` on the frame the blow lands.
    /// `hit`: the blow is live this frame on that enemy; it lands only if the weapon reaches it
    /// ([`Fighter::landed`]). `air`: a leap carries the body (`velocity` has the vertical part, y down).
    /// `bonus`: the attack's own power over Strength; `spend`: it costs 1 MP, this frame.
    Attack { motion: Motion, yaw: f32, velocity: Vec3, hit: Option<Enemy>, air: bool, bonus: i32, spend: bool },
    /// Cast `spell`; `release` on the frame it lets go.
    Cast { spell: Spell, motion: Motion, yaw: f32, target: Option<Enemy>, release: bool },
    /// Stand or hop, facing the target.
    Wait { yaw: f32, velocity: Vec3 },
}

#[derive(Default)]
pub struct Fighter {
    target: Option<u32>,
    /// The attack playing: its row (in [`SWINGS`], or a special), frames so far, the frame from
    /// which it may hit again, at whom, the yaw set at its start, and the height it leaps.
    swing: Option<(usize, f32, f32, u32, f32, f32)>,
    /// The cast playing: the spell, frames so far, at whom.
    cast: Option<(Spell, f32, u32)>,
    /// Frames of standing left, and of hopping with its velocity.
    hold: f32,
    hop: (f32, Vec3),
    seed: u32,
}

impl Fighter {
    fn roll(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(0x343FD).wrapping_add(0x269E_C3);
        ((self.seed >> 16) & 0x7FFF) as f32 / 32768.0
    }

    fn begin(&mut self, spell: Spell, at: u32, yaw: f32) -> Order {
        self.cast = Some((spell, 0.0, at));
        Order::Cast { spell, motion: cast_motion(spell, 0.0), yaw, target: None, release: false }
    }

    /// The cast going on, if one is.
    fn casting(&mut self, step: f32, me: Vec3, enemies: &[Enemy]) -> Option<Order> {
        let (spell, t, at) = self.cast?;
        let now = t + step;
        if now >= CAST_FRAMES {
            self.cast = None;
            self.hold = 24.0;
            return None;
        }
        self.cast = Some((spell, now, at));
        let target = enemies.iter().find(|e| e.id == at).copied();
        let yaw = target.map_or(0.0, |e| (e.pos.x - me.x).atan2(e.pos.z - me.z));
        let release = t < RELEASE_AT && now >= RELEASE_AT;
        Some(Order::Cast { spell, motion: cast_motion(spell, now), yaw, target, release })
    }

    /// The live blow reached its enemy: no more of it this swing.
    pub fn landed(&mut self) {
        if let Some(swing) = &mut self.swing {
            swing.2 = f32::INFINITY;
        }
    }

    /// One frame for member `who` (0 Donald, 1 Goofy).
    pub fn update(&mut self, who: usize, step: f32, me: Vec3, sora: Vec3, enemies: &[Enemy], magic: Magic) -> Order {
        if let Some(order) = self.casting(step, me, enemies) {
            return order;
        }
        // Goofy's support comes before his attacks: a low Sora, then a low ally's MP.
        if who == 1 && self.swing.is_none() {
            let face = (sora.x - me.x).atan2(sora.z - me.z);
            if magic.kit.evolution && magic.sora_low && magic.mp >= 3 {
                return self.begin(Spell::Evolution, 0, face);
            }
            if magic.kit.mp_gift && magic.kit.ally_needs_mp && magic.mp >= 2 {
                return self.begin(Spell::MpGift, 0, face);
            }
        }
        // Cure does not wait for a target.
        if who == 0 && self.swing.is_none() && magic.mp > 0 && magic.sora_low {
            return self.begin(Spell::Cure, 0, (sora.x - me.x).atan2(sora.z - me.z));
        }
        // Enemies no swing can reach by height are not targets.
        let reachable: Vec<Enemy> = enemies
            .iter()
            .filter(|e| {
                let height = e.pos.y - me.y;
                SWINGS[who.min(1)].iter().any(|s| height >= s.height.0 - RADIUS && height <= s.height.1 + RADIUS)
            })
            .copied()
            .collect();
        let enemies = reachable.as_slice();
        // The target stays while it lives and is near the member or Sora.
        let held = self
            .target
            .and_then(|id| enemies.iter().find(|e| e.id == id))
            .filter(|e| flat(e.pos, me) < DROP || flat(e.pos, sora) < DROP)
            .copied();
        let locked = magic.focus.and_then(|id| enemies.iter().find(|e| e.id == id)).copied();
        let target = locked.or(held).or_else(|| pick(me, sora, enemies));
        self.target = target.map(|e| e.id);
        let Some(target) = target.filter(|_| flat(me, sora) < LEASH) else {
            *self = Fighter { seed: self.seed, ..Fighter::default() };
            return Order::Follow;
        };
        let yaw = (target.pos.x - me.x).atan2(target.pos.z - me.z);
        let still = Vec3::new(0.0, 0.0, 0.0);
        let swings = SWINGS[who.min(1)];
        if let Some((row, t, again, at, aim, h)) = self.swing {
            let (swing, bonus) = if row >= SPECIAL { (&SPECIALS[row - SPECIAL].0, SPECIALS[row - SPECIAL].1) } else { (&swings[row], 0) };
            let t = t + step;
            // The blow is live on the enemy the swing began at, until it lands once.
            let live = t >= again && t >= swing.hit && t < swing.off;
            let struck = enemies.iter().find(|e| live && e.id == at).copied();
            // A leap lands at twice its rise; the landing motion replaces what plays.
            let land = 2.0 * (2.0 * h / GRAVITY).sqrt();
            let total = if h > 0.0 { land + LAND_FRAMES } else { swing.frames };
            if t < total {
                self.swing = Some((row, t, again, at, aim, h));
                let air = h > 0.0 && t < land;
                let vy = if air { leap_height(h, t - step) - leap_height(h, t) } else { 0.0 };
                let motion = if h > 0.0 && t >= land {
                    Motion::Land
                } else if air && t >= swing.frames {
                    Motion::Fall
                } else {
                    swing.motion
                };
                return Order::Attack { motion, yaw: aim, velocity: Vec3::new(0.0, vy / step.max(0.001), 0.0), hit: struck, air, bonus, spend: false };
            }
            self.swing = None;
            // Half the time a hop back or to a side, else hold 24..48 frames.
            if self.roll() < 127.0 / 256.0 {
                let turn = [std::f32::consts::PI, 1.05, -1.05][(self.roll() * 3.0) as usize % 3];
                let away = yaw + turn;
                self.hop = (HOP_FRAMES, Vec3::new(away.sin() * HOP_SPEED, 0.0, away.cos() * HOP_SPEED));
            } else {
                self.hold = 24.0 + self.roll() * 24.0;
            }
        }
        if self.hop.0 > 0.0 {
            self.hop.0 -= step;
            return Order::Wait { yaw, velocity: self.hop.1 };
        }
        if self.hold > 0.0 {
            self.hold -= step;
            return Order::Wait { yaw, velocity: still };
        }
        let distance = flat(me, target.pos);
        let height = target.pos.y - me.y;
        // KH1: offensive magic ahead of the swings, when this frame's willingness roll passes
        // (127 x MP / max MP / 256).
        if who == 0 && magic.mp > 0 && self.roll() < 127.0 * magic.mp as f32 / magic.max.max(1) as f32 / 256.0 {
            let mut spells = Vec::new();
            if distance <= 1000.0 && (distance > 200.0 || (-110.0..=50.0).contains(&height)) {
                spells.push(Spell::Fire);
            }
            let blizzard = if distance <= 160.0 { -150.0..=50.0 } else { -300.0..=200.0 };
            if distance <= 700.0 && blizzard.contains(&height) {
                spells.push(Spell::Blizzard);
            }
            if distance <= 800.0 {
                spells.push(Spell::Thunder);
            }
            if !spells.is_empty() {
                let spell = spells[((self.roll() * spells.len() as f32) as usize).min(spells.len() - 1)];
                return self.begin(spell, target.id, yaw);
            }
        }
        // A special Goofy has equipped and can pay, ahead of the swings (KH1's higher frequency),
        // on the same willingness roll as magic.
        if who == 1 && magic.mp > 0 && self.roll() < 127.0 * magic.mp as f32 / magic.max.max(1) as f32 / 256.0 {
            let on = [magic.kit.charge, magic.kit.rocket, magic.kit.tornado];
            let ready: Vec<usize> = (0..3)
                .filter(|&i| {
                    let s = &SPECIALS[i].0;
                    on[i] && distance <= s.far + RADIUS && height >= s.height.0 - RADIUS && height <= s.height.1 + RADIUS
                })
                .collect();
            if !ready.is_empty() {
                let i = ready[((self.roll() * ready.len() as f32) as usize).min(ready.len() - 1)];
                self.swing = Some((SPECIAL + i, 0.0, 0.0, target.id, yaw, 0.0));
                let (s, bonus) = (&SPECIALS[i].0, SPECIALS[i].1);
                return Order::Attack { motion: s.motion, yaw, velocity: still, hit: None, air: false, bonus, spend: true };
            }
        }
        // Any swing whose range box holds the target, evenly.
        let eligible: Vec<usize> = (0..swings.len())
            .filter(|&i| {
                let s = &swings[i];
                distance <= s.far + RADIUS && height >= s.height.0 - RADIUS && height <= s.height.1 + RADIUS
            })
            .collect();
        if eligible.is_empty() {
            return Order::Approach(target.pos);
        }
        let row = eligible[((self.roll() * eligible.len() as f32) as usize).min(eligible.len() - 1)];
        let swing = &swings[row];
        let h = swing.leap.map_or(0.0, |short| (-height - short).clamp(0.0, LEAP_MAX));
        self.swing = Some((row, 0.0, 0.0, target.id, yaw, h));
        Order::Attack { motion: swing.motion, yaw, velocity: still, hit: None, air: h > 0.0, bonus: 0, spend: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, z: f32) -> Vec3 {
        Vec3::new(x, 0.0, z)
    }

    #[test]
    fn picks_near_the_member_else_near_sora() {
        let e = [Enemy { id: 1, pos: at(0.0, 300.0) }, Enemy { id: 2, pos: at(0.0, 100.0) }];
        assert_eq!(pick(at(0.0, 0.0), at(0.0, 0.0), &e).unwrap().id, 2);
        assert_eq!(pick(at(0.0, -2000.0), at(0.0, 0.0), &e).unwrap().id, 2);
        assert!(pick(at(0.0, 3000.0), at(0.0, -3000.0), &e).is_none());
    }

    #[test]
    fn approaches_swings_hits_once_then_pauses() {
        let mut f = Fighter::default();
        let far = [Enemy { id: 1, pos: at(0.0, 400.0) }];
        assert_eq!(f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &far, Magic::default()), Order::Approach(far[0].pos));
        let near = [Enemy { id: 1, pos: at(0.0, 150.0) }];
        let (mut hits, mut waits) = (0, 0);
        for _ in 0..90 {
            match f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &near, Magic::default()) {
                Order::Attack { hit: Some(_), .. } => {
                    hits += 1;
                    f.landed();
                }
                Order::Wait { .. } => waits += 1,
                _ => (),
            }
        }
        assert_eq!(hits, 1);
        assert!(waits > 0);
    }

    #[test]
    fn a_swing_never_hits_another_enemy_and_unreachable_ones_are_ignored() {
        let mut f = Fighter::default();
        let first = [Enemy { id: 1, pos: at(0.0, 150.0) }];
        f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &first, Magic::default());
        let other = [Enemy { id: 2, pos: at(0.0, 450.0) }];
        for _ in 0..30 {
            let order = f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &other, Magic::default());
            assert!(!matches!(order, Order::Attack { hit: Some(_), .. }));
        }
        let below = [Enemy { id: 3, pos: Vec3::new(0.0, 300.0, 100.0) }];
        assert_eq!(Fighter::default().update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &below, Magic::default()), Order::Follow);
    }

    #[test]
    fn a_leap_attack_rises_by_the_gap_and_lands() {
        let mut f = Fighter::default();
        let up = [Enemy { id: 1, pos: Vec3::new(0.0, -220.0, 100.0) }];
        let (mut height, mut top, mut landed) = (0.0f32, 0.0f32, false);
        for _ in 0..90 {
            if let Order::Attack { motion, velocity, .. } = f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &up, Magic::default()) {
                height += velocity.y;
                top = top.min(height);
                landed |= motion == Motion::Land;
            }
        }
        // 220 - 30 = 190.
        assert!((top + 190.0).abs() < 3.0, "rose {top}");
        assert!(landed);
    }

    #[test]
    fn donald_casts_with_mp_and_cures_a_low_sora_first() {
        let magic = Magic { mp: 3, max: 3, sora_low: true, ..Magic::default() };
        let mut f = Fighter::default();
        let mut released = 0;
        for _ in 0..70 {
            if let Order::Cast { spell, release, .. } = f.update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &[], magic) {
                assert_eq!(spell, Spell::Cure);
                released += u32::from(release);
            }
            if released > 0 {
                break;
            }
        }
        assert_eq!(released, 1);
        assert_eq!(Fighter::default().update(1, 1.0, at(0.0, 0.0), at(0.0, 0.0), &[], magic), Order::Follow);
    }

    #[test]
    fn goofy_uses_an_equipped_special_and_pays_once() {
        let magic = Magic { mp: 2, max: 2, kit: Kit { rocket: true, ..Kit::default() }, ..Magic::default() };
        let up = [Enemy { id: 1, pos: Vec3::new(0.0, -300.0, 200.0) }];
        let mut f = Fighter::default();
        let mut spent = 0;
        for _ in 0..600 {
            if let Order::Attack { motion: Motion::Rocket, spend: true, bonus, .. } = f.update(1, 1.0, at(0.0, 0.0), at(0.0, 0.0), &up, magic) {
                assert_eq!(bonus, 8);
                spent += 1;
                break;
            }
        }
        assert_eq!(spent, 1);
    }

    #[test]
    fn the_locked_enemy_is_taken_over_a_nearer_one() {
        let e = [Enemy { id: 1, pos: at(0.0, 300.0) }, Enemy { id: 2, pos: at(0.0, 600.0) }];
        let magic = Magic { focus: Some(2), ..Magic::default() };
        assert_eq!(Fighter::default().update(0, 1.0, at(0.0, 0.0), at(0.0, 0.0), &e, magic), Order::Approach(e[1].pos));
    }

    #[test]
    fn follows_with_no_enemy_or_far_from_sora() {
        let mut f = Fighter::default();
        assert_eq!(f.update(1, 1.0, at(0.0, 0.0), at(0.0, 0.0), &[], Magic::default()), Order::Follow);
        let e = [Enemy { id: 1, pos: at(0.0, 100.0) }];
        assert_eq!(f.update(1, 1.0, at(0.0, 0.0), at(0.0, 2000.0), &e, Magic::default()), Order::Follow);
    }
}
