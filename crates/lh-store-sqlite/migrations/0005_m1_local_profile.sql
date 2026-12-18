-- Keep the pinned owner identity independent of the mutable UI nickname.
ALTER TABLE players ADD COLUMN nickname TEXT;
ALTER TABLE players ADD COLUMN tags BIGINT NOT NULL DEFAULT 0 CHECK (tags IN (0, 4));

UPDATE players SET channel_id = player_label, channel_label = player_label WHERE scene_id = 9999;
DELETE FROM player_unlock_functions WHERE function_id NOT BETWEEN 100000000 AND 101000005;
