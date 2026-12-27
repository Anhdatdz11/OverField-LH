CREATE TABLE save_metadata (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    schema_version INTEGER NOT NULL CHECK (schema_version = 3),
    catalog_manifest_sha256 TEXT NOT NULL CHECK (length(catalog_manifest_sha256) = 64),
    source_archive_id TEXT NOT NULL,
    created_utc TEXT NOT NULL,
    updated_utc TEXT NOT NULL
);

CREATE TABLE accounts (
    account_id BIGINT NOT NULL PRIMARY KEY,
    account_type BIGINT NOT NULL CHECK (account_type BETWEEN 0 AND 4294967295),
    sdk_uid TEXT NOT NULL,
    player_id BIGINT NOT NULL UNIQUE CHECK (player_id BETWEEN 0 AND 4294967295),
    player_label BIGINT NOT NULL UNIQUE,
    uid_tier INTEGER NOT NULL,
    owner_name TEXT,
    is_banned BOOLEAN NOT NULL DEFAULT FALSE,
    ban_end_time BIGINT NOT NULL DEFAULT 0,
    ban_reason TEXT NOT NULL DEFAULT '',
    created_utc TEXT NOT NULL,
    UNIQUE (account_type, sdk_uid),
    UNIQUE (player_id, player_label, uid_tier),
    CHECK (
        (uid_tier = 1 AND player_label = 8150155 AND owner_name IS NOT NULL AND owner_name = 'AnhDat')
        OR (uid_tier = 2 AND player_label BETWEEN 8150156 AND 8150199 AND owner_name IS NULL)
        OR (uid_tier = 3 AND player_label BETWEEN 1000000 AND 99999999
            AND player_label NOT BETWEEN 8150155 AND 8150199 AND owner_name IS NULL)
    )
);

CREATE TABLE players (
    player_id BIGINT NOT NULL PRIMARY KEY,
    player_label BIGINT NOT NULL UNIQUE,
    uid_tier INTEGER NOT NULL,
    player_name TEXT NOT NULL,
    level BIGINT NOT NULL DEFAULT 1,
    exp BIGINT NOT NULL DEFAULT 0,
    world_level_wire INTEGER NOT NULL CHECK (world_level_wire BETWEEN 0 AND 5),
    max_unlocked_world_level_wire INTEGER NOT NULL
        CHECK (max_unlocked_world_level_wire BETWEEN world_level_wire AND 5),
    sex INTEGER NOT NULL DEFAULT 0 CHECK (sex BETWEEN 0 AND 255),
    sign TEXT NOT NULL DEFAULT '',
    head_id BIGINT NOT NULL DEFAULT 0,
    phone_background_id BIGINT NOT NULL DEFAULT 0,
    phone_case_id BIGINT NOT NULL DEFAULT 0,
    birthday TEXT NOT NULL DEFAULT '',
    is_hide_birthday BOOLEAN NOT NULL DEFAULT FALSE,
    hide_value BIGINT NOT NULL DEFAULT 0,
    scene_id BIGINT NOT NULL,
    channel_id BIGINT NOT NULL DEFAULT 0,
    channel_label BIGINT NOT NULL DEFAULT 0,
    pos_x REAL NOT NULL DEFAULT 0, pos_y REAL NOT NULL DEFAULT 0, pos_z REAL NOT NULL DEFAULT 0,
    rot_y REAL NOT NULL DEFAULT 0,
    create_time_epoch BIGINT NOT NULL DEFAULT 0,
    last_login_utc TEXT NOT NULL,
    revision BIGINT NOT NULL DEFAULT 0 CHECK (revision >= 0),
    avatar_frame_id BIGINT,
    team_leader_badge_id BIGINT,
    display_character_id BIGINT,
    register_time_utc TEXT,
    CHECK ((uid_tier = 1 AND player_name = 'AnhDat') OR (uid_tier IN (2, 3) AND player_name <> 'AnhDat')),
    FOREIGN KEY (player_id, player_label, uid_tier) REFERENCES accounts (player_id, player_label, uid_tier)
);

