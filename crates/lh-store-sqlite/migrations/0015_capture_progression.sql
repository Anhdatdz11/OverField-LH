-- The direct capture retained quest status separately from normalized gameplay state.
INSERT INTO player_quests (player_id, quest_id, status)
SELECT s.player_id, json_extract(q.value, '$.quest_id'),
       CASE json_extract(q.value, '$.status')
           WHEN 'in_progress' THEN 1
           WHEN 'completed' THEN 2
           WHEN 'claimed' THEN 3
       END
FROM canonical_retained_sections s, json_each(s.body_json, '$.quests') q
WHERE s.section = 'canonical_dmp_v3.quests_and_story'
  AND q.type = 'object'
  AND json_type(q.value, '$.quest_id') = 'integer'
  AND json_extract(q.value, '$.quest_id') > 0
  AND json_extract(q.value, '$.status') IN ('in_progress', 'completed', 'claimed')
ON CONFLICT (player_id, quest_id) DO NOTHING;

INSERT INTO player_energy_vitality (player_id, month_card_overdue_time, month_card_reward_days)
SELECT player_id, json_extract(body_json, '$.moon_card_end_epoch'),
       json_extract(body_json, '$.moon_card_reward_day')
FROM canonical_retained_sections
WHERE section = 'canonical_dmp_v3.player_model_extras'
  AND json_type(body_json, '$.moon_card_end_epoch') = 'integer'
  AND json_extract(body_json, '$.moon_card_end_epoch') >= 0
  AND json_type(body_json, '$.moon_card_reward_day') = 'integer'
  AND json_extract(body_json, '$.moon_card_reward_day') >= 0
ON CONFLICT (player_id) DO NOTHING;

INSERT INTO player_unlocked_actions (player_id, action_id)
SELECT s.player_id, action.value
FROM canonical_retained_sections s, json_each(s.body_json, '$.expression_action_ids') action
WHERE s.section = 'canonical_dmp_v3.player_model_extras'
  AND action.type = 'integer' AND action.value > 0
ON CONFLICT (player_id, action_id) DO NOTHING;

ALTER TABLE player_shop_purchases ADD COLUMN pool_id BIGINT NOT NULL DEFAULT 0;
ALTER TABLE player_shop_purchases ADD COLUMN pool_index BIGINT NOT NULL DEFAULT 0;
ALTER TABLE player_shop_purchases ADD COLUMN expires_at BIGINT NOT NULL DEFAULT 0;
