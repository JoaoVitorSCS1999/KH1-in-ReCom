//! Donald's and Goofy's KH1 growth, read from the player's `btltbl.bin` (workspace
//! `knowledge/KH1/kh1-party-growth.md`). Their level is Sora's Re:CoM level, the level the mod's
//! Sora grows by (Assumption: KH1 gives all three the same EXP on close curves).

/// Start values (10 records of `0x17` bytes), by character (1 Donald, 2 Goofy).
const START: usize = 0x39D8;
/// Per-level bonus list, then the ability list: byte `[L - 2]` applies on reaching level L.
const LISTS: [[usize; 2]; 2] = [[0x3EB8, 0x3F20], [0x4050, 0x40B8]];
const MAX_LEVEL: u32 = 100;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub hp: u32,
    pub mp: u32,
    pub ap: u32,
    pub strength: u32,
    pub defense: u32,
    pub item_slots: u32,
    pub accessory_slots: u32,
    /// Abilities learned, in order (KH1 ids; they arrive unequipped).
    pub abilities: Vec<u8>,
}

/// Member `who` (0 Donald, 1 Goofy) at `level`, without equipment. `None` if the file is short.
pub fn at_level(btltbl: &[u8], who: usize, level: u32) -> Option<Stats> {
    let start = START + (who + 1) * 0x17;
    let row = btltbl.get(start..start + 0x17)?;
    let mut s = Stats {
        hp: row[0].into(),
        mp: row[1].into(),
        ap: row[2].into(),
        strength: row[3].into(),
        defense: row[4].into(),
        accessory_slots: row[0x15].into(),
        item_slots: row[0x16].into(),
        abilities: Vec::new(),
    };
    for reached in 2..=level.min(MAX_LEVEL) {
        for list in LISTS[who.min(1)] {
            match *btltbl.get(list + reached as usize - 2)? {
                0 => (),
                1 => s.hp += 3,
                2 => s.mp += 1,
                3 => s.ap += 2,
                4 => s.strength += 2,
                5 => s.defense += 2,
                6 => s.item_slots += 1,
                7 => s.accessory_slots += 1,
                // Bit 7 marks it unequipped, as learned abilities arrive.
                ability => s.abilities.push(ability & 0x7F),
            }
        }
    }
    s.ap = s.ap.min(100);
    s.strength = s.strength.min(100);
    s.defense = s.defense.min(100);
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bonuses_apply_from_level_two() {
        let mut t = vec![0u8; 0x4200];
        t[0x39D8 + 0x17..0x39D8 + 0x17 + 5].copy_from_slice(&[12, 3, 1, 1, 1]);
        t[0x3EB8] = 1; // level 2
        t[0x3EB8 + 1] = 2; // level 3
        t[0x3F20 + 1] = 0x9E; // level 3 ability (Rocket, unequipped)
        let one = at_level(&t, 0, 1).unwrap();
        assert_eq!((one.hp, one.mp), (12, 3));
        let three = at_level(&t, 0, 3).unwrap();
        assert_eq!((three.hp, three.mp, three.abilities), (15, 4, vec![0x1E]));
        assert!(at_level(&t[..0x100], 0, 3).is_none());
    }
}
