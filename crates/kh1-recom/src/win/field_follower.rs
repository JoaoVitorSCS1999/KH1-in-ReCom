//! Donald and Goofy in Sora's field rooms and battles (opt-in): native CEntity actors with their PLAYER
//! groups, moved by KH1's follow rules (`crate::follow`) through Re:CoM's `CMovement`.
//! See workspace knowledge/ReCoM/recom-battle-entry.md for the field and friend lifetimes.

use super::hook::{self, Hook};
use super::movement::{func, is_main_sora, orig, rd, rd_vec, wr, COLLIDE};
use super::{base, log, va};
use crate::sites::{data, Site};
use super::kh1_thrown::FLAGS as BULLET_FLAGS;
use super::magic::{Desc, DescInitFn, FactoryFn, ManagerFn, MoverFn, SerialFn, DESC_INIT, FACTORY, SHOT_MANAGER, SHOT_MOVER, SHOT_SERIAL};
use crate::follow::{self, Body, Leader, Member, Motion, Trail};
use crate::mp::Mp;
use crate::party_abilities::id::*;
use crate::party_ai::{Enemy, Fighter, Kit, Magic, Order, Spell};
use crate::party_abilities;
use crate::party_growth;
use crate::party_state::{Reaction, Vitals};
use crate::units::{frames_to_units, to_kh1, to_recom, units_to_frames, yaw_to_kh1, yaw_to_recom, METRES_PER_UNIT};
use kh1_core::Vec3;
use kh1_recom_assets::friends::{self, Friend};
use std::path::Path;
use std::sync::{
    atomic::{AtomicU32, AtomicUsize, Ordering},
    Mutex, OnceLock,
};

/// Friends-met bits (save flag 0x22): Donald 1; Goofy 2 is an Assumption (3 once both are met).
const MET: [u64; 2] = [1, 2];
/// `CMovement`: position, velocity per 60 Hz frame, yaw, collision object.
const POS: usize = 0x30;
const VEL: usize = 0x80;
/// The rotation vector (x, yaw, z, w).
const ANGLES: usize = 0x50;

// `CEntity`'s update (vtable `+0x08`), Sora's too, in the field and in battle. It returns early by
// itself for a stopped entity ([`stopped`]). The nine bytes are three pushes and a whole `lea`.
const UPDATE: Site = Site {
    name: "party: entity update",
    rva: 0x001A_59A0,
    expect: &[0x40, 0x55, 0x53, 0x57, 0x48, 0x8D, 0x6C, 0x24, 0xB9],
};
const TEARDOWN: Site = Site {
    name: "party: field teardown",
    rva: 0x001A_F420,
    expect: &[0x40, 0x53, 0x48, 0x83, 0xEC, 0x20],
};
const BATTLE_TEARDOWN: Site = Site {
    name: "party: battle teardown",
    rva: 0x001A_E0A0,
    expect: &[0x40, 0x53, 0x48, 0x83, 0xEC, 0x20],
};
/// The player manager (parent of friend actors) and the in-battle flag.
const PLAYER_MANAGER: u64 = 0x0087_B6B8;
const IN_BATTLE: u64 = 0x0087_B858;

static ORIG_UPDATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_TEARDOWN: AtomicUsize = AtomicUsize::new(0);
static ORIG_BATTLE_TEARDOWN: AtomicUsize = AtomicUsize::new(0);
/// The player-side collision list; 0 until the game made it.
const PLAYER_LIST: u64 = 0x0087_A838;
/// The members' handles, for `is_member`.
static HANDLES: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
/// KH1's battle table, for the page's lists and costs.
static BTLTBL: OnceLock<Vec<u8>> = OnceLock::new();
/// The members' Strength (KH1's), for their blows.
static STRENGTH: [AtomicU32; 2] = [AtomicU32::new(1), AtomicU32::new(1)];
/// Re:CoM's height where Sora last stood (f32 bits): the floor where no ray finds one.
static GROUND_Y: AtomicU32 = AtomicU32::new(0);
/// `0x1401F3C00(player)`: not 0 in the air.
const GROUND_TEST: u32 = 0x001F_3C00;
/// The members' actors, read by the update hook without the lock.
static ACTORS: [AtomicUsize; 2] = [AtomicUsize::new(0), AtomicUsize::new(0)];
static PARTY: Mutex<Option<Party>> = Mutex::new(None);

#[derive(Default)]
struct Slot {
    actor: usize,
    queued: bool,
    /// Failed creations in this room.
    failures: u32,
    /// The actor's handle (`+0x20`): it still names the actor while it exists.
    handle: u32,
    /// Its own `CCollBody`, which enemy attacks test (0: none).
    body: usize,
    /// Whether that body is enabled.
    open: bool,
    brain: Member,
    fighter: Fighter,
    /// A blow landed since the last frame.
    hit_charge: bool,
    /// The knock-back's velocity and its frames left.
    push: ([f32; 2], f32),
    /// Berserk's Strength, while it applies.
    berserk: i32,
    /// The last blow's enemy, its HP before it, and the frames until it is read again.
    blow: Option<(u32, i32, bool)>,
    /// This swing's hit serial, and the weapon's far end last frame.
    serial: u32,
    prev_far: Option<Vec3>,
    motion: Motion,
}

#[derive(Default)]
struct Party {
    room: Option<(i32, u16, bool)>,
    /// Room, battle flag and Sora, last logged.
    seen: (u16, i32, bool),
    /// HP and knock-out, kept across rooms (by level, not yet saved).
    vitals: [Option<Vitals>; 2],
    /// What they have equipped, as of Sora's last frame.
    kit: [party_abilities::Member; 2],
    /// MP, KH1's (points and charge).
    mp: [Option<Mp>; 2],
    /// Which members' motion packs are in place.
    ready: [bool; 2],
    slots: [Slot; 2],
    trail: Trail,
    /// KH1's battle table, for the members' growth; the level last reported.
    btltbl: Vec<u8>,
    level: u32,
}

