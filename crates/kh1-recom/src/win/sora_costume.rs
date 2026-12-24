//! Sora's Halloween Town costume in every world (fork, 0.170.0; fork owner, 2026-11-23: "para o Sora
//! quero que ele também tenha trajes desbloqueáveis de acordo como a história, então se o sora for
//! para a halloween town por exemplo, o jogador pode livremente alterar para este traje a qualquer
//! momento"; of KH1's world costumes, "Só Halloween").
//!
//! - Re:CoM (Checked (exe)): Sora is char 1 (group 1, pack `PL0001`) and, in Halloween Town, char 2
//!   (group 11, pack `PL0011`): the char → group table `0x1405A6910` (0, 1, 11, …) and the char →
//!   pack name table `0x1407C6338`. Both chars share one action table (`0x1407C5E80`), and the two
//!   packs hold the same 69 clip names (Checked (files)): char 1 on group 11 / `PL0011` plays every
//!   row as in Halloween Town. The camp's menu model takes its group from the byte `0x1400E4705`
//!   (1; Halloween Town's 11 is `0x1400E4706`).
//! - The change is made when Re:CoM queues the player's group (each room / battle build) and from
//!   the camp; it shows from the next room or battle.
//! - Unlock: the save block's spare bit [`HALLOWEEN_SEEN`], set at any frame of Sora as char 2. Riku's outfits: `crate::sora_unlocks`.

use super::movement::{rd, wr};
use super::{log, va};
use crate::keyblade_models::{kind, resource_path, PlannedRow, RowName, END};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

/// The spare byte's bit for "Sora reached Halloween Town" (bits 1 / 2 / 4 are taken).
pub const HALLOWEEN_SEEN: u8 = 0x10;
const GROUP_TABLE: u64 = 0x1_405A_6910;
const PACK_NAMES: u64 = 0x1_407C_6338;
const MENU_BYTE: u64 = 0x1_400E_4705;
const CHAR: usize = 0x398;
const SORA: u32 = 1;
const HALLOWEEN: u32 = 11;

/// The look the tables point at now (0 his own, 1 Halloween Town, 2 and up [`OUTFITS`]).
static ON: AtomicU8 = AtomicU8::new(0);
/// An outfit with a player group of its own, built by the asset step.
struct Outfit {
    label: &'static str,
    group: u16,
    /// Its files are there; its rows are in the PLAYER table.
    files: AtomicBool,
    rows: AtomicBool,
}
const fn outfit(label: &'static str, group: u16) -> Outfit {
    Outfit { label, group, files: AtomicBool::new(false), rows: AtomicBool::new(false) }
}
/// Looks 2 and up, in the menu's order.
static OUTFITS: [Outfit; 2] = [outfit("Dark Mode", kh1_recom_assets::sora_dark::GROUP), outfit("Riku's Outfit", kh1_recom_assets::sora_riku::GROUP)];

/// The outfit of a look.
fn outfit_of(look: u8) -> Option<&'static Outfit> {
    OUTFITS.get((look as usize).checked_sub(2)?)
}

/// The player group of a look.
fn group_of(look: u8) -> u32 {
    match look {
        0 => SORA,
        1 => HALLOWEEN,
        _ => outfit_of(look).map_or(SORA, |o| o.group as u32),
    }
}
/// A chosen costume waits to be put on the live Sora.
static PENDING: AtomicBool = AtomicBool::new(false);
const GROUP: usize = 0x39C;
/// Sora's bones by name, as his state init looks them up (`0x1401FA6E0`, chars 1 / 2; Checked (decomp)).
const BONES: [(usize, &[u8]); 6] = [(0x3A0, b"WeaponR\0"), (0x3A4, b"ex_0010_sk\0"), (0x3A8, b"chest1\0"), (0x3AC, b"head\0"), (0x3B0, b"l_toes\0"), (0x3B4, b"r_toes\0")];

/// The weapon group Re:CoM asks for, with an outfit's (its group + 1, no such group) turned into Sora's own.
pub fn weapon_group(g: u16) -> u16 {
    if OUTFITS.iter().any(|o| g == o.group + 1) {
        crate::keyblade_models::RECOM_KEYBLADE
    } else {
        g
    }
}

