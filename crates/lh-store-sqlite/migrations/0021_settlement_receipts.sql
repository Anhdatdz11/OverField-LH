CREATE TABLE settlement_action_receipts (
    player_id BIGINT NOT NULL,
    request_key TEXT NOT NULL,
    outcome_version INT NOT NULL CHECK (outcome_version > 0),
    outcome BLOB NOT NULL,
    PRIMARY KEY (player_id, request_key),
    FOREIGN KEY (player_id, request_key) REFERENCES applied_commands (player_id, request_key)
);