#[repr(C, align(16))]
struct GameVector([f32; 4]);

type FieldFn = unsafe extern "win64" fn(usize);
type IntFn = unsafe extern "win64" fn(i32) -> i32;
type RoomFn = unsafe extern "win64" fn() -> u16;
type VarFn = unsafe extern "win64" fn(u32, u32) -> u64;
type LoadedFn = unsafe extern "win64" fn(i32, i32) -> u64;
type QueueFn = unsafe extern "win64" fn(u32);
type AllocateFn = unsafe extern "win64" fn(usize) -> usize;
type FindTaskFn = unsafe extern "win64" fn(u32) -> usize;
type ConstructFn = unsafe extern "win64" fn(usize, usize, u32, usize) -> usize;
type LoadFn = unsafe extern "win64" fn(usize, u32, u32, u32) -> u8;
type DeleteFn = unsafe extern "win64" fn(usize, u32) -> usize;
type VectorFn = unsafe extern "win64" fn(usize, *const GameVector);
type CollisionFn = unsafe extern "win64" fn(usize, i32);
type CollideFn = unsafe extern "win64" fn(usize, i32) -> i32;
type StopFn = unsafe extern "win64" fn() -> u32;
type ObjectFn = unsafe extern "win64" fn(u32) -> usize;
type BodyFn = unsafe extern "win64" fn(usize);
type BodyInitFn = unsafe extern "win64" fn(usize, i32, i32, u32, i32);
type GroundFn = unsafe extern "win64" fn(usize) -> u32;
type BoneFn = unsafe extern "win64" fn(usize, i32) -> usize;
type MotionFn = unsafe extern "win64" fn(usize, u32, u32, u32, i32, u32, u32);

pub(super) unsafe fn install(image: usize, game_dir: &Path, live: &Path, on: bool) {
    // The setting, or the marker file of the earlier test builds.
    // The pilot marker counts in development builds only: a release never turns the (unfinished) party on.
    if !on && !(cfg!(feature = "dev") && game_dir.join("kh1-recom-donald-pilot").is_file()) {
        return;
    }
    let ready = [0, 1].map(|i| match place_motion_pack(game_dir, live, &friends::FRIENDS[i]) {
        Ok(()) => true,
        Err(error) => {
            log(&format!("field follower: {} has no KH1 clips: {error}", friends::FRIENDS[i].name));
            false
        }
    });
    let hooks = [
        Hook { site: &UPDATE, ours: update as *const () as usize, original: &ORIG_UPDATE },
        Hook { site: &TEARDOWN, ours: teardown as *const () as usize, original: &ORIG_TEARDOWN },
        Hook {
            site: &BATTLE_TEARDOWN,
            ours: battle_teardown as *const () as usize,
            original: &ORIG_BATTLE_TEARDOWN,
        },
    ];
    if hook::install_all(image, &hooks) {
        if let Ok(mut party) = PARTY.lock() {
            let btltbl = friends::btltbl(game_dir).unwrap_or_else(|error| {
                log(&format!("party: no KH1 battle table, no growth: {error}"));
                Vec::new()
            });
            let _ = BTLTBL.set(btltbl.clone());
            *party = Some(Party { ready, btltbl, ..Party::default() });
        }
        log("party: Donald and Goofy enabled in Sora's field rooms and battles");
    }
}

fn place_motion_pack(game: &Path, live: &Path, friend: &Friend) -> Result<(), String> {
    let pack = friends::build(game, friend).map_err(|error| error.to_string())?;
    let path = live.join(friend.ann);
    match std::fs::read(&path) {
        Ok(existing) if existing == pack => return Ok(()),
        Ok(existing) if !friends::is_ours(&existing) => {
            return Err(format!("{} already contains a different override", path.display()));
        }
        Ok(_) => (),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.to_string()),
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(&path, &pack).map_err(|error| error.to_string())?;
    log(&format!("field follower: installed KH1 motion slots in {}", path.display()));
    Ok(())
}

unsafe extern "win64" fn update(entity: usize) {
    let member = ACTORS.iter().position(|a| a.load(Ordering::Relaxed) == entity);
    if (member.is_some() || entity == rd::<usize>(va(base(), data::MAIN_PLAYER))) && !stopped(entity) {
        // `try_lock`: a creation inside the player's update must not come back here.
        if let Ok(mut party) = PARTY.try_lock() {
            if let Some(party) = party.as_mut() {
                match member {
                    Some(i) => party.drive(i),
                    None => party.update(),
                }
            }
        }
    }
    orig::<FieldFn>(&ORIG_UPDATE)(entity);
}

/// The two tests `0x1401A59A0` returns early on: the entity's group bit in the stop mask, and
/// `+0x154`'s sign.
unsafe fn stopped(entity: usize) -> bool {
    let mask = func::<StopFn>(0x0023_1E20)();
    mask >> (rd::<u32>(entity + 0x150) & 31) & 1 != 0 || rd::<i32>(entity + 0x154) < 0
}

unsafe extern "win64" fn battle_teardown(battle: usize) {
    if let Ok(mut party) = PARTY.lock() {
        if let Some(party) = party.as_mut() {
            party.enter_room(None);
        }
    }
    orig::<FieldFn>(&ORIG_BATTLE_TEARDOWN)(battle);
}

unsafe extern "win64" fn teardown(field: usize) {
    if let Ok(mut party) = PARTY.lock() {
        if let Some(party) = party.as_mut() {
            party.enter_room(None);
        }
    }
    orig::<FieldFn>(&ORIG_TEARDOWN)(field);
}

// The current room stays in save state while the destination can be zero.
const fn is_field_room(room: u16) -> bool {
    room < 1000
}

// The first reported failure was in field room 201.
const _: () = assert!(is_field_room(201) && !is_field_room(1000) && !is_field_room(2000));

