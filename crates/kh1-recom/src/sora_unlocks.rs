//! Sora's outfits earned in his story (workspace rule: cosmetics are earned). Fork owner, 2026-12-23: Riku's Dark Mode outfit for
//! beating the Riku Replica at the end of his story ("concordo"), Riku's normal outfit for beating him the first time ("yeah").
//!
//! Both are read from Re:CoM's own story variables, so a save where the fight was won before the mod counts. Checked (files: the
//! exit halls' scripts `WORLD00/2014` and `2024`; workspace note `ReCoM/recom-sora-story-progress.md`).

/// Re:CoM's variables of Sora's story: his step (0, 0x25) and his story bits (0, 0x27).
pub const STEP: u32 = 0x25;
pub const BITS: u32 = 0x27;
/// The bit the 7th floor's exit hall sets once the first Replica fight is won.
pub const FIRST_REPLICA: u32 = 0x40_0000;
/// The step the 12th floor's exit hall sets once the last one is won. (The bit (0, 0x28) 0x2000 is set before that fight.)
pub const LAST_REPLICA: i32 = 1260;

/// Whether an outfit (`sora_costume` 2 Dark Mode, 3 Riku's Outfit) is earned.
pub fn outfit_won(look: u8, step: i32, bits: u32) -> bool {
    match look {
        2 => step >= LAST_REPLICA,
        3 => bits & FIRST_REPLICA != 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfits_are_earned_at_the_replica() {
        assert!(!outfit_won(3, 760, 0) && !outfit_won(2, 760, 0), "a new story opens neither");
        assert!(outfit_won(3, 770, FIRST_REPLICA) && !outfit_won(2, 770, FIRST_REPLICA), "the first win opens Riku's outfit only");
        assert!(!outfit_won(2, 1255, FIRST_REPLICA), "before the last fight");
        assert!(outfit_won(2, 1260, FIRST_REPLICA) && outfit_won(2, 1400, FIRST_REPLICA));
        assert!(!outfit_won(4, 9999, u32::MAX));
    }
}
