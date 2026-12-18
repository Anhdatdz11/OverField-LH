-- The old per-scene total has no gather type. Keep it intact and start typed quotas separately.
CREATE TABLE player_scene_gather_type_limits (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    scene_id BIGINT NOT NULL CHECK (scene_id > 0),
    gather_type INTEGER NOT NULL CHECK (gather_type BETWEEN 0 AND 5),
    reset_day BIGINT NOT NULL,
    used_count BIGINT NOT NULL CHECK (used_count >= 0),
    last_recover_at BIGINT NOT NULL,
    PRIMARY KEY (player_id, scene_id, gather_type)
);