impl Party {
    /// Sora's frame: the room, the members' creation and Sora's trail.
    unsafe fn update(&mut self) {
        let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
        let sora = is_main_sora(player);
        let flag = rd::<i32>(va(base(), IN_BATTLE));
        let now = (func::<RoomFn>(0x0023_39B0)(), flag, sora);
        if self.seen != now {
            self.seen = now;
            log(&format!("party: room {}, battle flag {}, Sora {}", now.0, now.1, now.2));
        }
        if !sora {
            self.enter_room(None);
            return;
        }
        self.drop_dead();
        let room = (func::<IntFn>(0x0023_39C0)(1), func::<RoomFn>(0x0023_39B0)());
        // A battle is its own room, numbered from 1000.
        let battle = flag != 0 || !is_field_room(room.1);
        self.enter_room(Some((room.0, room.1, battle)));
        let met = func::<VarFn>(0x001B_08C0)(0, 0x22);
        for i in 0..2 {
            if self.ready[i] && met & MET[i] != 0 {
                self.load(i, player);
            }
        }
        self.grow();
        self.kit = party_page();
        self.save();
        if func::<GroundFn>(GROUND_TEST)(player) == 0 {
            let mover: usize = rd(player + 0xF0);
            if mover != 0 {
                GROUND_Y.store(rd::<f32>(mover + POS + 4).to_bits(), Ordering::Relaxed);
            }
        }
        if let Some(leader) = leader() {
            self.trail.record(leader.pos);
        }
    }

    /// The members grow with Sora's level (KH1's lists).
    unsafe fn grow(&mut self) {
        let level = super::stats::sora_level().max(1) as u32;
        if level == self.level {
            return;
        }
        // A lower level: another save was loaded or a new game began.
        if level < self.level {
            self.vitals = [None, None];
            self.mp = [None, None];
        }
        self.level = level;
        for (i, friend) in friends::FRIENDS.iter().enumerate() {
            if let Some(stats) = party_growth::at_level(&self.btltbl, i, level) {
                log(&format!("party: {} level {level}: {stats:?}", friend.name));
                STRENGTH[i].store(stats.strength, Ordering::Relaxed);
                let max = stats.mp as i32;
                let mp = self.mp[i].as_ref().map_or_else(|| saved().vitals.map_or(max, |v| i32::from(v[i].1).min(max)), |m| m.view().0.min(max));
                self.mp[i] = Some(Mp::new(mp, max, 0));
                match &mut self.vitals[i] {
                    Some(vitals) => vitals.set_max(stats.hp),
                    empty => {
                        let mut vitals = Vitals::new(stats.hp);
                        if let Some(saved) = saved().vitals {
                            vitals.restore(i, saved[i].0.into());
                        }
                        *empty = Some(vitals);
                    }
                }
            }
        }
    }

    /// HP and MP go to our block when they change.
    unsafe fn save(&self) {
        let (Some(a), Some(b), Some(ma), Some(mb)) = (self.vitals[0], self.vitals[1], &self.mp[0], &self.mp[1]) else { return };
        let vitals = [(a, ma), (b, mb)].map(|(v, m)| (v.hp.min(255) as u8, m.view().0.clamp(0, 255) as u8));
        let mut now = saved();
        if now.vitals != Some(vitals) {
            now.vitals = Some(vitals);
            store(now);
        }
    }

    /// A member's frame.
    unsafe fn drive(&mut self, member: usize) {
        self.drop_dead();
        let Some(leader) = leader() else { return };
        let points = follow::formation(leader);
        let positions = [0, 1].map(|i| {
            let actor = self.slots[i].actor;
            (actor != 0).then(|| to_kh1(rd_vec(rd::<usize>(actor + 0xF0) + POS)))
        });
        let assigned = follow::assign(points, positions);
        let battle = in_battle();
        let slot = &mut self.slots[member];
        if slot.actor == 0 {
            return;
        }
        // The task delta is in 1/3000 s; the follow rules count 60 Hz frames.
        let step = units_to_frames(rd::<i32>(slot.actor + 0x14)).clamp(0.25, 4.0);
        let push = match (positions[member], positions[1 - member]) {
            (Some(a), Some(b)) => follow::separate(a, b),
            _ => Vec3::new(0.0, 0.0, 0.0),
        };
        let kit = self.kit[member];
        if let Some(vitals) = &mut self.vitals[member] {
            vitals.second_chance = kit.has(SECOND_CHANCE);
            // Leaf Bracer: nothing interrupts Donald while he casts Cure.
            let braced = slot.motion == Motion::Cure && kit.has(LEAF_BRACER);
            if battle && !braced {
                let before = vitals.hp;
                read_hit(slot, member, vitals);
                // MP Rage: the HP lost times the copies, as charge.
                let copies = kit.count(MP_RAGE);
                if let (Some(mp), lost @ 1..) = (self.mp[member].as_mut(), before.saturating_sub(vitals.hp)) {
                    mp.gain((lost * copies) as i32);
                }
            }
            if vitals.tick(member, step, battle, kit.has(SECOND_WIND)) {
                log(&format!("party: {} stands up with {} HP", friends::FRIENDS[member].name, vitals.hp));
            }
            // The body takes hits only while KH1 would (`+0x10` also drops a pending one).
            if slot.body != 0 && slot.open != vitals.hittable() {
                slot.open = vitals.hittable();
                body_call(slot.body, if slot.open { 0x10 } else { 0x08 });
            }
            if let Some(reaction) = vitals.reaction() {
                react(slot, reaction);
                return;
            }
        }
        // A body only where its hits are read, and only with HP to take them from.
        if battle && self.vitals[member].is_some() {
            // Berserk: +4 Strength while HP is low (KH1's rule, `kh1_support::berserk::low_hp`).
        slot.berserk = match &self.vitals[member] {
            Some(v) if kit.has(BERSERK) && crate::kh1_support::berserk::low_hp(v.hp as i32, v.max_hp as i32) => 4,
            _ => 0,
        };
        place_body(slot);
        }
        let enemies = if battle { enemies() } else { Vec::new() };
        let me = positions[member].unwrap_or(leader.pos);
        let mut magic = Magic::default();
        if let Some(mp) = &mut self.mp[member] {
            mp.refill_step();
            let (now, max, _) = mp.view();
            magic = Magic { mp: now.max(0) as u32, max: max.max(0) as u32, sora_low: battle && sora_low(), ..Magic::default() };
        }
        if member == 1 {
            let ally_needs_mp = self.mp[0].as_ref().is_some_and(|m| m.view().0 * 3 <= m.view().1);
            magic.kit = Kit {
                charge: kit.has(CHARGE),
                rocket: kit.has(ROCKET),
                tornado: kit.has(TORNADO),
                evolution: kit.has(EVOLUTION),
                mp_gift: kit.has(MP_GIFT),
                ally_needs_mp,
            };
        }
        let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
        magic.focus = super::kh1_hud::locked_enemy(player).map(|e| rd(e + 0x20));
        let order = slot.fighter.update(member, step, me, leader.pos, &enemies, magic);
        if let Order::Cast { spell, target, release: true, .. } = order {
            cast(slot.actor, member, spell, target);
            let points = match spell {
                Spell::Evolution => 3,
                Spell::MpGift => 2,
                _ => 1,
            };
            if let Some(mp) = self.mp[member].as_mut() {
                mp.pay(points * 100);
            }
            if spell == Spell::MpGift {
                // One point to Donald (Assumption: the amount).
                if let Some(mp) = self.mp[0].as_mut() {
                    mp.add_points(1);
                }
            }
        }
        if let (Order::Attack { spend: true, .. }, Some(mp)) = (order, self.mp[member].as_mut()) {
            mp.pay(100);
        }
        // Its blows charge its MP (KH1: Donald's swing 6, Goofy's 3).
        if std::mem::take(&mut slot.hit_charge) {
            if let Some(mp) = self.mp[member].as_mut() {
                // MP Haste: the charge of a hit x 2.5 (KH1's factor + 1.5).
                let charge = [6, 3][member];
                mp.gain(if kit.has(MP_HASTE) { charge * 5 / 2 } else { charge });
            }
        }
        drive(slot, step, leader, points[assigned[member]], push, &self.trail, order, member);
    }

