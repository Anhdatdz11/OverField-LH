-- Batch 6 additive tables: Account & Social Mails, Redemption Codes & World CampFires.
-- Strictly additive: zero modifications to 0003-0011 or canonical_retained_sections.

CREATE TABLE IF NOT EXISTS player_mails (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    mail_id BIGINT NOT NULL CHECK (mail_id > 0),
    model_id BIGINT NOT NULL DEFAULT 0,
    mail_state INTEGER NOT NULL DEFAULT 0,
    sender TEXT NOT NULL DEFAULT '',
    send_time BIGINT NOT NULL DEFAULT 0,
    content_type INTEGER NOT NULL DEFAULT 0,
    title TEXT NOT NULL DEFAULT '',
    content TEXT NOT NULL DEFAULT '',
    overdue_day BIGINT NOT NULL DEFAULT 0,
    reward_json TEXT NOT NULL DEFAULT '[]',
    items_json TEXT NOT NULL DEFAULT '[]',
    is_questionnaire BOOLEAN NOT NULL DEFAULT FALSE,
    collect_status BOOLEAN NOT NULL DEFAULT FALSE,
    is_gem_duel BOOLEAN NOT NULL DEFAULT FALSE,
    deleted BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (player_id, mail_id)
);

CREATE TABLE IF NOT EXISTS player_redemption_codes (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    code TEXT NOT NULL,
    redeemed_at BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, code)
);

CREATE TABLE IF NOT EXISTS player_campfires (
    player_id INTEGER NOT NULL REFERENCES players (player_id) ON DELETE CASCADE,
    campfire_id BIGINT NOT NULL CHECK (campfire_id > 0),
    scene_id BIGINT NOT NULL DEFAULT 0,
    action_id BIGINT NOT NULL DEFAULT 0,
    pos_x BIGINT NOT NULL DEFAULT 0,
    pos_y BIGINT NOT NULL DEFAULT 0,
    pos_z BIGINT NOT NULL DEFAULT 0,
    rot_x BIGINT NOT NULL DEFAULT 0,
    rot_y BIGINT NOT NULL DEFAULT 0,
    rot_z BIGINT NOT NULL DEFAULT 0,
    place_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, campfire_id)
);

-- Idempotent backfill of retained mail snapshots (only when state = 'known').
INSERT INTO player_mails (
    player_id, mail_id, model_id, mail_state, sender, send_time, content_type,
    title, content, overdue_day, reward_json, items_json,
    is_questionnaire, collect_status, is_gem_duel, deleted
)
SELECT crs.player_id,
       json_extract(m.value, '$.mail_id'),
       COALESCE(json_extract(m.value, '$.model_id'), 0),
       COALESCE(json_extract(m.value, '$.mail_state'), 0),
       COALESCE(json_extract(m.value, '$.sender'), ''),
       COALESCE(json_extract(m.value, '$.send_time'), 0),
       COALESCE(json_extract(m.value, '$.content_type'), 0),
       COALESCE(json_extract(m.value, '$.title'), ''),
       COALESCE(json_extract(m.value, '$.content'), ''),
       COALESCE(json_extract(m.value, '$.overdueDay'), 0),
       COALESCE(json_extract(m.value, '$.reward'), '[]'),
       COALESCE(json_extract(m.value, '$.items'), '[]'),
       COALESCE(json_extract(m.value, '$.is_questionnaire') = 1, 0),
       COALESCE(json_extract(m.value, '$.collect_status') = 1, 0),
       COALESCE(json_extract(m.value, '$.is_gem_duel') = 1, 0),
       FALSE
FROM canonical_retained_sections crs,
     json_each(CASE
         WHEN json_valid(crs.body_json)
              AND json_extract(crs.body_json, '$.state') = 'known'
              AND json_type(crs.body_json, '$.mails') = 'array'
         THEN json_extract(crs.body_json, '$.mails')
         ELSE '[]'
     END) AS m
WHERE crs.section = 'm1_boot_v1_2.mails'
  AND json_type(m.value, '$.mail_id') = 'integer'
  AND json_extract(m.value, '$.mail_id') > 0
ON CONFLICT (player_id, mail_id) DO NOTHING;
