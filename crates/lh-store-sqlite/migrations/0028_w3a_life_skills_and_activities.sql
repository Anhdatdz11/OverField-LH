-- W3A (F38): separate effective skill level from in-progress study target and completion timestamp.
ALTER TABLE player_life_skills ADD COLUMN studying_level INTEGER NOT NULL DEFAULT 0;
ALTER TABLE player_life_skills ADD COLUMN study_finish_time INTEGER NOT NULL DEFAULT 0;

-- W3A (F23): durable excavation cooldown tracking per shovel tool.
CREATE TABLE IF NOT EXISTS player_treasure_dig_cooldowns (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    shovel_id INTEGER NOT NULL,
    last_dig_time INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, shovel_id)
);