    unsafe fn load(&mut self, i: usize, player: usize) {
        let friend = &friends::FRIENDS[i];
        let room = self.room.unwrap_or_default();
        let slot = &mut self.slots[i];
        if slot.actor != 0 {
            return;
        }
        // A battle is a new room: ask for its group even when a list still names it.
        if room.2 && !slot.queued {
            slot.queued = true;
            func::<QueueFn>(0x0023_CCE0)(friend.group);
            log(&format!("party: queued {} for the battle", friend.name));
            return;
        }
        if func::<LoadedFn>(0x002A_53E0)(1, friend.group as i32) & 0xFF == 0 {
            if !slot.queued {
                slot.queued = true;
                func::<QueueFn>(0x0023_CCE0)(friend.group);
                log(&format!("party: queued {} in world {} room {}", friend.name, room.0, room.1));
            }
            return;
        }
        // Each member starts on its own formation point.
        slot.actor = spawn(player, friend, i);
        if slot.actor == 0 {
            slot.failures += 1;
            if slot.failures % 120 != 1 {
                return;
            }
        }
        slot.handle = if slot.actor != 0 { rd(slot.actor + 0x20) } else { 0 };
        ACTORS[i].store(slot.actor, Ordering::Relaxed);
        HANDLES[i].store(slot.handle as usize, Ordering::Relaxed);
        if slot.actor != 0 {
            super::kh1_hud::member_gauge(i, slot.actor, true);
        }
        log(&format!(
            "party: {} {} in world {} room {} (battle: {})",
            if slot.actor != 0 { "spawned" } else { "could not spawn (will retry)" },
            friend.name,
            room.0,
            room.1,
            room.2
        ));
    }

    /// Forget actors the game deleted by itself (their parent task went).
    unsafe fn drop_dead(&mut self) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.actor != 0 && func::<ObjectFn>(0x002A_D350)(slot.handle) != slot.actor {
                ACTORS[i].store(0, Ordering::Relaxed);
                HANDLES[i].store(0, Ordering::Relaxed);
                destroy_body(slot.body);
                super::kh1_hud::member_gauge(i, slot.actor, false);
                *slot = Slot::default();
                log(&format!("party: {} was removed by the game", friends::FRIENDS[i].name));
            }
        }
    }

    unsafe fn enter_room(&mut self, room: Option<(i32, u16, bool)>) {
        if self.room == room {
            return;
        }
        self.drop_dead();
        self.room = room;
        self.trail.clear();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            ACTORS[i].store(0, Ordering::Relaxed);
            HANDLES[i].store(0, Ordering::Relaxed);
            let old = std::mem::take(slot);
            destroy_body(old.body);
            super::kh1_hud::member_gauge(i, old.actor, false);
            if old.actor != 0 {
                delete(old.actor);
            }
        }
    }
}

/// Why a creation failed, without filling the log.
fn note_failure(friend: &Friend, why: &str) {
    static LINES: AtomicUsize = AtomicUsize::new(0);
    if LINES.fetch_add(1, Ordering::Relaxed) < 40 {
        log(&format!("party: {} not created: {why}", friend.name));
    }
}

unsafe fn in_battle() -> bool {
    rd::<i32>(va(base(), IN_BATTLE)) != 0 || !is_field_room(func::<RoomFn>(0x0023_39B0)())
}

unsafe fn leader() -> Option<Leader> {
    let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
    if player == 0 {
        return None;
    }
    let mover: usize = rd(player + 0xF0);
    (mover != 0).then(|| Leader {
        pos: to_kh1(rd_vec(mover + POS)),
        yaw: yaw_to_kh1(rd(mover + ANGLES + 4)),
    })
}

