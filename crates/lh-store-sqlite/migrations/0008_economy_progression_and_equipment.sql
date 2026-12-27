-- Logical Schema v3 additive migration 0008 (Batches 2 & 3: Economy, Progression, Character & Equipment).
-- Migration 0007 remains reserved for Batch 4 (Combat & Dungeon).

-- 04_economy_and_inventory
CREATE TABLE IF NOT EXISTS player_supply_box (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    box_state TEXT NOT NULL CHECK (box_state IN ('disabled', 'scheduled')),
    next_reward_time BIGINT NOT NULL DEFAULT 0 CHECK (next_reward_time BETWEEN 0 AND 253402271999),
    updated_utc TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS player_energy_vitality (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    energy_buy_num BIGINT NOT NULL DEFAULT 0 CHECK (energy_buy_num >= 0),
    energy_buy_day BIGINT NOT NULL DEFAULT 0,
    energy_updated_at BIGINT NOT NULL DEFAULT 0,
    vitality_buy_num BIGINT NOT NULL DEFAULT 0 CHECK (vitality_buy_num >= 0),
    vitality_buy_day BIGINT NOT NULL DEFAULT 0,
    vitality_updated_at BIGINT NOT NULL DEFAULT 0,
    month_card_overdue_time BIGINT NOT NULL DEFAULT 0,
    month_card_reward_days BIGINT NOT NULL DEFAULT 0 CHECK (month_card_reward_days >= 0),
    month_card_last_claim_day BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS player_shop_purchases (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    shop_id BIGINT NOT NULL CHECK (shop_id > 0),
    grid_id BIGINT NOT NULL CHECK (grid_id > 0),
    buy_times BIGINT NOT NULL DEFAULT 0 CHECK (buy_times >= 0),
    update_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, shop_id, grid_id)
);

CREATE TABLE IF NOT EXISTS player_temp_pack (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    slot_index BIGINT NOT NULL CHECK (slot_index >= 0),
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    item_tag INTEGER NOT NULL DEFAULT 0,
    count BIGINT NOT NULL CHECK (count > 0),
    gear_category TEXT,
    level BIGINT NOT NULL DEFAULT 1,
    rank BIGINT NOT NULL DEFAULT 0,
    main_stats_json TEXT NOT NULL DEFAULT '{}',
    sub_stats_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, slot_index)
);

-- 08_progression
CREATE TABLE IF NOT EXISTS player_quests (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    quest_id BIGINT NOT NULL CHECK (quest_id > 0),
    quest_type INTEGER NOT NULL DEFAULT 0,
    status INTEGER NOT NULL DEFAULT 1 CHECK (status BETWEEN 0 AND 3),
    complete_count BIGINT NOT NULL DEFAULT 0 CHECK (complete_count >= 0),
    bonus_times BIGINT NOT NULL DEFAULT 0 CHECK (bonus_times >= 0),
    activity_id BIGINT NOT NULL DEFAULT 0,
    conditions_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, quest_id)
);

CREATE TABLE IF NOT EXISTS player_achievements (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    achieve_id BIGINT NOT NULL CHECK (achieve_id > 0),
    count BIGINT NOT NULL DEFAULT 0 CHECK (count >= 0),
    finished BOOLEAN NOT NULL DEFAULT FALSE,
    finish_time BIGINT NOT NULL DEFAULT 0,
    rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, achieve_id)
);

CREATE TABLE IF NOT EXISTS player_achievement_groups (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    group_id BIGINT NOT NULL CHECK (group_id > 0),
    rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, group_id)
);

CREATE TABLE IF NOT EXISTS player_manual_flags (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    flag_id BIGINT NOT NULL CHECK (flag_id > 0),
    status INTEGER NOT NULL DEFAULT 0 CHECK (status IN (0, 1)),
    dungeon_task_finish_num BIGINT,
    PRIMARY KEY (player_id, flag_id)
);

CREATE TABLE IF NOT EXISTS player_collected_items (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    PRIMARY KEY (player_id, item_id)
);

