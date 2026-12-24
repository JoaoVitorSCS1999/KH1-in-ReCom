# Donald and Goofy as party members: what KH1 does and where the port stands

Branch `Re-Re-Reverse/Rebirth`. KH1's rules: workspace `knowledge/KH1/kh1-party-{field,battle,growth}.md`.
Re:CoM's side: `knowledge/ReCoM/recom-party-followers.md`. Owner: "vc tem que mapear e implementar tudo"
(2026-12-12). Opt-in while unfinished: `party_members = on` only (the old marker file no longer works; `crash-causes.md` 1).

**The rule**: as in KH1, exactly. Read KH1's rule, then port it; no invented values
(`docs/design-philosophy-instructions.md` § Donald and Goofy are KH1's).

Status: **done** = built and reported working by the owner; **built** = in the code, not confirmed in
game; **partial**; **missing**.

## Field
| # | KH1 | Status |
|---|---|---|
| F1 | Appear in every field room once met; formation behind Sora | done (Goofy's met bit is an Assumption) |
| F2 | Walk / run / stop gates, turning | built |
| F3 | Stand on the floor, obstacle jump | partial: no wall probe |
| F4 | Warp when stuck (off-screen trail point, fade) | partial: fixed trail point, no fade |
| F5 | Jump and glide to catch up (needs Glide) | missing |
| F6 | Ladders / ledges, swimming | missing |
| F7 | Room entry placement, hidden in events | partial: stand still in field events |

## Battle
| # | KH1 | Status |
|---|---|---|
| B1 | Appear in every battle | done |
| B2 | Target pick and drop | built |
| B3 | Party follows Sora's lock-on; alert state | partial: lock-on |
| B4 | Regular swings and leap swings, their motions and timing | built |
| B5 | Attack choice by Customize frequency, at most two in a chain | missing |
| B6 | Hop back or sideways, hold, approach | partial |
| B7 | Damage by Strength and weapon, enemy Defense | partial: Strength only |
| B8 | MP from their own hits | built |
| B9 | Donald: Fire, Blizzard, Thunder, Cure, Gravity, Stop, Aero | partial: Fire, Blizzard, Thunder, Cure (assumed known from the start) |
| B10 | Goofy: Charge, Rocket, Tornado | built |
| B11 | Goofy's shield moves (guard, advance, rush) | missing |
| B12 | Support: items, MP Gift, Evolution | partial: MP Gift, Evolution |
| B13 | Take hits; flinch and knock-back with their clips | built |
| B14 | Knock-out, count-down, revival by healing | built (no healing reaches them yet) |

## Growth, menus, HUD
| # | KH1 | Status |
|---|---|---|
| G1 | HP, MP, AP, Strength, Defense per level | built (level follows Sora's) |
| G2 | Abilities learned by level, listed in Abilities, equipped with AP | built (not yet seen with an entry) |
| G3 | Each ability's effect (17 ids) | partial: all but Jackpot, Lucky Strike, Treasure Magnet |
| G4 | HP / MP kept in the save | built |
| G5 | HP and MP gauges with portraits | partial: portraits only, no rings |
| G6 | Customize (frequency per action, presets) | missing |
| G7 | Item slots, giving items to them, use in battle | missing |
| G8 | Equipment (weapons, accessories) | missing |
| G9 | Voices and sound of their actions | missing |
| G10 | A setting to turn the party on or off (instead of the marker) | built (ini; not in the camp's Settings) |

## Invented values (to be replaced by KH1's rules, before new features)

| Where | Invented | KH1's source to read |
|---|---|---|
| Blow power | no enemy Defense | KH1's damage formula |
| Donald's spells | known from the start, cast 60 / release 30 frames, power 2 x Strength, one straight Blizzard shard | spell-learning events, `.mag` scripts, magic power |
| Cure / Evolution / MP Gift | a third of Sora's max HP, 1 MP given | the heal and gift formulas |
| Goofy's specials | live frames; the Tornado's 8-frame re-hit | the clips' hit tracks and records |
| Support pose | Goofy plays his idle | his support motions |
| Movement | floor tolerance, obstacle jump rule, separation push, warp point, 8 frames to show standing | wall probe `0x1401D3120`, warp `0x1401D2090`, actor collision |
| Reactions | knock-back push 6 units for 20 frames; which side's clip | `0x1402C7300` |
| Re-target | enemy radius 40, ground enemy band 100 | enemy part radius |

## Order of work
0. The invented values above, blows' contact first.
1. B4 (swings as KH1's), B6, B3, B5: combat feel.
2. B8, B10, B11 and G3 for Goofy.
3. G5, G4, B9, B14 (healing).
4. G6, G7, B12, G8.
5. F4, F5, F6, G9, G10.

## Unknown (research or the owner)
- Which story events teach Donald each spell.
- Whether KH1 refills item slots after a battle.