/// CEntity ctor ends at +0x22C. Kind 0x11 is the friend entity kind.
/// Its base resource loader uses type 1 and the PLAYER group number.
unsafe fn spawn(player: usize, friend: &Friend, member: usize) -> usize {
    let player_mover: usize = rd(player + 0xF0);
    // In battle, the player manager, as Re:CoM's friend factory; else the field's task 1.
    let manager = if in_battle() { rd::<usize>(va(base(), PLAYER_MANAGER)) } else { 0 };
    let parent = if manager != 0 { manager } else { func::<FindTaskFn>(0x002A_D300)(1) };
    if parent == 0 || player_mover == 0 {
        note_failure(friend, "no parent task or no mover for Sora");
        return 0;
    }
    let allocation = func::<AllocateFn>(0x004A_CE54)(0x230);
    if allocation == 0 {
        note_failure(friend, "no memory");
        return 0;
    }
    let actor = func::<ConstructFn>(0x001A_22B0)(allocation, parent, 0x11, 0);
    if func::<LoadFn>(0x001A_4E70)(actor, 1, friend.group, 0) == 0 {
        note_failure(friend, "Re:CoM's resource load answered no");
        delete(actor);
        return 0;
    }
    // CEntity's animation controller and the primary pack's slot count, as read by 0x14024D320.
    let controller: usize = rd(actor + 0xD8);
    let pack = if controller != 0 { rd::<usize>(controller + 0x20) } else { 0 };
    let last = friends::FIRST_SLOT + friends::CLIPS as u32 - 1;
    if pack == 0 || rd::<u32>(pack + 0x68) <= last {
        let slots = if pack != 0 { rd::<u32>(pack + 0x68) } else { 0 };
        note_failure(friend, &format!("the pack has {slots} slots, controller {controller:#x}"));
        delete(actor);
        return 0;
    }
    let position = rd::<[f32; 4]>(player_mover + POS);
    let angles = rd::<[f32; 4]>(player_mover + ANGLES);
    let mut position = position;
    if let Some(leader) = leader() {
        let point = to_recom(follow::formation(leader)[member]);
        // On the point when there is floor under it, else on Sora.
        let mover: usize = rd(actor + 0xF0);
        if floor_under(mover, point).is_finite() {
            position = [point.x, position[1], point.z, position[3]];
        }
    }
    func::<VectorFn>(0x001A_8520)(actor, &GameVector(position));
    func::<VectorFn>(0x001A_6E00)(actor, &GameVector(angles));
    func::<CollisionFn>(0x001A_2D90)(actor, -1);
    // Suppress the original clip's effect and sound events in the field.
    wr(actor + 0x154, rd::<u32>(actor + 0x154) | 0x4400);
    play(actor, Motion::Idle);
    actor
}

/// A `CCollBody` vtable call: `+0x00` destroy (with 1), `+0x08` disable, `+0x10` enable.
unsafe fn body_call(body: usize, at: usize) {
    let call: unsafe extern "win64" fn(usize, u32) = std::mem::transmute(rd::<usize>(rd::<usize>(body) + at));
    call(body, 1);
}

unsafe fn destroy_body(body: usize) {
    if body != 0 {
        body_call(body, 0);
    }
}

/// Make the member's body once the collision list exists (as `CPlayer`'s: side 0, column 4), and
/// move it with the actor.
unsafe fn place_body(slot: &mut Slot) {
    if rd::<usize>(va(base(), PLAYER_LIST)) == 0 {
        return;
    }
    if slot.body == 0 {
        let memory = func::<AllocateFn>(0x004A_CE54)(0x120);
        if memory == 0 {
            return;
        }
        func::<BodyFn>(0x0016_F820)(memory);
        func::<BodyInitFn>(0x0016_FDD0)(memory, 0, 4, slot.handle, 0);
        slot.body = memory;
        slot.open = true;
    }
    let shape: usize = rd(slot.body + 0x18);
    let mover: usize = rd(slot.actor + 0xF0);
    if shape == 0 || mover == 0 {
        return;
    }
    let pos = rd_vec(mover + POS);
    wr(shape + 0x10, [pos.x, pos.y + 0.25, pos.z, 1.0f32]);
    wr(shape + 0x20, [pos.x, pos.y + 0.9, pos.z, 1.0f32]);
    wr(shape + 0x70, 0.25f32);
}

/// Take the pending hit off the body (`+0x90`, power `+0x92`). The power as KH1 HP, and no flinch
/// motion yet: both open.
unsafe fn read_hit(slot: &mut Slot, member: usize, vitals: &mut Vitals) {
    if slot.body == 0 || rd::<u16>(slot.body + 0x90) == 0 {
        return;
    }
    let power = u32::try_from(rd::<i16>(slot.body + 0x92)).unwrap_or(0);
    wr(slot.body + 0x90, 0u16);
    func::<BodyFn>(0x0016_FF60)(slot.body);
    let mover: usize = rd(slot.actor + 0xF0);
    let down = vitals.damage(member, power, floor_height(mover) > 15.0);
    let attacker = func::<ObjectFn>(0x002A_D350)(rd(slot.body + 0x98));
    let from: usize = if attacker != 0 { rd(attacker + 0xF0) } else { 0 };
    if from != 0 {
        let (a, b) = (rd_vec(mover + POS), rd_vec(from + POS));
        let (dx, dz) = (a.x - b.x, a.z - b.z);
        let far = dx.hypot(dz).max(0.01);
        let speed = 6.0 * METRES_PER_UNIT;
        slot.push = ([dx / far * speed, dz / far * speed], 20.0);
    }
    log(&format!(
        "party: {} hit for {power}, {}/{} HP{}",
        friends::FRIENDS[member].name,
        vitals.hp,
        vitals.max_hp,
        if down { ", down" } else { "" }
    ));
}

