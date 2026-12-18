ALTER TABLE player_gacha_pity RENAME TO legacy_gacha_pity_v22;

CREATE TABLE player_gacha_pity (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    pity_key INTEGER NOT NULL CHECK (pity_key > 0),
    pity_count INTEGER NOT NULL CHECK (pity_count >= 0),
    sr_pity_count INTEGER NOT NULL CHECK (sr_pity_count >= 0),
    big_guarantee_active BOOLEAN NOT NULL,
    PRIMARY KEY (player_id, pity_key)
);

CREATE TABLE player_banner_state (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    gacha_id INTEGER NOT NULL CHECK (gacha_id > 0),
    gacha_times INTEGER NOT NULL CHECK (gacha_times >= 0),
    has_full_pick BOOLEAN NOT NULL,
    optional_up_item INTEGER NOT NULL,
    optional_value INTEGER NOT NULL CHECK (optional_value >= 0),
    choose_pool_id INTEGER NOT NULL,
    is_free BOOLEAN NOT NULL,
    PRIMARY KEY (player_id, gacha_id)
);

CREATE TABLE import_section_receipts (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    section TEXT NOT NULL,
    mapping_version INTEGER NOT NULL,
    history_rows INTEGER NOT NULL CHECK (history_rows >= 0),
    boot_rows INTEGER NOT NULL CHECK (boot_rows >= 0),
    legacy_rows INTEGER NOT NULL CHECK (legacy_rows >= 0),
    applied INTEGER NOT NULL CHECK (applied >= 0),
    already_equal INTEGER NOT NULL CHECK (already_equal >= 0),
    superseded INTEGER NOT NULL DEFAULT 0 CHECK (superseded >= 0),
    unresolved INTEGER NOT NULL DEFAULT 0 CHECK (unresolved = 0),
    source_sha256 TEXT NOT NULL,
    catalog_sha256 TEXT NOT NULL,
    normalized_sha256 TEXT NOT NULL,
    CHECK (history_rows + boot_rows + legacy_rows = applied + already_equal + superseded + unresolved),
    PRIMARY KEY (player_id, section, mapping_version)
);