CREATE TABLE player_characters (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    character_id BIGINT NOT NULL,
    level BIGINT NOT NULL DEFAULT 1, max_level BIGINT NOT NULL DEFAULT 1,
    exp BIGINT NOT NULL DEFAULT 0, star BIGINT NOT NULL DEFAULT 0,
    in_use_equipment_preset_idx BIGINT NOT NULL DEFAULT 0,
    in_use_outfit_preset_idx BIGINT NOT NULL DEFAULT 0,
    gather_weapon BIGINT NOT NULL DEFAULT 0, mp_game_weapon BIGINT NOT NULL DEFAULT 0,
    is_unlock_payment BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, character_id)
);

CREATE TABLE character_skills (
    player_id BIGINT NOT NULL, character_id BIGINT NOT NULL, skill_id BIGINT NOT NULL,
    level BIGINT NOT NULL CHECK (level >= 0),
    PRIMARY KEY (player_id, character_id, skill_id),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE character_outfit_presets (
    player_id BIGINT NOT NULL, character_id BIGINT NOT NULL,
    preset_index BIGINT NOT NULL CHECK (preset_index >= 0),
    hat BIGINT NOT NULL DEFAULT 0, hair BIGINT NOT NULL DEFAULT 0,
    clothes BIGINT NOT NULL DEFAULT 0, ornament BIGINT NOT NULL DEFAULT 0,
    hat_dye BIGINT NOT NULL DEFAULT 0, hair_dye BIGINT NOT NULL DEFAULT 0,
    clothes_dye BIGINT NOT NULL DEFAULT 0, ornament_dye BIGINT NOT NULL DEFAULT 0,
    hide_orn BOOLEAN NOT NULL DEFAULT FALSE, hide_braid BOOLEAN NOT NULL DEFAULT FALSE,
    pend_top BIGINT NOT NULL DEFAULT 0,
    pend_top_dye BIGINT NOT NULL DEFAULT 0,
    pend_chest BIGINT NOT NULL DEFAULT 0,
    pend_chest_dye BIGINT NOT NULL DEFAULT 0,
    pend_pelvis BIGINT NOT NULL DEFAULT 0,
    pend_pelvis_dye BIGINT NOT NULL DEFAULT 0,
    pend_up_face BIGINT NOT NULL DEFAULT 0,
    pend_up_face_dye BIGINT NOT NULL DEFAULT 0,
    pend_down_face BIGINT NOT NULL DEFAULT 0,
    pend_down_face_dye BIGINT NOT NULL DEFAULT 0,
    pend_left_hand BIGINT NOT NULL DEFAULT 0,
    pend_left_hand_dye BIGINT NOT NULL DEFAULT 0,
    pend_right_hand BIGINT NOT NULL DEFAULT 0,
    pend_right_hand_dye BIGINT NOT NULL DEFAULT 0,
    pend_left_foot BIGINT NOT NULL DEFAULT 0,
    pend_left_foot_dye BIGINT NOT NULL DEFAULT 0,
    pend_right_foot BIGINT NOT NULL DEFAULT 0,
    pend_right_foot_dye BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, character_id, preset_index),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE player_items_instanced (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    instance_id BIGINT NOT NULL,
    gear_category TEXT NOT NULL,
    config_id BIGINT NOT NULL,
    level BIGINT NOT NULL DEFAULT 1, rank BIGINT NOT NULL DEFAULT 0,
    locked BOOLEAN NOT NULL DEFAULT FALSE,
    equipped_character_id BIGINT,
    main_stats_json TEXT NOT NULL DEFAULT '{}',
    sub_stats_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, instance_id),
    FOREIGN KEY (player_id, equipped_character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE character_equipment_presets (
    player_id BIGINT NOT NULL, character_id BIGINT NOT NULL,
    preset_index BIGINT NOT NULL CHECK (preset_index >= 0),
    weapon_instance_id BIGINT,
    armor_instance_ids_json TEXT NOT NULL DEFAULT '[]', poster_instance_ids_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (player_id, character_id, preset_index),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id),
    FOREIGN KEY (player_id, weapon_instance_id) REFERENCES player_items_instanced (player_id, instance_id)
);

CREATE TABLE character_appearances (
    player_id BIGINT NOT NULL, character_id BIGINT NOT NULL,
    badge BIGINT NOT NULL DEFAULT 0, umbrella_id BIGINT NOT NULL DEFAULT 0,
    insect_net_instance_id BIGINT,
    logging_axe_instance_id BIGINT,
    water_bottle_instance_id BIGINT,
    mining_hammer_instance_id BIGINT,
    collection_gloves_instance_id BIGINT,
    fishing_rod_instance_id BIGINT,
    vehicle_instance_id BIGINT,
    shovel_instance_id BIGINT,
    PRIMARY KEY (player_id, character_id),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE player_items_stackable (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    item_id BIGINT NOT NULL, bag_tab BIGINT NOT NULL,
    count BIGINT NOT NULL CHECK (count >= 0),
    PRIMARY KEY (player_id, item_id)
);

CREATE TABLE player_teams (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    team_index BIGINT NOT NULL, is_active BOOLEAN NOT NULL DEFAULT FALSE,
    character_ids_json TEXT NOT NULL,
    PRIMARY KEY (player_id, team_index)
);

CREATE TABLE player_unlock_functions (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    function_id BIGINT NOT NULL,
    PRIMARY KEY (player_id, function_id)
);

CREATE TABLE player_unlocked_heads (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    head_id BIGINT NOT NULL,
    PRIMARY KEY (player_id, head_id)
);

CREATE TABLE player_owned_fashions (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    fashion_id BIGINT NOT NULL,
    PRIMARY KEY (player_id, fashion_id)
);

CREATE TABLE player_ability_nodes (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    node_id BIGINT NOT NULL, level BIGINT NOT NULL CHECK (level >= 0),
    PRIMARY KEY (player_id, node_id)
);

CREATE TABLE player_bless_nodes (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    def_id BIGINT NOT NULL, level BIGINT NOT NULL CHECK (level >= 0), unlocked BOOLEAN NOT NULL,
    PRIMARY KEY (player_id, def_id)
);

CREATE TABLE player_gardens (
    player_id BIGINT NOT NULL PRIMARY KEY REFERENCES players (player_id),
    garden_name TEXT NOT NULL, is_open BOOLEAN NOT NULL DEFAULT FALSE,
    like_num BIGINT NOT NULL DEFAULT 0 CHECK (like_num >= 0),
    access_num BIGINT NOT NULL DEFAULT 0 CHECK (access_num >= 0),
    furniture_num BIGINT NOT NULL DEFAULT 0,
    furniture_limit_num BIGINT NOT NULL DEFAULT 50000,
    password_hash TEXT NOT NULL DEFAULT '',
    password_expire_time BIGINT NOT NULL DEFAULT 0,
    CHECK (furniture_num BETWEEN 0 AND furniture_limit_num)
);

CREATE TABLE garden_placed_furniture (
    player_id BIGINT NOT NULL REFERENCES player_gardens (player_id),
    furniture_instance_id BIGINT NOT NULL CHECK (furniture_instance_id > 0),
    furniture_item_id BIGINT NOT NULL CHECK (furniture_item_id > 0),
    pos_x REAL NOT NULL, pos_y REAL NOT NULL, pos_z REAL NOT NULL,
    rot_x REAL NOT NULL, rot_y REAL NOT NULL, rot_z REAL NOT NULL,
    layer_num BIGINT NOT NULL CHECK (layer_num >= 0),
    PRIMARY KEY (player_id, furniture_instance_id)
);

CREATE TABLE garden_placed_characters (
    player_id BIGINT NOT NULL REFERENCES player_gardens (player_id),
    slot_index BIGINT NOT NULL, character_id BIGINT NOT NULL,
    PRIMARY KEY (player_id, slot_index),
    FOREIGN KEY (player_id, character_id) REFERENCES player_characters (player_id, character_id)
);

CREATE TABLE garden_schemes (
    player_id BIGINT NOT NULL REFERENCES player_gardens (player_id),
    scheme_id BIGINT NOT NULL, scheme_name TEXT NOT NULL, items_json TEXT NOT NULL,
    PRIMARY KEY (player_id, scheme_id)
);

CREATE TABLE applied_commands (
    player_id BIGINT NOT NULL REFERENCES players (player_id),
    request_key TEXT NOT NULL,
    command TEXT NOT NULL,
    payload BLOB NOT NULL,
    PRIMARY KEY (player_id, request_key)
);
