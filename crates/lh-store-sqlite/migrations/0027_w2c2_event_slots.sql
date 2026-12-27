CREATE TABLE IF NOT EXISTS event_slots (
    player_id BIGINT NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    scope BIGINT NOT NULL CHECK (scope > 0),
    slot INTEGER NOT NULL CHECK (slot >= 0),
    generation BIGINT NOT NULL DEFAULT 1 CHECK (generation >= 1),
    quest_id BIGINT NOT NULL CHECK (quest_id > 0),
    period BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, scope, slot),
    UNIQUE (player_id, quest_id)
);
