ALTER TABLE player_riddles_and_challenges ADD COLUMN best_time_ms INTEGER;
ALTER TABLE player_riddles_and_challenges ADD COLUMN last_star INTEGER;
UPDATE player_riddles_and_challenges SET best_time_ms = use_time
 WHERE kind = 'challenge' AND state = 1 AND use_time > 0;

ALTER TABLE player_treasure_boxes ADD COLUMN dynamic_json TEXT;

CREATE TABLE player_floor_drops (
    drop_index INTEGER PRIMARY KEY AUTOINCREMENT,
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    run_id TEXT NOT NULL,
    monster_index INTEGER NOT NULL,
    monster_id INTEGER NOT NULL,
    slots_json TEXT NOT NULL,
    UNIQUE(player_id, run_id, monster_index)
);

CREATE TABLE player_gameplay_reward_attempts (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    scene_id INTEGER NOT NULL,
    channel_id INTEGER NOT NULL,
    reward_id INTEGER NOT NULL,
    attempt_id TEXT NOT NULL,
    source_kind TEXT NOT NULL,
    source_id INTEGER NOT NULL CHECK(source_id > 0),
    pool_id INTEGER NOT NULL CHECK(pool_id > 0),
    quantity INTEGER NOT NULL CHECK(quantity > 0),
    consumed INTEGER NOT NULL DEFAULT 0 CHECK(consumed IN (0, 1)),
    PRIMARY KEY(player_id, scene_id, channel_id, reward_id),
    UNIQUE(player_id, attempt_id)
);