/// The costume chosen in the camp, put on Sora without a door: Re:CoM's model released and built again as for Riku
/// (`riku_skin`), then his weapon. Only in the field, standing, walking or running. True when nothing is left to do.
unsafe fn try_swap(b: usize) -> bool {
    let e: usize = rd(va(b, crate::sites::data::MAIN_PLAYER));
    if e == 0 || rd::<usize>(e) != va(b, crate::sites::data::SORA_VTABLE) || rd::<u32>(e + CHAR) != SORA {
        return true;
    }
    let g = group_of(ON.load(Ordering::Relaxed)) as u16;
    let now: u32 = rd(e + GROUP);
    if now == g as u32 {
        return true;
    }
    let body = super::models::group_ready(g);
    if !body {
        super::models::queue_group(g);
    }
    let weapon = super::models::weapon_ready(SORA as i32);
    if !body || !weapon {
        return false;
    }
    if !super::riku_skin::callees_ok(b) {
        return true;
    }
    if rd::<u32>(e + super::movement::p::BATTLE) != 0 || !(1..=4).contains(&rd::<u32>(e + super::movement::p::ACTION)) {
        return false;
    }
    let playing = super::riku_skin::Playing::of(e);
    super::riku_skin::release(e);
    super::riku_skin::clear_node(rd(e + 8));
    let ok = super::riku_skin::rebuild_model(e, g, &BONES);
    if ok {
        super::models::rebuild_weapon(e, SORA as i32);
        playing.go_on(e);
    }
    log(&format!("sora costume: changed in place: group {now} -> {g} ({})", if ok { "model rebuilt" } else { "Re:CoM's model load refused: from the next room" }));
    true
}

/// The camp closed (main thread).
pub unsafe fn camp_closed(b: usize) {
    if PENDING.load(Ordering::Relaxed) && try_swap(b) {
        PENDING.store(false, Ordering::Relaxed);
    }
}
/// Re:CoM's own pack name pointer for char 1 ("PL0001"), read before our first write.
static OWN_NAME: AtomicU64 = AtomicU64::new(0);

/// Sora has reached Halloween Town in this save, or the debug key.
pub unsafe fn unlocked() -> bool {
    if super::settings().all_unlock {
        return true;
    }
    let save: usize = rd(va(super::base(), crate::keyblades::SAVE_PTR));
    save != 0 && !super::stats::riku_story() && rd::<u8>(save + crate::mp::BLOCK_FIRST + crate::mp::off::SPARE) & HALLOWEEN_SEEN != 0
}

/// One frame of Sora (his request bits): Halloween Town reached (char 2) kept in the save.
pub unsafe fn frame(pl: usize) {
    if PENDING.load(Ordering::Relaxed) && try_swap(super::base()) {
        PENDING.store(false, Ordering::Relaxed);
    }
    if rd::<u32>(pl + CHAR) != 2 {
        return;
    }
    let save: usize = rd(va(super::base(), crate::keyblades::SAVE_PTR));
    if save == 0 || super::stats::riku_story() {
        return;
    }
    let at = save + crate::mp::BLOCK_FIRST + crate::mp::off::SPARE;
    let b: u8 = rd(at);
    if b & HALLOWEEN_SEEN == 0 {
        wr(at, b | HALLOWEEN_SEEN);
        log("sora costume: Halloween Town reached: kept in Sora's save (the Halloween Town costume unlocks)");
    }
}

/// The outfits whose group files are next to the other mod files.
pub fn preload(bases: &[std::path::PathBuf]) {
    for o in &OUTFITS {
        let g = o.group;
        let files = [resource_path(g, "MDL"), resource_path(g, "ANN"), format!("raw/{}", resource_path(g, "RTM")), format!("raw/{}", resource_path(g, "TXA"))];
        let found = bases.iter().any(|b| files.iter().all(|f| b.join(f).is_file()));
        o.files.store(found, Ordering::Relaxed);
        if !found {
            log(&format!("sora costume: {} is not built (asset step not run): not offered", o.label));
        }
    }
}

/// The PLAYER table with the outfits' groups: Sora's own rows, model, textures and motion pack renamed; events, sounds and face
/// animation stay Sora's.
pub fn add_rows(mut planned: Vec<PlannedRow>) -> Vec<PlannedRow> {
    for o in OUTFITS.iter().filter(|o| o.files.load(Ordering::Relaxed)) {
        let g = o.group;
        if planned.iter().any(|r| r.group == g) {
            continue;
        }
        let add: Vec<PlannedRow> = planned
            .iter()
            .filter(|r| r.group == SORA as u16)
            .map(|r| {
                let name = match r.kind {
                    k if k == kind::MDL => RowName::Own(resource_path(g, "MDL")),
                    k if k == kind::RTM => RowName::Own(resource_path(g, "RTM")),
                    k if k == kind::ANN => RowName::Own(resource_path(g, "ANN")),
                    0x13 => RowName::Own(resource_path(g, "TXA")),
                    _ => r.name.clone(),
                };
                PlannedRow { group: g, kind: r.kind, name }
            })
            .collect();
        if let Some(end) = planned.iter().position(|r| r.group == END) {
            planned.splice(end..end, add);
        }
    }
    planned
}

/// Which outfits' rows the table holds now.
pub fn rows_in(table: &[PlannedRow]) {
    for o in &OUTFITS {
        o.rows.store(table.iter().any(|r| r.group == o.group), Ordering::Relaxed);
    }
}