/// Hit, down or getting up: no orders, falling to the floor when in the air, playing KH1's clip
/// (its last frame holds).
unsafe fn react(slot: &mut Slot, reaction: Reaction) {
    let mover: usize = rd(slot.actor + 0xF0);
    // Assumption: KH1's largest fall (20 a frame); the knock-back's push is not applied yet.
    let height = floor_height(mover);
    let fall = if height.is_finite() { height.min(20.0) } else { 20.0 };
    wr(mover + VEL, [0.0f32, -fall * METRES_PER_UNIT, 0.0, 1.0]);
    // Knocked back: away from the attacker at first (Assumption: KH1's impulse is not read).
    if matches!(reaction, Reaction::Knock | Reaction::AirKnock) && slot.push.1 > 0.0 {
        let (away, left) = slot.push;
        slot.push = (away, left - 1.0);
        wr(mover + VEL, [away[0], -fall * METRES_PER_UNIT, away[1], 1.0f32]);
    }
    slot.fighter = Fighter::default();
    slot.brain = Member::default();
    let motion = match reaction {
        Reaction::Flinch => Motion::Flinch,
        Reaction::Knock => Motion::Knock,
        Reaction::AirFlinch => Motion::AirFlinch,
        Reaction::AirKnock => Motion::AirKnock,
        Reaction::Down => Motion::Down,
        Reaction::Rise => Motion::Rise,
    };
    if slot.motion != motion {
        play(slot.actor, motion);
        slot.motion = motion;
    }
}

unsafe fn play(actor: usize, motion: Motion) {
    // `friends::REQUESTS` order; outside battle the first clips' weaponless copies.
    let mut slot = friends::FIRST_SLOT + motion as u32;
    if !in_battle() && (motion as usize) < friends::FIELD_CLIPS {
        slot += friends::REQUESTS.len() as u32;
    }
    // The clip itself carries whether it loops. KH1 starts its swings with no blend.
    let blend = if matches!(motion, Motion::Swing | Motion::Swing2 | Motion::LeapSwing | Motion::LeapSwing2) { 0 } else { -1 };
    func::<MotionFn>(0x001A_3470)(actor, slot, 0, 1, blend, 0, 0);
}

unsafe fn delete(actor: usize) {
    let destructor: DeleteFn = std::mem::transmute(rd::<usize>(rd::<usize>(actor)));
    destructor(actor, 1);
}

/// Height of `mover` above the floor under it in KH1 units, by Re:CoM's own collision (as
/// `movement::RecomHost::height_above_floor`).
unsafe fn floor_height(mover: usize) -> f32 {
    floor_under(mover, rd_vec(mover + POS))
}

/// The same under `pos` (Re:CoM units). The ray is cast with Sora's collision object, which the
/// movement code already casts with (a member's own found no floor: the 0.198.50 log).
unsafe fn floor_under(mover: usize, pos: Vec3) -> f32 {
    let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
    let sora: usize = if player != 0 { rd(player + 0xF0) } else { 0 };
    let mover = if sora != 0 { sora } else { mover };
    let coll: usize = rd(mover + 0x158);
    if coll == 0 {
        return 0.0;
    }
    let segment: usize = rd(coll + 0x18);
    if segment == 0 {
        return 0.0;
    }
    for (offset, y) in [(0x10, pos.y + 0.5), (0x20, pos.y - 20.0)] {
        wr(segment + offset, pos.x);
        wr(segment + offset + 4, y);
        wr(segment + offset + 8, pos.z);
        wr(segment + offset + 12, 1.0f32);
    }
    let hit = func::<CollideFn>(COLLIDE)(coll, rd::<i32>(mover + 0x134)) != 0;
    let segment: usize = rd(coll + 0x18);
    // A floor's normal is within 50 degrees of up.
    // A floor well below (over 3 m) or none: Sora's last ground, when it is under us.
    let found = hit && segment != 0 && rd::<f32>(segment + 0x44) >= 0.642_787_64;
    let height = if found { pos.y - rd::<f32>(segment + 0x34) } else { f32::INFINITY };
    if height <= 3.0 {
        return (height / METRES_PER_UNIT).max(0.0);
    }
    let ground = f32::from_bits(GROUND_Y.load(Ordering::Relaxed));
    ((pos.y - ground) / METRES_PER_UNIT).max(0.0)
}

