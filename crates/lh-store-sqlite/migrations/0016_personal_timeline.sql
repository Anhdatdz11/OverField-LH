-- A saved high-water mark prevents a backward host clock from reopening settled periods.
CREATE TABLE player_timeline (
    player_id INTEGER PRIMARY KEY REFERENCES players(player_id) ON DELETE CASCADE,
    observed_ms INTEGER NOT NULL CHECK (observed_ms > 0)
);
