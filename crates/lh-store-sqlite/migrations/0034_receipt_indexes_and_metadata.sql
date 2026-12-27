-- C06: Additive metadata and indexes for safe receipt inspection & growth control.
-- Existing rows keep NULL recorded_at_utc; no historical records are deleted.
ALTER TABLE applied_commands ADD COLUMN recorded_at_utc TEXT;

CREATE INDEX IF NOT EXISTS idx_applied_commands_command
    ON applied_commands(command);

CREATE INDEX IF NOT EXISTS idx_applied_commands_player_hand
    ON applied_commands(player_id, garden_hand_id)
    WHERE garden_hand_id IS NOT NULL;
