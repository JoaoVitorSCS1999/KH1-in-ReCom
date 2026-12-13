//! Donald's and Goofy's abilities as the camp's Abilities page shows them (KH1's screen: the
//! owner, then what he has learned; learned ones arrive unequipped, equipping uses AP), and our
//! save block for what is equipped. Ids, names, costs: workspace `knowledge/KH1/kh1-party-growth.md`
//! § Abilities.

/// Ability rows per member (KH1's lists give at most 17).
pub const MAX: usize = 24;
/// Our block in Re:CoM's save, after Riku's (`crate::riku::dark_block`): version, then each
/// member's equipped bits (by position in the learned list), then each member's HP and MP.
pub const BLOCK_FIRST: usize = crate::riku::dark_block::LAST + 1;
pub const BLOCK_LEN: usize = 14;
pub const BLOCK_LAST: usize = BLOCK_FIRST + BLOCK_LEN - 1;
const _: () = assert!(BLOCK_LAST <= crate::keyblades::SPARE_LAST);
const VERSION: u8 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Member {
    /// The member has joined (the story's flag): the page lists him.
    pub met: bool,
    pub ids: [u8; MAX],
    pub costs: [u8; MAX],
    pub len: u8,
    pub equipped: u32,
    pub max_ap: u32,
}

impl Member {
    pub fn new(met: bool, abilities: &[u8], cost: impl Fn(u8) -> u8, equipped: u32, max_ap: u32) -> Member {
        let mut m = Member { met, max_ap, ..Member::default() };
        for &id in abilities.iter().take(MAX) {
            let at = m.len as usize;
            (m.ids[at], m.costs[at]) = (id, cost(id));
            m.len += 1;
        }
        m.equipped = equipped & ((1 << m.len) - 1);
        m
    }

    pub fn used_ap(&self) -> u32 {
        (0..self.len as usize).filter(|&i| self.is_equipped(i)).map(|i| u32::from(self.costs[i])).sum()
    }

    pub fn is_equipped(&self, at: usize) -> bool {
        self.equipped & (1 << at) != 0
    }

    pub fn can_equip(&self, at: usize) -> bool {
        at < self.len as usize && self.used_ap() + u32::from(self.costs[at]) <= self.max_ap
    }

    /// Equipped copies of this KH1 id.
    pub fn count(&self, id: u8) -> u32 {
        (0..self.len as usize).filter(|&i| self.ids[i] == id && self.is_equipped(i)).count() as u32
    }

    /// Whether an equipped ability has this KH1 id.
    pub fn has(&self, id: u8) -> bool {
        (0..self.len as usize).any(|i| self.ids[i] == id && self.is_equipped(i))
    }
}

/// What the block keeps of both members.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub equipped: [u32; 2],
    /// (HP, MP) of each, once written.
    pub vitals: Option<[(u8, u8); 2]>,
}

/// A block never written reads as nothing.
pub fn read(block: &[u8; BLOCK_LEN]) -> Saved {
    if block[0] != VERSION {
        return Saved::default();
    }
    let word = |at: usize| u32::from_le_bytes([block[at], block[at + 1], block[at + 2], block[at + 3]]);
    Saved {
        equipped: [word(1), word(5)],
        vitals: (block[9] != 0).then(|| [(block[10], block[11]), (block[12], block[13])]),
    }
}

pub fn write(saved: Saved) -> [u8; BLOCK_LEN] {
    let mut block = [0; BLOCK_LEN];
    block[0] = VERSION;
    block[1..5].copy_from_slice(&saved.equipped[0].to_le_bytes());
    block[5..9].copy_from_slice(&saved.equipped[1].to_le_bytes());
    if let Some([a, b]) = saved.vitals {
        block[9..14].copy_from_slice(&[1, a.0, a.1, b.0, b.1]);
    }
    block
}

/// KH1 ability ids.
pub mod id {
    pub const SECOND_WIND: u8 = 9;
    pub const MP_HASTE: u8 = 23;
    pub const MP_RAGE: u8 = 24;
    pub const SECOND_CHANCE: u8 = 25;
    pub const BERSERK: u8 = 26;
    pub const CHARGE: u8 = 29;
    pub const ROCKET: u8 = 30;
    pub const TORNADO: u8 = 31;
    pub const MP_GIFT: u8 = 32;
    pub const LEAF_BRACER: u8 = 62;
    pub const EVOLUTION: u8 = 63;
}

/// AP cost from `btltbl.bin` (`0x33D8 + 12 × (id − 1)`).
pub fn cost(btltbl: &[u8], id: u8) -> u8 {
    btltbl.get(0x33D8 + 12 * usize::from(id.saturating_sub(1))).copied().unwrap_or(0)
}

pub fn name(id: u8) -> &'static str {
    match id {
        5 => "Treasure Magnet",
        9 => "Second Wind",
        23 => "MP Haste",
        24 => "MP Rage",
        25 => "Second Chance",
        26 => "Berserk",
        27 => "Jackpot",
        28 => "Lucky Strike",
        29 => "Charge",
        30 => "Rocket",
        31 => "Tornado",
        32 => "MP Gift",
        62 => "Leaf Bracer",
        63 => "Evolution",
        _ => "?",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equipping_is_limited_by_ap_and_the_block_round_trips() {
        let mut m = Member::new(true, &[30, 27], |id| if id == 30 { 1 } else { 2 }, 0, 2);
        assert!(m.can_equip(0));
        m.equipped |= 1;
        assert!(!m.can_equip(1) && m.has(30) && !m.has(27));
        let saved = Saved { equipped: [5, 9], vitals: Some([(12, 3), (0, 1)]) };
        assert_eq!(read(&write(saved)), saved);
        assert_eq!(read(&[0; BLOCK_LEN]), Saved::default());
    }
}
