-- Pre-20 hand rows were only visual reservations. Never refund an uncharged reservation.
ALTER TABLE player_handing_furniture ADD COLUMN debited INTEGER NOT NULL DEFAULT 0 CHECK (debited IN (0,1));
-- Only HandingFurnitureRsp contains a generated ID that cannot be reconstructed from the request.
ALTER TABLE applied_commands ADD COLUMN garden_hand_id BIGINT;