CREATE TABLE IF NOT EXISTS player_scene_collections (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    collection_id BIGINT NOT NULL CHECK (collection_id > 0),
    PRIMARY KEY (player_id, collection_id)
);

CREATE TABLE IF NOT EXISTS player_daily_tasks (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    reset_day BIGINT NOT NULL DEFAULT 0,
    tasks_json TEXT NOT NULL DEFAULT '{}',
    today_converted BIGINT NOT NULL DEFAULT 0 CHECK (today_converted >= 0),
    exchange_times_left BIGINT NOT NULL DEFAULT 0 CHECK (exchange_times_left >= 0),
    progress BIGINT NOT NULL DEFAULT 0 CHECK (progress >= 0)
);

CREATE TABLE IF NOT EXISTS player_level_rewards (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    level BIGINT NOT NULL CHECK (level > 0),
    PRIMARY KEY (player_id, level)
);

CREATE TABLE IF NOT EXISTS player_tutorials (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    tutorial_id BIGINT NOT NULL CHECK (tutorial_id > 0),
    tutorial_name TEXT NOT NULL DEFAULT '' CHECK (length(CAST(tutorial_name AS BLOB)) <= 128),
    PRIMARY KEY (player_id, tutorial_id)
);

-- 03_character_and_equipment
CREATE TABLE IF NOT EXISTS player_poster_illustration_claims (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    illustration_id BIGINT NOT NULL CHECK (illustration_id > 0),
    PRIMARY KEY (player_id, illustration_id)
);

CREATE TABLE IF NOT EXISTS player_character_achieve_claims (
    player_id BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    claim_kind TEXT NOT NULL CHECK (claim_kind IN ('reward_index', 'badge')),
    claim_id BIGINT NOT NULL CHECK (claim_id > 0),
    PRIMARY KEY (player_id, character_id, claim_kind, claim_id),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE IF NOT EXISTS player_weapon_inscriptions (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    inscription_id BIGINT NOT NULL CHECK (inscription_id > 0),
    level BIGINT NOT NULL DEFAULT 1 CHECK (level >= 1),
    weapon_instance_id BIGINT,
    PRIMARY KEY (player_id, inscription_id),
    FOREIGN KEY (player_id, weapon_instance_id) REFERENCES player_items_instanced (player_id, instance_id) ON DELETE SET NULL
);

-- Idempotent backfills from canonical_retained_sections (only when state = 'known').
INSERT INTO player_supply_box (player_id, box_state, next_reward_time)
SELECT player_id,
       json_extract(body_json, '$.box_state'),
       CASE
           WHEN json_extract(body_json, '$.box_state') = 'scheduled'
                AND json_type(body_json, '$.nextRewardTime') = 'integer'
                AND json_extract(body_json, '$.nextRewardTime') BETWEEN 1 AND 253402271999
           THEN json_extract(body_json, '$.nextRewardTime')
           ELSE 0
       END
FROM canonical_retained_sections
WHERE section = 'm1_boot_v1_2.supply_box'
  AND json_valid(body_json)
  AND json_extract(body_json, '$.state') = 'known'
  AND json_extract(body_json, '$.box_state') IN ('disabled', 'scheduled')
ON CONFLICT (player_id) DO NOTHING;

INSERT INTO player_manual_flags (player_id, flag_id, status, dungeon_task_finish_num)
SELECT crs.player_id,
       json_extract(entry.value, '$.flagId'),
       json_extract(entry.value, '$.status'),
       CASE
           WHEN json_type(entry.value, '$.dungeonTaskFinishNum') = 'integer'
           THEN json_extract(entry.value, '$.dungeonTaskFinishNum')
           ELSE NULL
       END
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.flags') = 'array'
         THEN json_extract(crs.body_json, '$.flags')
         ELSE '[]'
     END) AS entry
WHERE crs.section = 'm1_boot_v1_2.manual_flags'
  AND json_type(entry.value, '$.flagId') = 'integer'
  AND json_extract(entry.value, '$.flagId') > 0
  AND json_type(entry.value, '$.status') = 'integer'
  AND json_extract(entry.value, '$.status') IN (0, 1)
ON CONFLICT (player_id, flag_id) DO NOTHING;

