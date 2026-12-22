//! Donald's and Goofy's HP and knock-out, KH1's rules (workspace
//! `knowledge/KH1/kh1-party-battle.md` § Knock-out and revival). Engine-free; 60 Hz frames.

/// Seconds down before standing again: Donald, Goofy (`btltbl+0xD4`).
const DOWN_SECONDS: [f32; 2] = [80.0, 60.0];
/// Clip lengths, Donald and Goofy: flinch, knock-back, get-up (air ones are the same for both).
const FLINCH: [f32; 2] = [50.0, 60.0];
const KNOCK: [f32; 2] = [120.0, 118.0];
const AIR_FLINCH: f32 = 32.0;
const AIR_KNOCK: f32 = 40.0;
const RISE: [f32; 2] = [192.0, 112.0];
/// Untouchable after a reaction or the get-up.
const SAFE: f32 = 30.0;
/// A blow of this share of max HP (percent) knocks back instead of flinching.
const KNOCK_PERCENT: u32 = 20;
/// Outside battle the count runs this much faster.
const FIELD_RATE: f32 = 8.0;

/// What a hit member is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reaction {
    Flinch,
    Knock,
    AirFlinch,
    AirKnock,
    Down,
    Rise,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vitals {
    pub hp: u32,
    pub max_hp: u32,
    /// Frames of count-down left while down (0: standing).
    down: f32,
    /// The hit or get-up playing, and its frames left.
    reaction: Option<(Reaction, f32)>,
    safe: f32,
    /// Second Chance equipped.
    pub second_chance: bool,
}

impl Vitals {
    pub fn new(max_hp: u32) -> Vitals {
        Vitals { hp: max_hp, max_hp, down: 0.0, reaction: None, safe: 0.0, second_chance: false }
    }

    pub fn is_down(&self) -> bool {
        self.hp == 0
    }

    /// What the member is doing instead of acting.
    pub fn reaction(&self) -> Option<Reaction> {
        if self.is_down() {
            Some(Reaction::Down)
        } else {
            self.reaction.map(|r| r.0)
        }
    }

    pub fn hittable(&self) -> bool {
        !self.is_down() && self.reaction.is_none() && self.safe <= 0.0
    }

    /// HP from the save (a member saved down starts a new count).
    pub fn restore(&mut self, who: usize, hp: u32) {
        self.hp = hp.min(self.max_hp);
        self.down = if self.hp == 0 { DOWN_SECONDS[who.min(1)] * 60.0 } else { 0.0 };
    }

    /// A new maximum (a level-up): KH1 does not refill HP.
    pub fn set_max(&mut self, max_hp: u32) {
        self.max_hp = max_hp;
        self.hp = self.hp.min(max_hp);
    }

    /// Damage for member `who`; true when this blow knocks them down.
    pub fn damage(&mut self, who: usize, amount: u32, airborne: bool) -> bool {
        if !self.hittable() || amount == 0 {
            return false;
        }
        // Second Chance: a blow that would end it from above 1 HP leaves 1.
        let left = self.hp.saturating_sub(amount);
        self.hp = if left == 0 && self.second_chance && self.hp > 1 { 1 } else { left };
        if self.hp == 0 {
            self.down = DOWN_SECONDS[who.min(1)] * 60.0;
        } else {
            let who = who.min(1);
            self.reaction = Some(match (amount * 100 >= self.max_hp * KNOCK_PERCENT, airborne) {
                (false, false) => (Reaction::Flinch, FLINCH[who]),
                (true, false) => (Reaction::Knock, KNOCK[who]),
                (false, true) => (Reaction::AirFlinch, AIR_FLINCH),
                (true, true) => (Reaction::AirKnock, AIR_KNOCK),
            });
        }
        self.hp == 0
    }

    /// Healing revives at once; on a downed member it counts half without Second Wind.
    pub fn heal(&mut self, amount: u32, second_wind: bool) {
        let amount = if self.is_down() && !second_wind { amount / 2 } else { amount };
        self.hp = (self.hp + amount).min(self.max_hp);
        if self.hp > 0 {
            self.down = 0.0;
        }
    }

    /// One frame of `step`; true when the member stands up (half HP, all with Second Wind).
    pub fn tick(&mut self, who: usize, step: f32, battle: bool, second_wind: bool) -> bool {
        if !self.is_down() {
            match &mut self.reaction {
                Some((_, left)) => {
                    *left -= step;
                    if *left <= 0.0 {
                        self.reaction = None;
                        self.safe = SAFE;
                    }
                }
                None => self.safe = (self.safe - step).max(0.0),
            }
            return false;
        }
        let rate = if battle { 1.0 } else { FIELD_RATE } * if second_wind { 2.0 } else { 1.0 };
        self.down -= step * rate;
        if self.down > 0.0 {
            return false;
        }
        self.hp = if second_wind { self.max_hp } else { (self.max_hp / 2).max(1) };
        self.down = 0.0;
        self.reaction = Some((Reaction::Rise, RISE[who.min(1)]));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_blows_flinch_big_ones_knock_back_then_a_grace() {
        let mut v = Vitals::new(40);
        v.damage(0, 7, false);
        assert_eq!(v.reaction(), Some(Reaction::Flinch));
        assert!(!v.damage(0, 7, false) && v.hp == 33);
        for _ in 0..50 {
            v.tick(0, 1.0, true, false);
        }
        assert!(v.reaction().is_none() && !v.hittable());
        for _ in 0..30 {
            v.tick(0, 1.0, true, false);
        }
        v.damage(0, 8, true);
        assert_eq!(v.reaction(), Some(Reaction::AirKnock));
    }

    #[test]
    fn down_then_up_at_half_after_kh1s_count() {
        let mut v = Vitals::new(12);
        assert!(!v.damage(0, 5, false));
        assert!({ for _ in 0..3 { v.tick(0, 99.0, true, false); } v.damage(0, 20, false) } && v.is_down());
        for _ in 0..80 * 60 - 1 {
            assert!(!v.tick(0, 1.0, true, false));
        }
        assert!(v.tick(0, 1.0, true, false));
        assert_eq!(v.hp, 6);
    }

    #[test]
    fn the_field_counts_faster_and_healing_revives_at_half_value() {
        let mut v = Vitals::new(20);
        v.damage(1, 20, false);
        for _ in 0..60 * 60 / 8 - 1 {
            assert!(!v.tick(1, 1.0, false, false));
        }
        assert!(v.tick(1, 1.0, false, false));
        for _ in 0..200 {
            v.tick(1, 1.0, false, false);
        }
        assert!(v.hittable());
        v.damage(1, 99, false);
        v.heal(10, false);
        assert_eq!(v.hp, 5);
        v.set_max(4);
        assert_eq!(v.hp, 4);
    }
}
