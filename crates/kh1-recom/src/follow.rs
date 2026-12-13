//! KH1 FM's field party follow AI (Donald and Goofy), engine-free: KH1 units (y down), KH1 yaw
//! (forward `(sin, 0, cos)`), 60 Hz frames. Source: workspace `knowledge/KH1/kh1-party-field.md`
//! § Field follow AI; numbers are KH1's unless a line says Assumption.

use kh1_core::math::wrap_angle;
use kh1_core::params::GRAVITY;
use kh1_core::Vec3;

/// Formation distance (table `0x140504F28` [2]).
const SLOT_DISTANCE: f32 = 140.0;
/// Formation point directions: side and behind (`0x140505DE0` / `0x140505DF0`).
const SLOT_SIDE: f32 = 0.86;
const SLOT_BEHIND: f32 = 0.51;
/// Horizontal distance to Sora: stop, run, and stop again once arrived.
const STOP: f32 = 140.0;
const RUN: f32 = 220.0;
const START: f32 = 170.0;
const WALK_SPEED: f32 = 2.0;
const RUN_SPEED: f32 = 8.0;
const TURN: f32 = std::f32::consts::PI / 16.0;
const TRAIL: usize = 40;
const TRAIL_SPACING: f32 = 40.0;
/// Jump height (stats `+0x10`) and largest fall per frame.
const JUMP_HEIGHT: f32 = 190.0;
const FALL_CAP: f32 = 20.0;
/// How long the landing motion holds a standing member (KH1's land clip is 20 frames).
const LAND_FRAMES: f32 = 20.0;
/// Assumption: the apex motion shows for the last frames of the rise.
const APEX_FRAMES: f32 = 6.0;
/// Frames without moving after which a walking or running member shows standing.
const STILL: f32 = 8.0;
/// How far above a blocked member Sora must be for it to jump (Assumption).
const CLIMB: f32 = 60.0;
/// Height still counted as standing. Assumption: the engine's mover rests a body slightly above
/// the floor the ray finds.
const GROUND: f32 = 15.0;
const WARP_COOLDOWN: f32 = 240.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Idle,
    Walk,
    Run,
    Jump,
    Apex,
    Fall,
    Land,
    /// Regular attacks (`crate::party_ai`).
    Swing,
    LeapSwing,
    /// Hit, knocked out and getting up (`crate::party_state`).
    Flinch,
    Knock,
    AirFlinch,
    AirKnock,
    Down,
    Rise,
    /// Goofy's second swing and leap swing (requests 201 and 205).
    Swing2,
    LeapSwing2,
    /// Donald's casts.
    FireWindup,
    FireRelease,
    Thunder,
    Cure,
    /// Goofy's specials.
    Charge,
    Rocket,
    Tornado,
    Blizzard,
}

