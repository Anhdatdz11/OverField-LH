-- Logical Schema v3 additive migration 0009 (Batch 3 Part 1: Fashion Dye & Player Appearance).
-- Gacha tables belong to Batch 6 and are intentionally omitted here.

CREATE TABLE IF NOT EXISTS player_fashion_dye_schemes (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    outfit_id BIGINT NOT NULL CHECK (outfit_id > 0),
    scheme_index BIGINT NOT NULL CHECK (scheme_index >= 0),
    is_unlocked BOOLEAN NOT NULL DEFAULT TRUE,
    colors_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, outfit_id, scheme_index)
);

CREATE TABLE IF NOT EXISTS player_unsaved_dye_scheme (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    has_unsaved BOOLEAN NOT NULL DEFAULT FALSE,
    outfit_id BIGINT NOT NULL DEFAULT 0,
    scheme_index BIGINT NOT NULL DEFAULT 0 CHECK (scheme_index >= 0),
    pos BIGINT NOT NULL DEFAULT 0,
    red BIGINT NOT NULL DEFAULT 0 CHECK (red BETWEEN 0 AND 255),
    green BIGINT NOT NULL DEFAULT 0 CHECK (green BETWEEN 0 AND 255),
    blue BIGINT NOT NULL DEFAULT 0 CHECK (blue BETWEEN 0 AND 255),
    dye_item_id BIGINT NOT NULL DEFAULT 0,
    selected_colorant_id BIGINT NOT NULL DEFAULT 0,
    total_guarantee_dye_num BIGINT NOT NULL DEFAULT 0 CHECK (total_guarantee_dye_num >= 0)
);

CREATE TABLE IF NOT EXISTS player_appearance_extras (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    pendant_id BIGINT NOT NULL DEFAULT 0
);
