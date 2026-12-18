-- Old rows were keyed by the request index without a known scene scope.
-- Historical sparse migration sets may install 0010 later.
CREATE TABLE IF NOT EXISTS player_treasure_boxes (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    loc_type INTEGER NOT NULL,
    box_type INTEGER NOT NULL,
    box_index INTEGER NOT NULL,
    opened BOOLEAN NOT NULL,
    picked_mask BIGINT NOT NULL,
    next_refresh_time BIGINT NOT NULL,
    PRIMARY KEY (player_id, loc_type, box_type, box_index)
);
ALTER TABLE player_treasure_boxes RENAME TO old_player_treasure_boxes;
CREATE TABLE player_treasure_boxes (
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    scope_id INTEGER NOT NULL DEFAULT 0 CHECK (scope_id >= 0),
    loc_type INTEGER NOT NULL DEFAULT 0,
    box_type INTEGER NOT NULL DEFAULT 0,
    box_index INTEGER NOT NULL CHECK (box_index >= 0),
    opened BOOLEAN NOT NULL DEFAULT FALSE,
    picked_mask BIGINT NOT NULL DEFAULT 0,
    next_refresh_time BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (player_id, scope_id, loc_type, box_type, box_index)
);
INSERT INTO player_treasure_boxes
    (player_id, loc_type, box_type, box_index, opened, picked_mask, next_refresh_time)
SELECT player_id, loc_type, box_type, box_index, opened, picked_mask, next_refresh_time
FROM old_player_treasure_boxes;
DROP TABLE old_player_treasure_boxes;

-- PlayerCharacterData.HasRewardedIds contains milestone indices, rather than condition IDs.
INSERT INTO player_character_achieve_claims (player_id, character_id, claim_kind, claim_id)
SELECT r.player_id, c.character_id, 'reward_index', milestone.value
FROM canonical_retained_sections r, json_each(r.body_json) actor, json_each(actor.value) milestone
JOIN player_characters c ON c.player_id = r.player_id AND c.character_id = CAST(actor.key AS INTEGER)
WHERE r.section = 'canonical_dmp_v3.character_achieve_claims'
  AND actor.type = 'array' AND milestone.type = 'integer' AND milestone.value > 0
ON CONFLICT DO NOTHING;