#[derive(Clone, Copy, Debug)]
pub struct Leader {
    pub pos: Vec3,
    pub yaw: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Body {
    pub pos: Vec3,
    pub yaw: f32,
    /// Height above the floor, `f32::INFINITY` with no floor in reach.
    pub floor: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Out {
    /// Displacement per frame; y down.
    pub velocity: Vec3,
    pub yaw: f32,
    pub motion: Motion,
    /// Put the member here instead (KH1's warp).
    pub warp: Option<Vec3>,
    /// Put the member on the floor below (it stands on it).
    pub snap: bool,
}

/// Sora's last positions, newest first.
#[derive(Default)]
pub struct Trail(Vec<Vec3>, bool);

impl Trail {
    pub fn record(&mut self, pos: Vec3) {
        // KH1's "Sora moved this frame": a new entry.
        self.1 = false;
        if self.0.is_empty() {
            self.0 = vec![pos; TRAIL];
        } else if (pos - self.0[0]).length() > TRAIL_SPACING {
            self.0.rotate_right(1);
            self.0[0] = pos;
            self.1 = true;
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// The two formation points, behind Sora and to each side.
pub fn formation(leader: Leader) -> [Vec3; 2] {
    let (s, c) = leader.yaw.sin_cos();
    [-1.0f32, 1.0].map(|side| {
        let x = side * SLOT_SIDE * SLOT_DISTANCE;
        let back = SLOT_BEHIND * SLOT_DISTANCE;
        Vec3::new(leader.pos.x + c * x - s * back, leader.pos.y, leader.pos.z - s * x - c * back)
    })
}

fn flat_distance(a: Vec3, b: Vec3) -> f32 {
    (a.x - b.x).hypot(a.z - b.z)
}

/// Members do not stand inside each other: the push, per frame, that takes `a` away from `b`.
/// Assumption: stands in for KH1's actor collision.
pub fn separate(a: Vec3, b: Vec3) -> Vec3 {
    const APART: f32 = 80.0;
    let (dx, dz) = (a.x - b.x, a.z - b.z);
    let d = dx.hypot(dz);
    if d >= APART {
        Vec3::new(0.0, 0.0, 0.0)
    } else if d < 0.01 {
        Vec3::new(2.0, 0.0, 0.0)
    } else {
        let push = ((APART - d) * 0.2).min(4.0);
        Vec3::new(dx / d * push, 0.0, dz / d * push)
    }
}

/// Which formation point each member takes: the closest member-point pair first.
pub fn assign(points: [Vec3; 2], members: [Option<Vec3>; 2]) -> [usize; 2] {
    let mut best = (f32::INFINITY, 0, 0);
    for (m, pos) in members.iter().enumerate() {
        let Some(pos) = pos else { continue };
        for (p, point) in points.iter().enumerate() {
            let d = flat_distance(*pos, *point);
            if d < best.0 {
                best = (d, m, p);
            }
        }
    }
    let mut out = [0, 1];
    out[best.1] = best.2;
    out[1 - best.1] = 1 - best.2;
    out
}

#[derive(Default)]
pub struct Member {
    levels: [f32; 5],
    arrived: bool,
    stuck: f32,
    cooldown: f32,
    /// The member's position and wanted direction last frame.
    last: Option<(Vec3, Option<Vec3>)>,
    /// Frames into a jump, while rising.
    rise: Option<f32>,
    fall_speed: f32,
    airborne: bool,
    land: f32,
    /// Frames on the ground without really moving, while wanting to.
    still: f32,
}

impl Member {
    /// Something else moves the body this frame (a leap attack): no fall builds up.
    pub fn lift(&mut self) {
        self.rise = None;
        self.fall_speed = 0.0;
    }

    /// One frame of `step` 60 Hz frames. `point` is this member's formation point.
    pub fn update(&mut self, step: f32, leader: Leader, body: Body, point: Vec3, trail: &Trail) -> Out {
        let to_leader = leader.pos - body.pos;
        let distance = flat_distance(leader.pos, body.pos);
        let level = if self.arrived {
            if distance <= START { 0.0 } else { 10.0 }
        } else if distance <= STOP {
            0.0
        } else if distance >= RUN {
            20.0
        } else {
            10.0
        };
        self.levels.rotate_right(1);
        self.levels[0] = level;
        let average: f32 = self.levels.iter().sum::<f32>() / 5.0;
        let speed = if average < 5.0 {
            0.0
        } else if average < 15.0 {
            WALK_SPEED
        } else {
            RUN_SPEED
        };
        if level != 0.0 {
            self.arrived = false;
        } else if speed == 0.0 {
            self.arrived = true;
        }

        let toward = point - body.pos;
        let dir = if self.arrived || speed == 0.0 {
            // Standing: face roughly Sora (0.4 × the vector to him + the facing).
            Vec3::new(0.4 * to_leader.x + body.yaw.sin(), 0.0, 0.4 * to_leader.z + body.yaw.cos())
        } else {
            Vec3::new(toward.x, 0.0, toward.z)
        };
        let mut yaw = body.yaw;
        if dir.x != 0.0 || dir.z != 0.0 {
            let delta = wrap_angle(dir.x.atan2(dir.z) - body.yaw);
            yaw = wrap_angle(body.yaw + delta.clamp(-TURN * step, TURN * step));
        }
        // Never step past the point.
        let reach = flat_distance(point, body.pos);
        let speed = speed.min(reach / step.max(0.001));
        let flat = if speed > 0.0 && reach > 0.0 {
            Vec3::new(toward.x / reach * speed, 0.0, toward.z / reach * speed)
        } else {
            Vec3::new(0.0, 0.0, 0.0)
        };

        // Stuck: wanted to move last frame and did not get at least half way that way.
        let blocked = match self.last {
            Some((last, Some(want))) => {
                let moved = body.pos - last;
                moved.x * want.x + moved.z * want.z < 0.5 * (want.x * want.x + want.z * want.z) * step
            }
            _ => false,
        };
        if to_leader.y.abs() > 600.0 {
            self.stuck += 20.0 * step;
        } else if blocked {
            self.stuck += step;
        } else if distance < 500.0 {
            // Assumption: stands in for KH1's line-of-sight reset.
            self.stuck = 0.0;
        }
        // The clip follows what the member really does, not what it wants (a wall, a point it
        // is already on): after a few frames without moving it stands.
        match self.last {
            Some((last, _)) if flat_distance(body.pos, last) < 0.5 * step => self.still += step,
            _ => self.still = 0.0,
        }
        self.last = Some((body.pos, (speed > 0.0).then_some(flat)));

        self.cooldown = (self.cooldown - step).max(0.0);
        if (self.stuck >= 160.0 || (self.stuck >= 80.0 && trail.1)) && self.cooldown == 0.0 {
            // Assumption: KH1 picks an off-screen trail point; a point ten back stands in.
            if let Some(&to) = trail.0.get(10) {
                *self = Member { cooldown: WARP_COOLDOWN, ..Member::default() };
                return Out { velocity: Vec3::new(0.0, 0.0, 0.0), yaw, motion: Motion::Idle, warp: Some(to), snap: false };
            }
        }

        // Obstacle jump: KH1 jumps a wall it touches, to get up it. With no wall probe here:
        // blocked for a while and Sora well above (Assumption). Never just for being blocked: a
        // member against an enemy or the other member jumped over and over (0.198.54's log).
        let grounded = self.rise.is_none() && body.floor <= GROUND + self.fall_speed * step;
        let above = body.pos.y - leader.pos.y > CLIMB;
        if grounded && blocked && above && self.stuck >= 20.0 && self.stuck < 80.0 {
            self.rise = Some(0.0);
        }

        let rise_time = (2.0 * JUMP_HEIGHT / GRAVITY).sqrt();
        let mut vy = 0.0;
        let mut snap = false;
        let motion;
        if let Some(t) = self.rise {
            let t = t + step;
            vy = -GRAVITY * (rise_time - t).max(0.0);
            self.rise = (t < rise_time).then_some(t);
            self.airborne = true;
            motion = if rise_time - t < APEX_FRAMES { Motion::Apex } else { Motion::Jump };
        } else if !grounded {
            self.fall_speed = (self.fall_speed + GRAVITY * step).min(FALL_CAP);
            vy = self.fall_speed.min(body.floor / step.max(0.001));
            self.airborne = true;
            motion = Motion::Fall;
        } else {
            snap = body.floor != 0.0;
            self.fall_speed = 0.0;
            if std::mem::take(&mut self.airborne) {
                self.land = LAND_FRAMES;
            }
            self.land = (self.land - step).max(0.0);
            let moving = speed >= 0.5 && self.still <= STILL;
            motion = if moving && average >= 15.0 {
                Motion::Run
            } else if moving {
                Motion::Walk
            } else if self.land > 0.0 {
                Motion::Land
            } else {
                Motion::Idle
            };
        }
        Out { velocity: Vec3::new(flat.x, vy, flat.z), yaw, motion, warp: None, snap }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leader(z: f32) -> Leader {
        Leader { pos: Vec3::new(0.0, 0.0, z), yaw: 0.0 }
    }

    fn body(z: f32) -> Body {
        Body { pos: Vec3::new(0.0, 0.0, z), yaw: 0.0, floor: 0.0 }
    }

    #[test]
    fn formation_points_are_behind_and_to_each_side() {
        let [a, b] = formation(leader(0.0));
        assert!((a.x + b.x).abs() < 1e-3 && (b.x - 120.4).abs() < 1e-3);
        assert!((a.z + 71.4).abs() < 1e-3 && (b.z + 71.4).abs() < 1e-3);
    }

    #[test]
    fn members_push_apart() {
        let a = Vec3::new(0.0, 0.0, 0.0);
        assert!(separate(a, a).x > 0.0);
        assert!(separate(Vec3::new(-10.0, 0.0, 0.0), a).x < 0.0);
        assert_eq!(separate(Vec3::new(200.0, 0.0, 0.0), a).x, 0.0);
    }

    #[test]
    fn closest_pair_is_assigned_first() {
        let points = formation(leader(0.0));
        assert_eq!(assign(points, [Some(points[1]), Some(points[1])]), [1, 0]);
        assert_eq!(assign(points, [None, Some(points[0])]), [1, 0]);
    }

    #[test]
    fn stands_near_walks_between_and_runs_far() {
        for (distance, motion) in [(130.0, Motion::Idle), (200.0, Motion::Walk), (400.0, Motion::Run)] {
            let mut m = Member::default();
            let mut out = None;
            for _ in 0..8 {
                out = Some(m.update(1.0, leader(distance), body(0.0), Vec3::new(0.0, 0.0, distance - 70.0), &Trail::default()));
                m.last = None;
            }
            assert_eq!(out.unwrap().motion, motion, "{distance}");
        }
    }

    #[test]
    fn wanting_to_walk_without_moving_shows_standing() {
        let mut m = Member::default();
        let mut motion = Motion::Walk;
        for _ in 0..30 {
            motion = m.update(1.0, leader(200.0), body(0.0), Vec3::new(0.0, 0.0, 130.0), &Trail::default()).motion;
        }
        assert_eq!(motion, Motion::Idle);
    }

    #[test]
    fn falls_without_a_floor_and_lands() {
        let mut m = Member::default();
        let mut b = body(0.0);
        b.floor = f32::INFINITY;
        let out = m.update(1.0, leader(100.0), b, b.pos, &Trail::default());
        assert_eq!(out.motion, Motion::Fall);
        assert!(out.velocity.y > 0.0);
        let out = m.update(1.0, leader(100.0), body(0.0), Vec3::new(0.0, 0.0, 0.0), &Trail::default());
        assert_eq!(out.motion, Motion::Land);
    }

    #[test]
    fn blocked_on_level_ground_never_jumps() {
        let mut m = Member::default();
        for _ in 0..300 {
            let out = m.update(1.0, leader(400.0), body(0.0), Vec3::new(0.0, 0.0, 330.0), &Trail::default());
            assert_ne!(out.motion, Motion::Jump);
        }
    }

    #[test]
    fn jumps_when_blocked_then_warps_when_it_stays_blocked() {
        let mut m = Member::default();
        let mut trail = Trail::default();
        trail.record(Vec3::new(0.0, 0.0, 400.0));
        let (mut jumped, mut warped) = (false, false);
        for _ in 0..300 {
            // y is down: Sora 100 units up.
            let mut up = leader(400.0);
            up.pos.y = -100.0;
            let out = m.update(1.0, up, body(0.0), Vec3::new(0.0, 0.0, 330.0), &trail);
            jumped |= out.motion == Motion::Jump;
            warped |= out.warp.is_some();
        }
        assert!(jumped && warped);
    }
}