/// An outfit (look 2 and up) can be chosen now.
pub unsafe fn outfit_open(look: u8) -> bool {
    let Some(o) = outfit_of(look) else { return false };
    if !o.rows.load(Ordering::Relaxed) {
        return false;
    }
    super::settings().all_unlock || won(look)
}

/// The outfit is earned in this save (`crate::sora_unlocks`); the first yes of each is logged with what was read.
unsafe fn won(look: u8) -> bool {
    static LOGGED: AtomicU8 = AtomicU8::new(0);
    let Some((step, bits)) = super::unlocks::sora_story() else { return false };
    let yes = crate::sora_unlocks::outfit_won(look, step, bits);
    if yes && LOGGED.fetch_or(1 << (look & 7), Ordering::Relaxed) & 1 << (look & 7) == 0 {
        log(&format!("sora costume: look {look} is earned (story step {step}, bits {bits:#x})"));
    }
    yes
}

/// An outfit's motion pack name, kept for the process (Re:CoM reads the pointer).
fn pack_name(o: &Outfit) -> u64 {
    static NAMES: std::sync::OnceLock<Vec<(u16, usize)>> = std::sync::OnceLock::new();
    let all = NAMES.get_or_init(|| OUTFITS.iter().map(|o| (o.group, Box::leak(std::ffi::CString::new(format!("PL{:04}", o.group)).unwrap_or_default().into_boxed_c_str()).as_ptr() as usize)).collect());
    all.iter().find(|x| x.0 == o.group).map_or(0, |x| x.1 as u64)
}

/// Points Sora (char 1) at a look (0 his own, 1 Halloween Town, 2 and up [`OUTFITS`]): the group, the motion pack name and the menu
/// model's byte, each written only from the value it should have.
pub unsafe fn apply(b: usize, look: u8) {
    let old = ON.load(Ordering::Relaxed);
    if old == look {
        return;
    }
    let g_at = va(b, GROUP_TABLE) + 4;
    let n_at = va(b, PACK_NAMES) + 8;
    let sora_name: u64 = rd(va(b, PACK_NAMES) + 8);
    let hw_name: u64 = rd(va(b, PACK_NAMES) + 16);
    if OWN_NAME.load(Ordering::Relaxed) == 0 {
        if sora_name == hw_name {
            log("sora costume: char 1's pack name is already Halloween's before ours: Sora keeps his model");
            return;
        }
        OWN_NAME.store(sora_name, Ordering::Relaxed);
    }
    let own_name = OWN_NAME.load(Ordering::Relaxed);
    let name = |l: u8| match l {
        1 => hw_name,
        _ => outfit_of(l).map_or(own_name, pack_name),
    };
    let (from_g, to_g) = (group_of(old), group_of(look));
    let (from_n, to_n) = (name(old), name(look));
    if sora_name != from_n {
        log(&format!("sora costume: Sora's motion pack name pointer is {sora_name:#x}, not {from_n:#x}: Sora keeps his model"));
        return;
    }
    if from_n != to_n && !super::hook::patch(n_at, &from_n.to_le_bytes(), &to_n.to_le_bytes(), "char -> motion pack name (Sora)") {
        return;
    }
    if !super::hook::patch(g_at, &from_g.to_le_bytes(), &to_g.to_le_bytes(), "char -> group table (Sora)") {
        if from_n != to_n {
            super::hook::patch(n_at, &to_n.to_le_bytes(), &from_n.to_le_bytes(), "char -> motion pack name (Sora, back)");
        }
        return;
    }
    if !super::hook::patch(va(b, MENU_BYTE), &[from_g as u8], &[to_g as u8], "menu model group (Sora)") {
        log("sora costume: the menu model's byte is not the expected group there: the menu keeps its model");
    }
    ON.store(look, Ordering::Relaxed);
    PENDING.store(true, Ordering::Relaxed);
    let label = match look {
        0 => "Default Attire",
        1 => "Halloween Town",
        _ => outfit_of(look).map_or("?", |o| o.label),
    };
    log(&format!("sora costume: {label} (char 1 -> group {to_g}); shown from the next room or battle"));
}

/// The costume as it should be now (when Re:CoM queues the player's group, before its queue reads
/// the table): the setting, if unlocked (else Default Attire, the ini rewritten).
pub unsafe fn refresh(b: usize) {
    if super::stats::riku_story() {
        apply(b, 0);
        return;
    }
    let look = super::settings().sora_costume.min(1 + OUTFITS.len() as u8);
    // an outfit's rows go in with the model table: before that, leave the setting alone.
    if outfit_of(look).is_some_and(|o| !o.rows.load(Ordering::Relaxed)) {
        apply(b, 0);
        return;
    }
    let open = match look {
        1 => unlocked(),
        0 => true,
        _ => outfit_open(look),
    };
    if !open {
        log("sora costume: the chosen attire isn't unlocked in this save yet: Default Attire");
        let _ = super::store_item(crate::menu::Item::SoraCostume, 0);
        apply(b, 0);
        return;
    }
    apply(b, look);
}
