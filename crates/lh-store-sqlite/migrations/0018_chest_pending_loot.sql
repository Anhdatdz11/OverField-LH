ALTER TABLE player_treasure_boxes
    ADD COLUMN pending_items_json TEXT NOT NULL DEFAULT '[]';