INSERT INTO player_collected_items (player_id, item_id)
SELECT crs.player_id, entry.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.itemIds') = 'array'
         THEN json_extract(crs.body_json, '$.itemIds')
         ELSE '[]'
     END) AS entry
WHERE crs.section = 'm1_boot_v1_2.collected_items'
  AND entry.type = 'integer'
  AND entry.value > 0
ON CONFLICT (player_id, item_id) DO NOTHING;

INSERT INTO player_scene_collections (player_id, collection_id)
SELECT crs.player_id, entry.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.collection_ids') = 'array'
         THEN json_extract(crs.body_json, '$.collection_ids')
         ELSE '[]'
     END) AS entry
WHERE crs.section = 'm1_boot_v1_2.scene_collections'
  AND entry.type = 'integer'
  AND entry.value > 0
ON CONFLICT (player_id, collection_id) DO NOTHING;

INSERT INTO player_achievement_groups (player_id, group_id, rewarded)
SELECT crs.player_id,
       CAST(grp.key AS INTEGER),
       COALESCE(json_extract(grp.value, '$.isReward') = 1, 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.groups') = 'object'
         THEN json_extract(crs.body_json, '$.groups')
         ELSE '{}'
     END) AS grp
WHERE crs.section = 'm1_boot_v1_2.achievement_groups'
  AND CAST(grp.key AS INTEGER) > 0
  AND json_type(grp.value) = 'object'
ON CONFLICT (player_id, group_id) DO NOTHING;

INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
SELECT crs.player_id,
       json_extract(ach.value, '$.achieveId'),
       COALESCE(json_extract(ach.value, '$.count'), 0),
       0,
       0,
       0
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.groups') = 'object'
         THEN json_extract(crs.body_json, '$.groups')
         ELSE '{}'
     END) AS grp,
     json_each(CASE
         WHEN json_type(grp.value, '$.currentGroupAchieveInfo.achieveLst') = 'array'
         THEN json_extract(grp.value, '$.currentGroupAchieveInfo.achieveLst')
         ELSE '[]'
     END) AS ach
WHERE crs.section = 'm1_boot_v1_2.achievement_groups'
  AND json_type(ach.value, '$.achieveId') = 'integer'
  AND json_extract(ach.value, '$.achieveId') > 0
ON CONFLICT (player_id, achieve_id) DO NOTHING;

INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
SELECT crs.player_id,
       json_extract(fin.value, '$.achieveId'),
       0,
       1,
       COALESCE(json_extract(fin.value, '$.finishTime'), 0),
       0
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.groups') = 'object'
         THEN json_extract(crs.body_json, '$.groups')
         ELSE '{}'
     END) AS grp,
     json_each(CASE
         WHEN json_type(grp.value, '$.currentGroupAchieveInfo.finishAchieveLst') = 'array'
         THEN json_extract(grp.value, '$.currentGroupAchieveInfo.finishAchieveLst')
         ELSE '[]'
     END) AS fin
WHERE crs.section = 'm1_boot_v1_2.achievement_groups'
  AND json_type(fin.value, '$.achieveId') = 'integer'
  AND json_extract(fin.value, '$.achieveId') > 0
ON CONFLICT (player_id, achieve_id) DO UPDATE SET
    finished = TRUE,
    finish_time = excluded.finish_time;

INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
SELECT crs.player_id,
       rew.value,
       0,
       1,
       0,
       1
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.groups') = 'object'
         THEN json_extract(crs.body_json, '$.groups')
         ELSE '{}'
     END) AS grp,
     json_each(CASE
         WHEN json_type(grp.value, '$.currentGroupAchieveInfo.rewardedAchieveIdLst') = 'array'
         THEN json_extract(grp.value, '$.currentGroupAchieveInfo.rewardedAchieveIdLst')
         ELSE '[]'
     END) AS rew
WHERE crs.section = 'm1_boot_v1_2.achievement_groups'
  AND rew.type = 'integer'
  AND rew.value > 0
ON CONFLICT (player_id, achieve_id) DO UPDATE SET
    finished = TRUE,
    rewarded = TRUE;
