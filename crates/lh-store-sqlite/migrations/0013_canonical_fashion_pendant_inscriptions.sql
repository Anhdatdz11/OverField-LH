-- Keep normalized rows that were already written by gameplay.
WITH retained AS (
    SELECT player_id, CASE WHEN json_valid(body_json) THEN body_json ELSE '{}' END AS body
    FROM canonical_retained_sections
    WHERE section = 'canonical_dmp_v3.fashion_dye_schemes'
), schemes AS (
    SELECT player_id, CASE WHEN entry.type = 'object' THEN entry.value ELSE '{}' END AS row
    FROM retained, json_each(CASE
        WHEN json_type(body) = 'array' THEN body
        WHEN COALESCE(json_extract(body, '$.state'), 'known') = 'known'
             AND json_type(body, '$.fashion_dye_schemes') = 'array'
        THEN json_extract(body, '$.fashion_dye_schemes')
        ELSE '[]' END) AS entry
), parsed AS (
    SELECT player_id,
           COALESCE(json_extract(row, '$.outfit_id'), json_extract(row, '$.fashion_id')) AS outfit_id,
           json_extract(row, '$.scheme_index') AS scheme_index,
           COALESCE(json_extract(row, '$.is_unlocked'), 1) AS is_unlocked,
           COALESCE(json_extract(row, '$.colors_json'), json_extract(row, '$.colors'), '[]') AS colors
    FROM schemes
)
INSERT INTO player_fashion_dye_schemes (player_id, outfit_id, scheme_index, is_unlocked, colors_json)
SELECT player_id, outfit_id, scheme_index, is_unlocked, colors
FROM parsed
WHERE typeof(outfit_id) = 'integer' AND outfit_id BETWEEN 1 AND 4294967295
  AND typeof(scheme_index) = 'integer' AND scheme_index BETWEEN 0 AND 4294967295
  AND is_unlocked IN (0, 1)
  AND CASE WHEN json_valid(colors) THEN json_type(colors) = 'array' ELSE 0 END
ON CONFLICT (player_id, outfit_id, scheme_index) DO NOTHING;

INSERT INTO player_fashion_dye_schemes (player_id, outfit_id, scheme_index, is_unlocked, colors_json)
SELECT player_id, fashion_id, 0, 1, '[]'
FROM player_owned_fashions
WHERE fashion_id BETWEEN 1 AND 4294967295
ON CONFLICT (player_id, outfit_id, scheme_index) DO NOTHING;

WITH retained AS (
    SELECT player_id, CASE WHEN json_valid(body_json) THEN body_json ELSE '{}' END AS body
    FROM canonical_retained_sections
    WHERE section = 'canonical_dmp_v3.player_model_extras'
)
INSERT INTO player_appearance_extras (player_id, pendant_id)
SELECT player_id, json_extract(body, '$.pendant_id')
FROM retained
WHERE COALESCE(json_extract(body, '$.state'), 'known') = 'known'
  AND json_type(body, '$.pendant_id') = 'integer'
  AND json_extract(body, '$.pendant_id') BETWEEN 0 AND 4294967295
ON CONFLICT (player_id) DO NOTHING;

WITH retained AS (
    SELECT player_id, CASE WHEN json_valid(body_json) THEN body_json ELSE '{}' END AS body
    FROM canonical_retained_sections
    WHERE section = 'canonical_dmp_v3.weapon_inscriptions'
), inscriptions AS (
    SELECT player_id, CASE WHEN entry.type = 'object' THEN entry.value ELSE '{}' END AS row
    FROM retained, json_each(CASE
        WHEN json_type(body) = 'array' THEN body
        WHEN COALESCE(json_extract(body, '$.state'), 'known') = 'known'
             AND json_type(body, '$.weapon_inscriptions') = 'array'
        THEN json_extract(body, '$.weapon_inscriptions')
        ELSE '[]' END) AS entry
), parsed AS (
    SELECT player_id, json_extract(row, '$.inscription_id') AS inscription_id,
           COALESCE(json_extract(row, '$.level'), 1) AS level,
           json_extract(row, '$.weapon_instance_id') AS weapon_instance_id
    FROM inscriptions
)
INSERT INTO player_weapon_inscriptions (player_id, inscription_id, level, weapon_instance_id)
SELECT p.player_id, p.inscription_id, p.level, w.instance_id
FROM parsed p
LEFT JOIN player_items_instanced w ON w.player_id = p.player_id
   AND w.instance_id = p.weapon_instance_id AND lower(w.gear_category) = 'weapon'
WHERE typeof(p.inscription_id) = 'integer' AND p.inscription_id BETWEEN 1 AND 4294967295
  AND typeof(p.level) = 'integer' AND p.level BETWEEN 1 AND 4294967295
ON CONFLICT (player_id, inscription_id) DO NOTHING;

WITH weapons AS (
    SELECT player_id, instance_id, CASE WHEN json_valid(main_stats_json)
           THEN json_extract(main_stats_json, '$.inscription1') END AS inscription_id
    FROM player_items_instanced WHERE lower(gear_category) = 'weapon'
)
INSERT INTO player_weapon_inscriptions (player_id, inscription_id, level, weapon_instance_id)
SELECT player_id, inscription_id, 1, MIN(instance_id)
FROM weapons
WHERE typeof(inscription_id) = 'integer' AND inscription_id BETWEEN 1 AND 4294967295
GROUP BY player_id, inscription_id
ON CONFLICT (player_id, inscription_id) DO NOTHING;
