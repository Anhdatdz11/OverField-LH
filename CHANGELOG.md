# Changelog

All notable changes for the `W5.0-BetaTest-1.0` milestone are documented in this file.

## [W5.0-BetaTest-1.0] - 2026-12-18

### Added
- **First-Time Login & Day-0 Onboarding (`SceneGuide 100`):**
  - Added `init-account-slot` CLI subcommand and automatic Day-0 initialization on first login (`1001`/`1003`) starting in `SceneGuide 100` with starter explorer `101001 菲`, non-empty name fallback (`Explorer_<pid>`), and atomic `open_space` transition into `world9999` (`Rota` `Born[0]`).
  - Added default Day-0 profile initialization: Avatar Fei (`41101`), phone wallpaper `广场的天空` (`8000`), phone case (`7000`), and real `create_time_epoch` timestamp, without altering existing legacy profiles.
  - Added migration `0033_w48_onboarding_and_v2_recovery.sql` (`player_onboarding`, `player_onboarding_effects`, `player_rewarded_stories`) for origin routing and idempotent effect tracking.
- **`LH Primary + LH Fallback` Policy Engine (`lh_policy.rs`):**
  - Routed `new_day0` accounts through typed `LH Primary` rules while preserving `LH Fallback` behavior for canonical, rich, and `v2_recovered` saves.
  - Added Area `1001` first-unlock EXP/Level rewards (`Story 01 + Area 1001 + Story 02` -> Lv.3 + 25 EXP), Story `1726` reward completion and chapter chaining, and `PlayerLevelReached` (`36`) progression facts.
  - Added the full `星云树` (MoonStone) 196-node reward table including `二段跳` (`101000000`), with pre-debit fail-closed guards on unmapped icon nodes (`(2, 2)` and `(1001, 34)`).
  - Wired Achieve progress producers (`36`, `37`, `39`, `40`, `43`, `44`, `50`, `76`, `113`, `127`, `168`, etc.) covering 29 high-risk quests and out-of-catalog quest unlocks (`100088`, `101011`, `101012`).
- **TreasureBox & Loot Engine (`LH Fixed Primary + LH RNG Fallback`):**
  - Added Scene 100 static (`30001`/`30002`) and dynamic (`1451` -> `3001`/`3002`) tutorial chest progression.
  - Added 4 fixed hidden chests scoped strictly to `Scene 1` (`index 4 -> 1102×1`, `index 6 -> 1101×1`, `index 7 -> 5041907×1`, `index 10 -> 4200203×1`), leaving `Dungeon 2000`, `Scene 100`, 4h normal chests, and remaining hidden chests on the LH Fallback RNG / Dungeon engine.
  - Updated Riddle (`2001`/`2002`) chests to grant catalog `192×10` within the daily quota (`RiddleQuotaFallbackV1` fallback when quota is exceeded).
  - Synchronized `Staged` dynamic chest TTL handling between `SceneDataNotice` (`1016`) and `TreasureBoxOpenReq` (`1745`) so staged chests remain openable.
- **Gacha Authority & Legacy (`v2`) Recovery:**
  - Enforced per-account banner state gating (`ui_gacha_type` `1`/`6` hidden globally; active pools gated by catalog and `gacha_times < max_times`) plus the Day-0 tutorial single-pull window (`2000 X1 -> 102001`).
  - Added idempotent legacy `v2` recovery (`reconcile_v2_deferred_state_tx` and `reconcile_v2_treasure_boxes_tx`) restoring historical gacha records with preserved pity, deferred quests/archive/tutorial state, and 12 legacy treasure boxes without overwriting newer saves or duplicating items.
- **Newcomer Support Event (`菲的新人支援`):**
  - Added `activity_quest_day_achieves` lookup and `claim_activity_quest_day_batch` in `ActivityQuestRewardReq` (`1991`/`1992`) to support day-batch claims (`activity_id: 1001`, `param: 1..7`, `is_progress: false`) alongside individual achieve and progress milestone claims (`1990`/`1982`/`1400`).

### Changed
- **Release Polish & Repository Sanitization:**
  - Hardened `.gitignore` to exclude build artifacts, SQLite databases, logs, archives, binaries, external game catalogs/assets, wiki dumps, and secrets.
  - Parameterized all `--ignored` catalog/save integration tests and probe scripts via `LH_TEST_*` environment variables, removing personal machine paths from source, scripts, and docs.
  - Applied workspace-wide `cargo fmt --all` and verified `cargo clippy --workspace --all-targets --locked --offline -- -D warnings` with 0 warnings.

### Known Limitations / Beta Notes
- **Single-Item Chest Pickup (`pickIndex`):** `1747 TreasureBoxPickupReq` retains 0-based `pickIndex` handling with `treasure_box_pickup_single` INFO telemetry; live Unity client edge-case verification for single-item vs. pick-all interactions is ongoing.
- **Live Unity Client Verification:** All backend/headless TCP, SQLite, catalog, and contract probes pass; end-to-end live Unity client playtesting for W4.8–W5.0 flows (Day-0 onboarding walkthrough, `菲的新人支援` UI claims, Scene 1 / Riddle chest pickups, and banner UI gating) continues under `W5.0-BetaTest-1.0`.
- **Unmapped MoonStone Nodes:** MoonStone nodes `(2, 2)` and `(1001, 34)` lack mapped catalog icons and safely return `CfgNotFound` prior to currency debit.
