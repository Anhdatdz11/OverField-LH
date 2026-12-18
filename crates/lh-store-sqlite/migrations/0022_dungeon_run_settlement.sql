-- Existing rows lack a generation. A new run must be started before settling.
ALTER TABLE player_active_dungeon ADD COLUMN run_id TEXT;
ALTER TABLE player_active_dungeon ADD COLUMN chest_fee_paid INTEGER NOT NULL DEFAULT 0 CHECK(chest_fee_paid IN (0,1));
ALTER TABLE player_treasure_boxes ADD COLUMN run_id TEXT;
ALTER TABLE settlement_action_receipts ADD COLUMN run_id TEXT;

-- A pickup index is relative to the preview the session received.
CREATE TABLE dungeon_chest_views (
    player_id BIGINT NOT NULL REFERENCES players(player_id),
    session_key TEXT NOT NULL,
    run_id TEXT NOT NULL,
    box_index BIGINT NOT NULL,
    remaining_count BIGINT NOT NULL CHECK(remaining_count >= 0),
    PRIMARY KEY(player_id, session_key, run_id, box_index)
);