unsafe fn drive(
    slot: &mut Slot,
    step: f32,
    leader: Leader,
    point: Vec3,
    push: Vec3,
    trail: &Trail,
    order: Order,
    member: usize,
) {
    landed_check(slot);
    let mover: usize = rd(slot.actor + 0xF0);
    let body = Body {
        pos: to_kh1(rd_vec(mover + POS)),
        yaw: yaw_to_kh1(rd(mover + ANGLES + 4)),
        floor: floor_height(mover),
    };
    // A formation point with no floor (off a ledge) is not chased: go to Sora instead
    // (Assumption; KH1 moves it towards a trail point).
    let point = if floor_under(mover, to_recom(point)).is_finite() { point } else { leader.pos };
    // At a target, the same movement rules lead to it instead of to Sora.
    let (towards, point) = match order {
        Order::Approach(at) => (Leader { pos: at, yaw: leader.yaw }, at),
        _ => (leader, point),
    };
    let mut out = slot.brain.update(step, towards, body, point, trail);
    match order {
        Order::Attack { motion, yaw, velocity, hit, air, bonus, .. } => {
            out.motion = motion;
            out.yaw = yaw;
            out.warp = None;
            if air {
                // The leap attack's rise: off the floor, nothing snaps it back.
                slot.brain.lift();
                out.snap = false;
                out.velocity = velocity;
            } else {
                out.velocity = Vec3::new(velocity.x, out.velocity.y, velocity.z);
            }
            // A new swing: a new hit serial and no last frame.
            if slot.motion != motion && !matches!(motion, Motion::Land | Motion::Fall) {
                slot.serial = 0;
                slot.prev_far = None;
                slot.blow = None;
            }
            if let Some(enemy) = hit {
                // KH1's Strength with the weapon's, plus the attack row's power.
                let power = (STRENGTH[member].load(Ordering::Relaxed) as i32 + LINE[member].4 as i32 + bonus + slot.berserk).max(1);
                if slot.blow.is_none() {
                    let object = func::<ObjectFn>(0x002A_D350)(enemy.id);
                    if object != 0 {
                        slot.blow = Some((enemy.id, rd::<i32>(object + 0x274), false));
                    }
                }
                sweep(slot, member, motion, power);
            }
        }
        Order::Cast { motion, yaw, .. } => {
            out.motion = motion;
            out.yaw = yaw;
            out.velocity = Vec3::new(0.0, out.velocity.y, 0.0);
            out.warp = None;
        }
        Order::Wait { yaw, velocity } => {
            out.motion = Motion::Idle;
            out.yaw = yaw;
            out.velocity = Vec3::new(velocity.x, out.velocity.y, velocity.z);
        }
        Order::Follow | Order::Approach(_) => (),
    }
    if let Some(to) = out.warp {
        let to = to_recom(to);
        func::<VectorFn>(0x001A_8520)(slot.actor, &GameVector([to.x, to.y, to.z, 1.0]));
    } else if out.snap && body.floor.is_finite() {
        let pos = rd_vec(mover + POS);
        wr(mover + POS + 4, pos.y - body.floor * METRES_PER_UNIT);
    }
    let velocity = to_recom(out.velocity + push);
    wr(mover + VEL, [velocity.x, velocity.y, velocity.z, 1.0f32]);
    let mut angles = rd::<[f32; 4]>(mover + ANGLES);
    angles[1] = yaw_to_recom(out.yaw);
    func::<VectorFn>(0x001A_6E00)(slot.actor, &GameVector(angles));
    if out.motion != slot.motion {
        if matches!(out.motion, Motion::Jump | Motion::Fall) {
            log(&format!(
                "party: {:?}, floor {:.0}, to Sora {:.0}",
                out.motion,
                body.floor,
                (leader.pos - body.pos).length()
            ));
        }
        play(slot.actor, out.motion);
        slot.motion = out.motion;
    }
}

/// Battle enemies that live and can be targeted (`CBattleEnemyManager`, task `0x19`: list `+0x40`,
/// node `+8` object, `+0x10` next).
unsafe fn enemies() -> Vec<Enemy> {
    let mut out = Vec::new();
    let manager = func::<FindTaskFn>(0x002A_D300)(0x19);
    if manager == 0 {
        return out;
    }
    let mut node: usize = rd(manager + 0x40);
    for _ in 0..64 {
        if node == 0 {
            break;
        }
        let object: usize = rd(node + 8);
        node = rd(node + 0x10);
        if object == 0 {
            continue;
        }
        let kind: unsafe extern "win64" fn(usize) -> u32 =
            std::mem::transmute(rd::<usize>(rd::<usize>(object) + 0x28));
        if kind(object) != 0x1004 || rd::<i32>(object + 0x274) <= 0 || rd::<u32>(object + 0x154) & 0x10000 == 0 {
            continue;
        }
        // The enemy's target point (vtable `+0x50`): a flier's body, where its feet's place is not.
        let point: unsafe extern "win64" fn(usize, *mut GameVector) =
            std::mem::transmute(rd::<usize>(rd::<usize>(object) + 0x50));
        let mover: usize = rd(object + 0xF0);
        if mover != 0 {
            let mut target = GameVector([0.0; 4]);
            point(object, &mut target);
            let mut pos = to_kh1(Vec3::new(target.0[0], target.0[1], target.0[2]));
            // A ground enemy's point is mid-body: up to 100 units above its feet counts as level.
            let feet = to_kh1(rd_vec(mover + POS));
            if feet.y - pos.y < 100.0 {
                pos.y = feet.y;
            }
            out.push(Enemy { id: rd(object + 0x20), pos });
        }
    }
    out
}

/// KH1's hit line of the members' weapons (workspace `knowledge/KH1/kh1-party-battle.md` § 5.2):
/// Re:CoM bones `wep0` and `weapon` / `shield` (KH1 186 → 187 Donald, 188 → 189 Goofy, same lengths),
/// the far end at `t` on the lerp, the weapon row's radius (metres) and Strength (`xw_ex_5210`,
/// `xw_ex_5410`). Donald first.
const LINE: [(i32, i32, f32, f32, u32); 2] = [(88, 89, 2.99, 0.30, 1), (90, 91, 3.0, 0.35, 1)];

/// The radius (metres) of Goofy's specials: a sphere on the line's parent bone (record fractions
/// 0 / 0).
fn special_radius(motion: Motion) -> Option<f32> {
    match motion {
        Motion::Charge | Motion::Tornado => Some(0.65),
        Motion::Rocket => Some(0.75),
        _ => None,
    }
}

