CREATE TABLE player_onboarding (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id) ON DELETE CASCADE,
    origin TEXT NOT NULL,
    flow_version INTEGER NOT NULL DEFAULT 1,
    phase TEXT NOT NULL,
    last_checkpoint INTEGER NOT NULL DEFAULT 0,
    updated_utc TEXT NOT NULL
);

CREATE TABLE player_onboarding_effects (
    player_id BIGINT NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    flow_version INTEGER NOT NULL DEFAULT 1,
    effect_key TEXT NOT NULL,
    receipt_json TEXT NOT NULL DEFAULT '{}',
    applied_utc TEXT NOT NULL,
    PRIMARY KEY (player_id, flow_version, effect_key)
);

CREATE TABLE player_rewarded_stories (
    player_id BIGINT NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    story_id BIGINT NOT NULL,
    rewarded_utc TEXT NOT NULL,
    PRIMARY KEY (player_id, story_id)
);
