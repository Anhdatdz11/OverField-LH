-- Where each owned treasure map leads. `player_items_stackable` still says how many maps a player
-- has; a row here only gives one of them its own number and place.
--
-- AUTOINCREMENT: the number of a used map must never come back, or a repeated dig request could
-- use up another map.
CREATE TABLE player_treasure_maps (
    instance_id INTEGER PRIMARY KEY AUTOINCREMENT,
    player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
    item_id INTEGER NOT NULL,
    scene_id INTEGER NOT NULL,
    point_index INTEGER NOT NULL
);

CREATE INDEX player_treasure_maps_by_player ON player_treasure_maps (player_id, item_id);

-- Older servers ignore this table. The next login on this version brings it in line again.
INSERT INTO schema_compatibility (version, min_reader_version) VALUES (36, 35);