/// One live frame of a blow: KH1's sphere chain along the weapon (and from last frame's far end,
/// or the member's centre on the first), each a short, still, unseen Re:CoM bullet on the player's
/// side. They share the swing's hit serial, so Re:CoM's own collision hurts each enemy once.
unsafe fn sweep(slot: &mut Slot, member: usize, motion: Motion, power: i32) {
    let actor = slot.actor;
    let (parent, bone, far, mut radius, _) = LINE[member];
    let bones = (func::<BoneFn>(0x002A_BB20)(actor, parent), func::<BoneFn>(0x002A_BB20)(actor, bone));
    if bones.0 == 0 || bones.1 == 0 {
        return;
    }
    let (p, b) = (rd_vec(bones.0 + 0xD0), rd_vec(bones.1 + 0xD0));
    let lerp = |t: f32| Vec3::new(p.x + (b.x - p.x) * t, p.y + (b.y - p.y) * t, p.z + (b.z - p.z) * t);
    let mut far_end = lerp(far);
    if let Some(r) = special_radius(motion) {
        (far_end, radius) = (p, r);
    }
    let mover: usize = rd(actor + 0xF0);
    let at = rd_vec(mover + POS);
    let centre = Vec3::new(at.x, at.y + 0.6, at.z);
    let spheres = crate::attack::blade_shapes(far_end, p, radius, true, slot.prev_far, centre);
    slot.prev_far = Some(far_end);
    for (c, r) in spheres {
        let mut d = Desc([0; 0x100]);
        let dp = d.0.as_mut_ptr();
        func::<DescInitFn>(DESC_INIT)(dp, 1, 3);
        let life = frames_to_units(2.0);
        wr(dp as usize + 0x0C, 0x8000_0000u32);
        wr(dp as usize + 0x10, [c.x, c.y, c.z, 1.0f32]);
        wr(dp as usize + 0x34, 255.0f32);
        wr(dp as usize + 0x38, life);
        wr(dp as usize + 0x3C, life);
        wr(dp as usize + 0x60, BULLET_FLAGS);
        wr(dp as usize + 0x70, power);
        wr(dp as usize + 0x74, slot.serial);
        wr(dp as usize + 0x78, r);
        let factory = func::<FactoryFn>(FACTORY)();
        if factory == 0 {
            return;
        }
        let bullet = func::<ManagerFn>(SHOT_MANAGER)(factory, dp, actor);
        if bullet == 0 {
            continue;
        }
        func::<MoverFn>(SHOT_MOVER)(bullet, 0.1, 0.0, 0, -1);
        if slot.serial == 0 {
            slot.serial = func::<SerialFn>(SHOT_SERIAL)(bullet);
        }
    }
}

/// Whether any member is out.
pub(super) fn has_members() -> bool {
    HANDLES.iter().any(|h| h.load(Ordering::Relaxed) != 0)
}

/// Our block in the loaded save.
unsafe fn party_block() -> Option<usize> {
    let save = rd::<usize>(va(base(), crate::keyblades::SAVE_PTR));
    (save != 0).then(|| save + party_abilities::BLOCK_FIRST)
}

/// Our block's contents (nothing without a save).
unsafe fn saved() -> party_abilities::Saved {
    party_block().map_or_else(Default::default, |at| party_abilities::read(&rd(at)))
}

unsafe fn store(saved: party_abilities::Saved) {
    if let Some(at) = party_block() {
        wr(at, party_abilities::write(saved));
    }
}

/// What the camp's Abilities page lists for Donald and Goofy.
pub(super) fn party_page() -> [party_abilities::Member; 2] {
    let Some(btltbl) = BTLTBL.get() else { return Default::default() };
    // SAFETY: reads of the save and Re:CoM's story flag, on the game's thread.
    unsafe {
        let met = func::<VarFn>(0x001B_08C0)(0, 0x22);
        let equipped = saved().equipped;
        let level = super::stats::sora_level().max(1);
        [0, 1].map(|i| {
            party_growth::at_level(btltbl, i, level).map_or_else(Default::default, |s| {
                party_abilities::Member::new(met & MET[i] != 0, &s.abilities, |id| party_abilities::cost(btltbl, id), equipped[i], s.ap)
            })
        })
    }
}

pub(super) fn save_party(equipped: [u32; 2]) {
    // SAFETY: our block inside the save's spare tail (`party_abilities`), on the game's thread.
    unsafe {
        let mut now = saved();
        now.equipped = equipped;
        store(now);
        log(&format!("party: abilities equipped {equipped:?}"));
    }
}

/// Sora at a third of his HP or less.
unsafe fn sora_low() -> bool {
    let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
    if player == 0 {
        return false;
    }
    let (hp, max) = (rd::<i32>(player + 0x42C), rd::<i32>(player + 0x430));
    hp > 0 && max > 0 && hp * 3 <= max
}

/// The release of Donald's cast. His spells' power is his Strength (Assumption: KH1's magic power
/// is not read), and Cure gives a third of Sora's max HP (Assumption).
unsafe fn cast(actor: usize, member: usize, spell: Spell, target: Option<Enemy>) {
    let power = STRENGTH[member].load(Ordering::Relaxed).max(1) as i32 * 2;
    let mover: usize = rd(actor + 0xF0);
    let pos = rd_vec(mover + POS);
    let from = [pos.x, pos.y + 0.6, pos.z];
    let yaw = rd::<f32>(mover + ANGLES + 4);
    let done = match spell {
        Spell::Evolution => {
            let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
            let amount = (rd::<i32>(player + 0x430) / 3).max(1);
            let hp = super::magic::member_cure(player, amount);
            log(&format!("party: Goofy's Evolution, Sora's HP {hp}"));
            return;
        }
        Spell::MpGift => {
            log("party: Goofy gives Donald MP");
            return;
        }
        Spell::Cure => {
            let player = rd::<usize>(va(base(), data::MAIN_PLAYER));
            let amount = (rd::<i32>(player + 0x430) / 3).max(1);
            let hp = super::magic::member_cure(player, amount);
            log(&format!("party: Donald cures Sora, HP {hp}"));
            return;
        }
        Spell::Fire | Spell::Blizzard | Spell::Thunder => target.is_some_and(|enemy| {
            let at = to_recom(enemy.pos);
            let id = match spell {
                Spell::Fire => crate::magic::spell::FIRE,
                Spell::Blizzard => crate::magic::spell::BLIZZARD,
                _ => crate::magic::spell::THUNDER,
            };
            super::magic::member_spell(actor, id, from, [at.x, at.y, at.z], yaw, enemy.id, power)
        }),
    };
    log(&format!("party: Donald casts {spell:?}, power {power}, shot {done}"));
}

/// The enemy the swing is at lost HP: the blow landed (MP charge, the log).
unsafe fn landed_check(slot: &mut Slot) {
    let Some((enemy, before, false)) = slot.blow else { return };
    let object = func::<ObjectFn>(0x002A_D350)(enemy);
    let after = if object != 0 { rd::<i32>(object + 0x274) } else { 0 };
    if after < before {
        slot.blow = Some((enemy, before, true));
        slot.hit_charge = true;
        log(&format!("party: enemy {enemy} HP {before} -> {after}"));
    }
}
