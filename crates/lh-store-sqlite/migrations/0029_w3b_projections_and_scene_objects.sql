-- W3B (F25): One-time backfill of explore_collection_flags from canonical_dmp_v3.exploration_moons
-- and normalization of legacy second-scale Explore/Interval timestamps to Unix milliseconds.
INSERT INTO player_explore_dispatches (
    player_id,
    is_activity,
    explore_id,
    times,
    start_time,
    is_quick_finish,
    collect_items_json,
    collect_reward
)
SELECT crs.player_id,
       FALSE,
       json_extract(e.value, '$.explore_id'),
       0,
       0,
       FALSE,
       COALESCE(json_extract(e.value, '$.collected_items'), '[]'),
       CASE WHEN COALESCE(json_extract(e.value, '$.perfect_reward_status'), 0) = 2 THEN 1 ELSE 0 END
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_type(crs.body_json, '$.explore_collection_flags') = 'array'
         THEN json_extract(crs.body_json, '$.explore_collection_flags')
         ELSE '[]'
     END) AS e
WHERE crs.section = 'canonical_dmp_v3.exploration_moons'
  AND json_type(e.value, '$.explore_id') = 'integer'
  AND json_extract(e.value, '$.explore_id') > 0
ON CONFLICT (player_id, is_activity, explore_id) DO UPDATE SET
    collect_items_json = CASE
        WHEN player_explore_dispatches.collect_items_json = '[]'
        THEN excluded.collect_items_json
        ELSE player_explore_dispatches.collect_items_json
    END,
    collect_reward = CASE
        WHEN player_explore_dispatches.collect_reward != 0 OR excluded.collect_reward != 0
        THEN 1
        ELSE 0
    END;

UPDATE player_explore_dispatches
SET start_time = start_time * 1000
WHERE start_time > 0 AND start_time < 100000000000;

UPDATE player_intervals
SET start_time = CASE WHEN start_time > 0 AND start_time < 100000000000 THEN start_time * 1000 ELSE start_time END,
    end_time = CASE WHEN end_time > 0 AND end_time < 100000000000 THEN end_time * 1000 ELSE end_time END
WHERE (start_time > 0 AND start_time < 100000000000)
   OR (end_time > 0 AND end_time < 100000000000);

-- W3B (F28): Channel-scoped CampFires with coordinate decimal scale and dedicated MoonSpot storage.
ALTER TABLE player_campfires ADD COLUMN channel_id BIGINT NOT NULL DEFAULT 0;
ALTER TABLE player_campfires ADD COLUMN pos_dp INTEGER NOT NULL DEFAULT 0;
ALTER TABLE player_campfires ADD COLUMN rot_dp INTEGER NOT NULL DEFAULT 0;
ALTER TABLE player_campfires ADD COLUMN expire_time BIGINT NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS player_moon_spots (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    scene_id BIGINT NOT NULL CHECK (scene_id > 0),
    channel_id BIGINT NOT NULL DEFAULT 0,
    spot_id BIGINT NOT NULL CHECK (spot_id > 0),
    instance_id BIGINT NOT NULL CHECK (instance_id > 0),
    pos_x INTEGER NOT NULL DEFAULT 0,
    pos_y INTEGER NOT NULL DEFAULT 0,
    pos_z INTEGER NOT NULL DEFAULT 0,
    pos_dp INTEGER NOT NULL DEFAULT 2,
    rot_x INTEGER NOT NULL DEFAULT 0,
    rot_y INTEGER NOT NULL DEFAULT 0,
    rot_z INTEGER NOT NULL DEFAULT 0,
    rot_dp INTEGER NOT NULL DEFAULT 2,
    create_time BIGINT NOT NULL DEFAULT 0,
    expire_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, scene_id, channel_id, instance_id)
);

CREATE INDEX IF NOT EXISTS idx_player_moon_spots_room
    ON player_moon_spots (scene_id, channel_id);

INSERT INTO player_moon_spots (
    player_id,
    scene_id,
    channel_id,
    spot_id,
    instance_id,
    create_time,
    expire_time
)
SELECT m.player_id,
       CASE WHEN m.scene_id > 0 THEN m.scene_id ELSE 1001 END,
       CASE WHEN m.scene_id = 9999 THEN p.player_label ELSE m.scene_id END,
       m.entry_id,
       MAX(COALESCE(CAST(json_extract(m.data_json, '$.instance_id') AS INTEGER), m.entry_id), 1),
       COALESCE(CAST(json_extract(m.data_json, '$.create_time') AS INTEGER), 0),
       CASE
           WHEN COALESCE(CAST(json_extract(m.data_json, '$.create_time') AS INTEGER), 0) > 0
           THEN COALESCE(CAST(json_extract(m.data_json, '$.create_time') AS INTEGER), 0) + 1209600
           ELSE 0
       END
FROM player_moons_and_voice_regions m
JOIN players p ON p.player_id = m.player_id
WHERE m.kind = 'moon_spot'
  AND m.entry_id > 0
ON CONFLICT (player_id, scene_id, channel_id, instance_id) DO NOTHING;

-- W3B (F45): Support negative int64 static scene chair IDs in garden_character_seats
-- while preserving cascade cleanup when placed garden furniture is removed.
CREATE TABLE garden_character_seats_w3b (
    player_id BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    furniture_id BIGINT NOT NULL CHECK (furniture_id != 0),
    seat_id INTEGER NOT NULL CHECK (seat_id >= 0),
    PRIMARY KEY (player_id, character_id),
    UNIQUE (player_id, furniture_id, seat_id),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

INSERT INTO garden_character_seats_w3b (player_id, character_id, furniture_id, seat_id)
SELECT player_id, character_id, furniture_id, seat_id
FROM garden_character_seats
WHERE furniture_id != 0;

DROP TABLE garden_character_seats;
ALTER TABLE garden_character_seats_w3b RENAME TO garden_character_seats;

CREATE TRIGGER IF NOT EXISTS trg_garden_placed_furniture_delete_seats
AFTER DELETE ON garden_placed_furniture
BEGIN
    DELETE FROM garden_character_seats
    WHERE player_id = OLD.player_id AND furniture_id = OLD.furniture_instance_id;
END;
