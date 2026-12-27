-- Batch 5 additive tables: Exploration, Moons, Archaeology (kept distinct from TreasureBoxes per D1), Ability Badges & Bless Trees.
-- Strictly additive: zero modifications to 0003-0009 or canonical_retained_sections.

CREATE TABLE IF NOT EXISTS player_areas (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    area_id BIGINT NOT NULL CHECK (area_id > 0),
    state INTEGER NOT NULL DEFAULT 0,
    level BIGINT NOT NULL DEFAULT 1,
    PRIMARY KEY (player_id, area_id)
);

CREATE TABLE IF NOT EXISTS player_collections (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    collection_type BIGINT NOT NULL DEFAULT 0,
    item_id BIGINT NOT NULL CHECK (item_id > 0),
    rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, item_id)
);

CREATE TABLE IF NOT EXISTS player_treasure_boxes (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    loc_type INTEGER NOT NULL DEFAULT 0,
    box_type INTEGER NOT NULL DEFAULT 0,
    box_index BIGINT NOT NULL CHECK (box_index > 0),
    opened BOOLEAN NOT NULL DEFAULT FALSE,
    picked_mask BIGINT NOT NULL DEFAULT 0,
    next_refresh_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, loc_type, box_type, box_index)
);

CREATE TABLE IF NOT EXISTS player_riddles_and_challenges (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('challenge', 'riddle')),
    entry_id BIGINT NOT NULL CHECK (entry_id > 0),
    state INTEGER NOT NULL DEFAULT 0,
    use_time BIGINT NOT NULL DEFAULT 0,
    star BIGINT NOT NULL DEFAULT 0,
    is_win BOOLEAN NOT NULL DEFAULT FALSE,
    updated_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, kind, entry_id)
);

CREATE TABLE IF NOT EXISTS player_gather_limits (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    scope_kind TEXT NOT NULL CHECK (scope_kind IN ('group', 'scene')),
    scope_id BIGINT NOT NULL CHECK (scope_id > 0),
    reset_day BIGINT NOT NULL DEFAULT 0,
    used_count BIGINT NOT NULL DEFAULT 0,
    last_recover_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, scope_kind, scope_id)
);

CREATE TABLE IF NOT EXISTS player_moons_and_voice_regions (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK (kind IN ('moon', 'emotion_moon', 'moon_spot', 'voice_region')),
    entry_id BIGINT NOT NULL CHECK (entry_id > 0),
    scene_id BIGINT NOT NULL DEFAULT 0,
    interacted BOOLEAN NOT NULL DEFAULT FALSE,
    data_json TEXT NOT NULL DEFAULT '{}',
    PRIMARY KEY (player_id, kind, entry_id)
);

CREATE TABLE IF NOT EXISTS player_treasure_illustrations (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    archaeology_type INTEGER NOT NULL DEFAULT 0,
    kind TEXT NOT NULL CHECK (kind IN ('book', 'treasure', 'utensil', 'shovel', 'achieve')),
    entry_id BIGINT NOT NULL CHECK (entry_id > 0),
    PRIMARY KEY (player_id, archaeology_type, kind, entry_id)
);

CREATE TABLE IF NOT EXISTS player_ability_badge_pages (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    page_id BIGINT NOT NULL CHECK (page_id > 0),
    is_rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    active_box_ids_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, page_id)
);

CREATE TABLE IF NOT EXISTS player_ability_badge_achieves (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    achieve_id BIGINT NOT NULL CHECK (achieve_id > 0),
    rewarded BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, achieve_id)
);

CREATE TABLE IF NOT EXISTS player_scene_process (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    scene_id BIGINT NOT NULL CHECK (scene_id > 0),
    process BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, scene_id)
);

CREATE TABLE IF NOT EXISTS player_bless_trees (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    def_id BIGINT NOT NULL CHECK (def_id > 0),
    tree_id BIGINT NOT NULL CHECK (tree_id > 0),
    PRIMARY KEY (player_id, def_id, tree_id)
);

-- Idempotent backfills from canonical_retained_sections (only when state = 'known').
INSERT INTO player_ability_badge_pages (player_id, page_id, is_rewarded, active_box_ids_json)
SELECT crs.player_id,
       json_extract(p.value, '$.page'),
       COALESCE(json_extract(p.value, '$.isReward') = 1, 0),
       COALESCE(json_extract(p.value, '$.activeBoxIds'), '[]')
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.abilityBadgePages') = 'array'
         THEN json_extract(crs.body_json, '$.abilityBadgePages')
         ELSE '[]'
     END) AS p
