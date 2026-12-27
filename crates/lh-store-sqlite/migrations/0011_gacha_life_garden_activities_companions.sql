-- Batch 6 additive tables: Gacha, Life & Crafting, Garden extras, Events & Activities, Companions & Explore Dispatch.
-- Strictly additive: zero modifications to 0003-0010 or canonical_retained_sections.

CREATE TABLE IF NOT EXISTS player_gacha_pity (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    pity_key BIGINT NOT NULL CHECK (pity_key > 0),
    pity_count INTEGER NOT NULL DEFAULT 0 CHECK (pity_count >= 0),
    sr_pity_count INTEGER NOT NULL DEFAULT 0 CHECK (sr_pity_count >= 0),
    big_guarantee_active BOOLEAN NOT NULL DEFAULT FALSE,
    total_draws INTEGER NOT NULL DEFAULT 0 CHECK (total_draws >= 0),
    full_pick_claimed BOOLEAN NOT NULL DEFAULT FALSE,
    optional_up_item BIGINT NOT NULL DEFAULT 0,
    optional_value INTEGER NOT NULL DEFAULT 0 CHECK (optional_value >= 0),
    choose_pool_id BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, pity_key)
);

CREATE TABLE IF NOT EXISTS player_gacha_records (
    record_id INTEGER PRIMARY KEY AUTOINCREMENT,
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    gacha_id BIGINT NOT NULL CHECK (gacha_id > 0),
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    gacha_time BIGINT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_player_gacha_records_player_banner
    ON player_gacha_records (player_id, gacha_id, record_id DESC);

CREATE TABLE IF NOT EXISTS player_life_professions (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    life_type INTEGER NOT NULL CHECK (life_type BETWEEN 1 AND 6),
    level BIGINT NOT NULL DEFAULT 1 CHECK (level >= 1),
    proficiency BIGINT NOT NULL DEFAULT 0 CHECK (proficiency >= 0),
    PRIMARY KEY (player_id, life_type)
);

CREATE TABLE IF NOT EXISTS player_life_skills (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    life_type INTEGER NOT NULL CHECK (life_type BETWEEN 1 AND 6),
    skill_id BIGINT NOT NULL CHECK (skill_id > 0),
    level BIGINT NOT NULL DEFAULT 0 CHECK (level >= 0),
    start_study_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, life_type, skill_id)
);

CREATE TABLE IF NOT EXISTS player_life_achieves (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    life_type INTEGER NOT NULL CHECK (life_type BETWEEN 1 AND 6),
    achieve_id BIGINT NOT NULL CHECK (achieve_id > 0),
    count BIGINT NOT NULL DEFAULT 0 CHECK (count >= 0),
    rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, life_type, achieve_id)
);

CREATE TABLE IF NOT EXISTS player_garden_likes (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    target_player_id INTEGER NOT NULL,
    like_day BIGINT NOT NULL DEFAULT 0,
    like_count INTEGER NOT NULL DEFAULT 0 CHECK (like_count >= 0),
    updated_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, target_player_id, like_day)
);

CREATE TABLE IF NOT EXISTS player_room_decor (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    decor_id BIGINT NOT NULL CHECK (decor_id > 0),
    pos_id BIGINT NOT NULL DEFAULT 0,
    item_id BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, decor_id, pos_id)
);

CREATE TABLE IF NOT EXISTS player_handing_furniture (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    furniture_id BIGINT NOT NULL CHECK (furniture_id > 0),
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    PRIMARY KEY (player_id, furniture_id)
);

CREATE TABLE IF NOT EXISTS player_activities (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    activity_id BIGINT NOT NULL CHECK (activity_id > 0),
    sub_key TEXT NOT NULL DEFAULT '',
    progress BIGINT NOT NULL DEFAULT 0,
    claimed BOOLEAN NOT NULL DEFAULT FALSE,
    data_json TEXT NOT NULL DEFAULT '{}',
    updated_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, activity_id, sub_key)
);

CREATE TABLE IF NOT EXISTS player_battle_pass (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    bp_id BIGINT NOT NULL CHECK (bp_id > 0),
    level BIGINT NOT NULL DEFAULT 1 CHECK (level >= 1),
    current_exp BIGINT NOT NULL DEFAULT 0 CHECK (current_exp >= 0),
    total_exp BIGINT NOT NULL DEFAULT 0 CHECK (total_exp >= 0),
    week_exp BIGINT NOT NULL DEFAULT 0 CHECK (week_exp >= 0),
    is_paid BOOLEAN NOT NULL DEFAULT FALSE,
    claimed_free_json TEXT NOT NULL DEFAULT '[]',
    claimed_paid_json TEXT NOT NULL DEFAULT '[]',
    claimed_quests_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, bp_id)
);

