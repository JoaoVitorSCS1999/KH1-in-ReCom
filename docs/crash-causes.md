# Crash causes: never again

One entry per crash: what happened, the proven cause, the rule that prevents it. Read before touching the same area.

## 1. Battle start, exe `0x1402ABBB7` (2026-12-13, 0.198.65 and 0.198.66)

- **Seen**: `0xc0000005` reading `0xffffffffffffffff` at the first battle; CEntity ctor `0x1401A22B0` -> CTask ctor
  `0x1402AB850` -> add to the parent's child list `0x1402ABBA0`; the mod's frame on the stack is
  `win::field_follower::update` (named by matching its bytes in a build with symbols).
- **Cause**: Donald and Goofy were running with `party_members = off`: the marker file `kh1-recom-donald-pilot`, left in
  the game folder by an earlier test build (2026-11-29), still turned them on.
- **Open**: with `party_members = on` the battle creation still gets a bad parent (likely the value read at
  `PLAYER_MANAGER` in `spawn`: not proven). The setting is unfinished until that is fixed and tested.
- **Rules**: an unfinished feature is turned on by its setting only, never by a leftover file; test builds keep their
  symbols.

## 2. Naming DDD's magic copies (Stage 464)

- **Cause**: the DLL switch that names the copied effects crashed the game; left off (`win::ddd_fx::ENABLED`).
- **Rule**: keep it off until the crash is understood.

## 3. Installing while the game starts (2026-12-12)

- **Cause**: the Build wiped the built files under a starting game (Sora froze in Guard).
- **Rule**: check that the game is closed right before `tools/dev-install.sh`.
