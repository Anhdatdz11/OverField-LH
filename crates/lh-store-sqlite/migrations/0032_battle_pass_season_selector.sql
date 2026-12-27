-- W4.6: Per-player BattlePass 20-season selector and rotation state.

CREATE TABLE IF NOT EXISTS player_battle_pass_selector (
    player_id INTEGER PRIMARY KEY REFERENCES players(player_id) ON DELETE CASCADE,
    selected_bp_id INTEGER,
    rotation_mode TEXT NOT NULL DEFAULT 'default',
    anchor_ym INTEGER NOT NULL DEFAULT 0,
    revision INTEGER NOT NULL DEFAULT 1,
    updated_at INTEGER NOT NULL DEFAULT 0
);