CREATE TABLE IF NOT EXISTS player_activity_records (
    record_id INTEGER PRIMARY KEY AUTOINCREMENT,
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    activity_id BIGINT NOT NULL CHECK (activity_id > 0),
    record_index BIGINT NOT NULL DEFAULT 0,
    item_id BIGINT NOT NULL DEFAULT 0,
    item_num BIGINT NOT NULL DEFAULT 0,
    draw_time BIGINT NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_player_activity_records_player_act
    ON player_activity_records (player_id, activity_id, record_id DESC);

CREATE TABLE IF NOT EXISTS player_explore_dispatches (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    is_activity BOOLEAN NOT NULL DEFAULT FALSE,
    explore_id BIGINT NOT NULL CHECK (explore_id > 0),
    times BIGINT NOT NULL DEFAULT 0,
    start_time BIGINT NOT NULL DEFAULT 0,
    is_quick_finish BOOLEAN NOT NULL DEFAULT FALSE,
    collect_items_json TEXT NOT NULL DEFAULT '[]',
    collect_reward BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, is_activity, explore_id)
);

CREATE TABLE IF NOT EXISTS player_intervals (
    player_id INTEGER PRIMARY KEY REFERENCES players (player_id) ON DELETE CASCADE,
    interval_id BIGINT NOT NULL DEFAULT 0,
    explore_id BIGINT NOT NULL DEFAULT 0,
    start_time BIGINT NOT NULL DEFAULT 0,
    end_time BIGINT NOT NULL DEFAULT 0,
    is_start BOOLEAN NOT NULL DEFAULT FALSE,
    state_json TEXT NOT NULL DEFAULT '{}'
);

CREATE TABLE IF NOT EXISTS player_pets (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    pet_instance_id BIGINT NOT NULL CHECK (pet_instance_id > 0),
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    name TEXT NOT NULL DEFAULT '',
    level BIGINT NOT NULL DEFAULT 1,
    nature_id BIGINT NOT NULL DEFAULT 0,
    special_color BOOLEAN NOT NULL DEFAULT FALSE,
    integrity_id BIGINT NOT NULL DEFAULT 0,
    integrity_json TEXT NOT NULL DEFAULT '[]',
    star BIGINT NOT NULL DEFAULT 1,
    catch_scene_id BIGINT NOT NULL DEFAULT 0,
    catch_area_id BIGINT NOT NULL DEFAULT 0,
    catch_time BIGINT NOT NULL DEFAULT 0,
    size BIGINT NOT NULL DEFAULT 100,
    weight BIGINT NOT NULL DEFAULT 100,
    badge_id BIGINT NOT NULL DEFAULT 0,
    badge_ids_json TEXT NOT NULL DEFAULT '[]',
    is_active BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, pet_instance_id)
);

-- Idempotent backfills from canonical_retained_sections (only when state = 'known').
INSERT INTO player_life_professions (player_id, life_type, level, proficiency)
SELECT crs.player_id,
       CAST(p.key AS INTEGER),
       MAX(COALESCE(json_extract(p.value, '$.lifeBaseInfo.level'), 1), 1),
       MAX(COALESCE(json_extract(p.value, '$.lifeBaseInfo.proficiencyValue'), 0), 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.professions') = 'object'
         THEN json_extract(crs.body_json, '$.professions')
         ELSE '{}'
     END) AS p
WHERE crs.section = 'm1_boot_v1_2.life_professions'
  AND CAST(p.key AS INTEGER) BETWEEN 1 AND 6
  AND json_type(p.value, '$.lifeBaseInfo') = 'object'
ON CONFLICT (player_id, life_type) DO NOTHING;

INSERT INTO player_life_skills (player_id, life_type, skill_id, level, start_study_time)
SELECT crs.player_id,
       CAST(p.key AS INTEGER),
       json_extract(s.value, '$.skillId'),
       COALESCE(json_extract(s.value, '$.lv'), 0),
       COALESCE(json_extract(s.value, '$.startStudyTime'), 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.professions') = 'object'
         THEN json_extract(crs.body_json, '$.professions')
         ELSE '{}'
     END) AS p,
     json_each(CASE
         WHEN json_type(p.value, '$.lifeSkill.lifeSkillInfo') = 'array'
         THEN json_extract(p.value, '$.lifeSkill.lifeSkillInfo')
         ELSE '[]'
     END) AS s
WHERE crs.section = 'm1_boot_v1_2.life_professions'
  AND CAST(p.key AS INTEGER) BETWEEN 1 AND 6
  AND json_type(s.value, '$.skillId') = 'integer'
  AND json_extract(s.value, '$.skillId') > 0
