-- Batch 4 additive tables: Combat, Encounters, FlagBattles, Dungeons, Solo Abyss & Solo BossRush.
-- Strictly additive: zero modifications to 0003-0006, 0008-0009, or canonical_retained_sections.

CREATE TABLE IF NOT EXISTS player_dungeons (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    dungeon_id BIGINT NOT NULL CHECK (dungeon_id > 0),
    all_task_finished BOOLEAN NOT NULL DEFAULT FALSE,
    enter_times BIGINT NOT NULL DEFAULT 0,
    exit_times BIGINT NOT NULL DEFAULT 0,
    finish_times BIGINT NOT NULL DEFAULT 0,
    last_finish_time BIGINT NOT NULL DEFAULT 0,
    last_enter_time BIGINT NOT NULL DEFAULT 0,
    task_finish_reward INTEGER NOT NULL DEFAULT 0,
    star_reward INTEGER NOT NULL DEFAULT 0,
    best_star INTEGER NOT NULL DEFAULT 0,
    coins_json TEXT NOT NULL DEFAULT '[]',
    monsters_json TEXT NOT NULL DEFAULT '[]',
    char1 BIGINT NOT NULL DEFAULT 0,
    char2 BIGINT NOT NULL DEFAULT 0,
    char3 BIGINT NOT NULL DEFAULT 0,
    pos_json TEXT NOT NULL DEFAULT '{}',
    rot_json TEXT NOT NULL DEFAULT '{}',
    is_open_secret_box BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, dungeon_id)
);

CREATE TABLE IF NOT EXISTS player_active_dungeon (
    player_id INTEGER PRIMARY KEY REFERENCES players (player_id) ON DELETE CASCADE,
    dungeon_id BIGINT NOT NULL CHECK (dungeon_id > 0),
    started_at BIGINT NOT NULL DEFAULT 0,
    start_operate_at BIGINT NOT NULL DEFAULT 0,
    char1 BIGINT NOT NULL DEFAULT 0,
    char2 BIGINT NOT NULL DEFAULT 0,
    char3 BIGINT NOT NULL DEFAULT 0,
    dead_chars_json TEXT NOT NULL DEFAULT '[]',
    pending_drops_json TEXT NOT NULL DEFAULT '[]',
    updated_at BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS player_encounters (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    encounter_id BIGINT NOT NULL CHECK (encounter_id > 0),
    state INTEGER NOT NULL DEFAULT 0,
    box_id BIGINT NOT NULL DEFAULT 0,
    updated_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, encounter_id)
);

CREATE TABLE IF NOT EXISTS player_flags (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    battle_id BIGINT NOT NULL CHECK (battle_id > 0),
    mission_type INTEGER NOT NULL DEFAULT 0,
    state INTEGER NOT NULL DEFAULT 0,
    finish_times BIGINT NOT NULL DEFAULT 0,
    voice_id BIGINT NOT NULL DEFAULT 0,
    updated_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, battle_id)
);

CREATE TABLE IF NOT EXISTS player_abyss_state (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    season_id BIGINT NOT NULL CHECK (season_id > 0),
    bonus_type INTEGER NOT NULL DEFAULT 0,
    dungeon_id BIGINT NOT NULL DEFAULT 0,
    team_index BIGINT NOT NULL DEFAULT 0,
    char1 BIGINT NOT NULL DEFAULT 0,
    char2 BIGINT NOT NULL DEFAULT 0,
    char3 BIGINT NOT NULL DEFAULT 0,
    best_star INTEGER NOT NULL DEFAULT 0,
    best_time BIGINT NOT NULL DEFAULT 0,
    state_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (player_id, season_id, bonus_type, dungeon_id)
);

CREATE TABLE IF NOT EXISTS player_abyss_claims (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    season_id BIGINT NOT NULL CHECK (season_id > 0),
    condition_id BIGINT NOT NULL CHECK (condition_id > 0),
    PRIMARY KEY (player_id, season_id, condition_id)
);

CREATE TABLE IF NOT EXISTS player_boss_rush_state (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    season_id BIGINT NOT NULL CHECK (season_id > 0),
    best_total_score BIGINT NOT NULL DEFAULT 0,
    total_rank_ratio BIGINT NOT NULL DEFAULT 0,
    current_stage_index INTEGER NOT NULL DEFAULT -1,
    battle_start_time BIGINT NOT NULL DEFAULT 0,
    stage_infos_json TEXT NOT NULL DEFAULT '[]',
    used_characters_json TEXT NOT NULL DEFAULT '[]',
    active_battle_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (player_id, season_id)
);

CREATE TABLE IF NOT EXISTS player_boss_rush_claims (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    season_id BIGINT NOT NULL CHECK (season_id > 0),
    achieve_id BIGINT NOT NULL CHECK (achieve_id > 0),
    PRIMARY KEY (player_id, season_id, achieve_id)
);

-- Idempotent backfill of BossRush season summaries from canonical_retained_sections (only when state = 'known').
INSERT INTO player_boss_rush_state (
    player_id, season_id, best_total_score, total_rank_ratio, current_stage_index,
    battle_start_time, stage_infos_json, used_characters_json, active_battle_json
)
SELECT crs.player_id,
       CAST(s.key AS INTEGER),
       COALESCE(json_extract(s.value, '$.info.best_total_score'), 0),
       COALESCE(json_extract(s.value, '$.info.total_rank_ratio'), 0),
       COALESCE(json_extract(s.value, '$.info.current_stage_index'), -1),
       0,
       COALESCE(json_extract(s.value, '$.info.stage_infos'), '[]'),
       COALESCE(json_extract(s.value, '$.info.used_characters'), '[]'),
       '{}'
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.seasons') = 'object'
         THEN json_extract(crs.body_json, '$.seasons')
         ELSE '{}'
     END) AS s
WHERE crs.section = 'm1_boot_v1_2.boss_rush'
  AND CAST(s.key AS INTEGER) > 0
  AND json_type(s.value, '$.info') = 'object'
ON CONFLICT (player_id, season_id) DO NOTHING;