WHERE crs.section = 'm1_boot_v1_2.ability_badges'
  AND json_type(p.value, '$.page') = 'integer'
  AND json_extract(p.value, '$.page') > 0
ON CONFLICT (player_id, page_id) DO NOTHING;

INSERT INTO player_ability_badge_achieves (player_id, achieve_id, rewarded)
SELECT crs.player_id, r.value, 1
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.abilityBadgeRewardAchieveIds') = 'array'
         THEN json_extract(crs.body_json, '$.abilityBadgeRewardAchieveIds')
         ELSE '[]'
     END) AS r
WHERE crs.section = 'm1_boot_v1_2.ability_badges'
  AND r.type = 'integer'
  AND r.value > 0
ON CONFLICT (player_id, achieve_id) DO NOTHING;

INSERT INTO player_treasure_illustrations (player_id, archaeology_type, kind, entry_id)
SELECT crs.player_id, 0, 'book', b.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.book_reward') = 'array'
         THEN json_extract(crs.body_json, '$.book_reward')
         ELSE '[]'
     END) AS b
WHERE crs.section = 'm1_boot_v1_2.treasure_illustration'
  AND b.type = 'integer' AND b.value > 0
ON CONFLICT (player_id, archaeology_type, kind, entry_id) DO NOTHING;

INSERT INTO player_treasure_illustrations (player_id, archaeology_type, kind, entry_id)
SELECT crs.player_id, 1, 'treasure', t.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.treasure_reward') = 'array'
         THEN json_extract(crs.body_json, '$.treasure_reward')
         ELSE '[]'
     END) AS t
WHERE crs.section = 'm1_boot_v1_2.treasure_illustration'
  AND t.type = 'integer' AND t.value > 0
ON CONFLICT (player_id, archaeology_type, kind, entry_id) DO NOTHING;

INSERT INTO player_treasure_illustrations (player_id, archaeology_type, kind, entry_id)
SELECT crs.player_id, 2, 'utensil', u.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.utensil_reward') = 'array'
         THEN json_extract(crs.body_json, '$.utensil_reward')
         ELSE '[]'
     END) AS u
WHERE crs.section = 'm1_boot_v1_2.treasure_illustration'
  AND u.type = 'integer' AND u.value > 0
ON CONFLICT (player_id, archaeology_type, kind, entry_id) DO NOTHING;

INSERT INTO player_treasure_illustrations (player_id, archaeology_type, kind, entry_id)
SELECT crs.player_id, 4, 'shovel', s.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.shovel_reward') = 'array'
         THEN json_extract(crs.body_json, '$.shovel_reward')
         ELSE '[]'
     END) AS s
WHERE crs.section = 'm1_boot_v1_2.treasure_illustration'
  AND s.type = 'integer' AND s.value > 0
ON CONFLICT (player_id, archaeology_type, kind, entry_id) DO NOTHING;

INSERT INTO player_treasure_illustrations (player_id, archaeology_type, kind, entry_id)
SELECT crs.player_id,
       COALESCE(json_extract(grp.value, '$.achieve_type'), 0),
       'achieve',
       rew.value
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.achieves') = 'array'
         THEN json_extract(crs.body_json, '$.achieves')
         ELSE '[]'
     END) AS grp,
     json_each(CASE
         WHEN json_type(grp.value, '$.rewarded_treasure_achieve_id_lst') = 'array'
         THEN json_extract(grp.value, '$.rewarded_treasure_achieve_id_lst')
         ELSE '[]'
     END) AS rew
WHERE crs.section = 'm1_boot_v1_2.treasure_illustration'
  AND rew.type = 'integer' AND rew.value > 0
ON CONFLICT (player_id, archaeology_type, kind, entry_id) DO NOTHING;

INSERT INTO player_scene_process (player_id, scene_id, process)
SELECT crs.player_id,
       json_extract(entry.value, '$.sceneId'),
       COALESCE(json_extract(entry.value, '$.process'), 0)
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.sceneProcessList') = 'array'
         THEN json_extract(crs.body_json, '$.sceneProcessList')
         ELSE '[]'
     END) AS entry
WHERE crs.section = 'm1_boot_v1_2.scene_process'
  AND json_type(entry.value, '$.sceneId') = 'integer'
  AND json_extract(entry.value, '$.sceneId') > 0
ON CONFLICT (player_id, scene_id) DO NOTHING;