ON CONFLICT (player_id, life_type, skill_id) DO NOTHING;

INSERT INTO player_life_achieves (player_id, life_type, achieve_id, count, rewarded)
SELECT crs.player_id,
       CAST(p.key AS INTEGER),
       json_extract(a.value, '$.achieveId'),
       MAX(COALESCE(json_extract(a.value, '$.count'), 0), 0),
       EXISTS (
           SELECT 1
           FROM json_each(CASE
               WHEN json_type(p.value, '$.lifeAchieve.rewardedLifeAchieveIdLst') = 'array'
               THEN json_extract(p.value, '$.lifeAchieve.rewardedLifeAchieveIdLst')
               ELSE '[]'
           END) AS r
           WHERE r.value = json_extract(a.value, '$.achieveId')
       )
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.professions') = 'object'
         THEN json_extract(crs.body_json, '$.professions')
         ELSE '{}'
     END) AS p,
     json_each(CASE
         WHEN json_type(p.value, '$.lifeAchieve.lifeAchieve') = 'array'
         THEN json_extract(p.value, '$.lifeAchieve.lifeAchieve')
         ELSE '[]'
     END) AS a
WHERE crs.section = 'm1_boot_v1_2.life_professions'
  AND CAST(p.key AS INTEGER) BETWEEN 1 AND 6
  AND json_type(a.value, '$.achieveId') = 'integer'
  AND json_extract(a.value, '$.achieveId') > 0
ON CONFLICT (player_id, life_type, achieve_id) DO NOTHING;

INSERT INTO player_explore_dispatches (
    player_id, is_activity, explore_id, times, start_time, is_quick_finish, collect_items_json, collect_reward
)
SELECT crs.player_id,
       FALSE,
       json_extract(e.value, '$.exploreId'),
       COALESCE(json_extract(e.value, '$.times'), 0),
       COALESCE(json_extract(e.value, '$.startTime'), 0),
       COALESCE(json_extract(e.value, '$.isQuickFinish') = 1, 0),
       COALESCE(json_extract(e.value, '$.collectItemId'), '[]'),
       COALESCE(json_extract(e.value, '$.collectReward') = 1, 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.explore') = 'array'
         THEN json_extract(crs.body_json, '$.explore')
         ELSE '[]'
     END) AS e
WHERE crs.section = 'm1_boot_v1_2.explore_dispatch'
  AND json_type(e.value, '$.exploreId') = 'integer'
  AND json_extract(e.value, '$.exploreId') > 0
ON CONFLICT (player_id, is_activity, explore_id) DO NOTHING;

INSERT INTO player_explore_dispatches (
    player_id, is_activity, explore_id, times, start_time, is_quick_finish, collect_items_json, collect_reward
)
SELECT crs.player_id,
       TRUE,
       json_extract(e.value, '$.exploreId'),
       COALESCE(json_extract(e.value, '$.times'), 0),
       COALESCE(json_extract(e.value, '$.startTime'), 0),
       COALESCE(json_extract(e.value, '$.isQuickFinish') = 1, 0),
       COALESCE(json_extract(e.value, '$.collectItemId'), '[]'),
       COALESCE(json_extract(e.value, '$.collectReward') = 1, 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.activityExplore') = 'array'
         THEN json_extract(crs.body_json, '$.activityExplore')
         ELSE '[]'
     END) AS e
WHERE crs.section = 'm1_boot_v1_2.explore_dispatch'
  AND json_type(e.value, '$.exploreId') = 'integer'
  AND json_extract(e.value, '$.exploreId') > 0
ON CONFLICT (player_id, is_activity, explore_id) DO NOTHING;

INSERT INTO player_intervals (
    player_id, interval_id, explore_id, start_time, end_time, is_start, state_json
)
SELECT crs.player_id,
       COALESCE(json_extract(crs.body_json, '$.interval_id'), 0),
       COALESCE(json_extract(crs.body_json, '$.interval.exploreId'), 0),
       COALESCE(json_extract(crs.body_json, '$.interval.startTime'), 0),
       COALESCE(json_extract(crs.body_json, '$.end_time'), 0),
       1,
       COALESCE(json_extract(crs.body_json, '$.interval'), '{}')
FROM canonical_retained_sections crs
WHERE crs.section = 'm1_boot_v1_2.self_interval'
  AND json_valid(crs.body_json)
  AND json_extract(crs.body_json, '$.state') = 'known'
  AND json_extract(crs.body_json, '$.is_start') = 1
ON CONFLICT (player_id) DO NOTHING;
