-- Logical Schema v3. Preserve the retained source rows and earlier migrations.
CREATE TABLE player_archive_kv (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    key TEXT NOT NULL CHECK (length(CAST(key AS BLOB)) BETWEEN 1 AND 128),
    value TEXT NOT NULL CHECK (length(CAST(value AS BLOB)) <= 16384),
    updated_utc TEXT,
    PRIMARY KEY (player_id, key)
);

CREATE TABLE player_scene_states (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    scene_id BIGINT NOT NULL CHECK (scene_id > 0),
    pos_x REAL,
    pos_y REAL,
    pos_z REAL,
    rot_y REAL,
    weather_id BIGINT,
    recorder_wire BLOB CHECK (length(recorder_wire) <= 49152),
    PRIMARY KEY (player_id, scene_id),
    CHECK ((pos_x IS NULL AND pos_y IS NULL AND pos_z IS NULL)
        OR (pos_x IS NOT NULL AND pos_y IS NOT NULL AND pos_z IS NOT NULL))
);

CREATE TABLE player_unlocked_actions (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    action_id BIGINT NOT NULL CHECK (action_id > 0),
    PRIMARY KEY (player_id, action_id)
);

CREATE TABLE garden_character_seats (
    player_id BIGINT NOT NULL,
    character_id BIGINT NOT NULL,
    furniture_id BIGINT NOT NULL,
    seat_id INTEGER NOT NULL CHECK (seat_id >= 0),
    PRIMARY KEY (player_id, character_id),
    UNIQUE (player_id, furniture_id, seat_id),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id),
    FOREIGN KEY (player_id, furniture_id) REFERENCES garden_placed_furniture (player_id, furniture_instance_id) ON DELETE CASCADE
);

WITH retained AS (
    SELECT player_id, CASE WHEN json_valid(body_json) THEN body_json ELSE 'null' END AS body
    FROM canonical_retained_sections
    WHERE section = 'legacy_v2_deferred.table.player_kv'
), rows AS (
    SELECT player_id, CASE WHEN entry.type = 'object' THEN entry.value ELSE '{}' END AS row
    FROM retained, json_each(CASE
        WHEN json_type(body) = 'array' THEN body
        WHEN json_type(body, '$.rows') = 'array' THEN json_extract(body, '$.rows')
        ELSE '[]' END) AS entry
), valid AS (
    SELECT player_id, json_extract(row, '$.key') AS key, json_extract(row, '$.value') AS value,
           CASE WHEN json_type(row, '$.updated_utc') = 'text'
                THEN json_extract(row, '$.updated_utc') END AS updated_utc
    FROM rows
    WHERE json_extract(row, '$.ns') = 'archive'
      AND json_type(row, '$.key') = 'text'
      AND length(CAST(json_extract(row, '$.key') AS BLOB)) BETWEEN 1 AND 128
      AND json_type(row, '$.value') = 'text'
      AND length(CAST(json_extract(row, '$.value') AS BLOB)) <= 16384
)
INSERT INTO player_archive_kv (player_id, key, value, updated_utc)
SELECT player_id, key, MIN(value), MAX(updated_utc)
FROM valid
GROUP BY player_id, key
HAVING COUNT(DISTINCT value) = 1
ON CONFLICT (player_id, key) DO NOTHING;
