-- A newly owned outfit always has the implicit first coloring plan.
INSERT INTO player_fashion_dye_schemes(player_id,outfit_id,scheme_index,is_unlocked,colors_json)
SELECT player_id,fashion_id,0,1,'[]' FROM player_owned_fashions WHERE TRUE
ON CONFLICT(player_id,outfit_id,scheme_index) DO UPDATE SET is_unlocked=1;

CREATE TRIGGER trg_owned_fashion_default_dye_plan
AFTER INSERT ON player_owned_fashions
BEGIN
    INSERT INTO player_fashion_dye_schemes(player_id,outfit_id,scheme_index,is_unlocked,colors_json)
     VALUES(NEW.player_id,NEW.fashion_id,0,1,'[]')
     ON CONFLICT(player_id,outfit_id,scheme_index) DO UPDATE SET is_unlocked=1;
END;

-- The colorant picker and pending result have independent outfit identities.
ALTER TABLE player_unsaved_dye_scheme
  ADD COLUMN selected_outfit_id INTEGER NOT NULL DEFAULT 0 CHECK(selected_outfit_id>=0);
