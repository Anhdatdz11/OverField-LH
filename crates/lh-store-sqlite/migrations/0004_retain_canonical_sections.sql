-- Retain versioned source sections whose normalized tables are reserved for M2/M3.
CREATE TABLE canonical_retained_sections (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    section TEXT NOT NULL,
    body_json TEXT NOT NULL,
    PRIMARY KEY (player_id, section)
);
