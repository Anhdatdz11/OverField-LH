use super::*;
use lh_application::canonical::{CanonicalImport, import_canonical};
use lh_catalog::{MANIFEST, sha256};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub(super) fn batch4_5_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("batch4_5_catalog");
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut files = BTreeMap::new();
    let mut add = |name: &str, value: Value| {
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(cat_dir.join(name), &bytes).unwrap();
        files.insert(
            name.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    };

    add(
        "data/GlobalConfig.json",
        json!({
            "config": {
                "datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Energy_Buy_Times", "values": ["102:50:100"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_Vitality_Buy_Times", "values": ["102:50:60"]},
                    {"key": "SupplyBox_Random_Time", "values": ["10", "30"]},
                    {"key": "MoonStone_ChangeReward", "values": ["201"]},
                    {"key": "Gomoku_SubID", "values": ["202"]},
                    {"key": "Gomoku_SubIndex", "values": ["202"]},
                    {"key": "Player_Level_Max", "values": ["50"]}
                ]
            }
        }),
    );

    let mut items = vec![
        json!({"i_d": 1, "new_bag_item_tag": 27}),
        json!({"i_d": 10, "new_bag_item_tag": 9}),
        json!({"i_d": 11, "new_bag_item_tag": 25}),
        json!({"i_d": 12, "new_bag_item_tag": 31}),
        json!({"i_d": 101, "new_bag_item_tag": 9}),
        json!({"i_d": 102, "new_bag_item_tag": 9}),
        json!({"i_d": 117, "new_bag_item_tag": 9}),
        json!({"i_d": 124, "new_bag_item_tag": 9}),
        json!({"i_d": 401, "new_bag_item_tag": 26}),
        json!({"i_d": 601, "new_bag_item_tag": 2}),
        json!({"i_d": 678, "new_bag_item_tag": 2}),
        json!({"i_d": 679, "new_bag_item_tag": 3}),
        json!({"i_d": 681, "new_bag_item_tag": 3}),
        json!({"i_d": 7001, "new_bag_item_tag": 9}),
        json!({"i_d": 8001, "new_bag_item_tag": 21, "relate_i_d": 8001}),
        json!({"i_d": 3202, "new_bag_item_tag": 6}),
        json!({"i_d": 3203, "new_bag_item_tag": 6}),
        json!({"i_d": 3702, "new_bag_item_tag": 6}),
        json!({"i_d": 3704, "new_bag_item_tag": 6}),
        json!({"i_d": 54_000_001, "new_bag_item_tag": 5}),
        json!({"i_d": 100_000_022, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_032, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_033, "new_bag_item_tag": 22}),
    ];
    for id in 813..=820 {
        items.push(json!({"i_d": id, "new_bag_item_tag": 2}));
    }
    add("data/Item.json", json!({"item": {"datas": items}}));

    add(
        "data/PlayerUnlock.json",
        json!({
            "player_unlock": {
                "datas": [
                    {"i_d": 100_000_011, "item_i_d": 100_000_011, "new_unlock_function_type": 12},
                    {"i_d": 100_000_022, "item_i_d": 100_000_022, "new_unlock_function_type": 23},
                    {"i_d": 100_000_032, "item_i_d": 100_000_032, "new_unlock_function_type": 0},
                    {"i_d": 100_000_033, "item_i_d": 100_000_033, "new_unlock_function_type": 0}
                ]
            }
        }),
    );

    add(
        "data/Reward.json",
        json!({
            "reward_pool": {
                "datas": [
                    {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]},
                    {"i_d": 202, "reward_pool_group": [{"reward_pool_group_i_d": 202}]},
                    {"i_d": 203, "reward_pool_group": [{"reward_pool_group_i_d": 203}]},
                    {"i_d": 204, "reward_pool_group": [{"reward_pool_group_i_d": 204}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 30}]},
                    {"i_d": 202, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 20}]},
                    {"i_d": 203, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 100}]},
                    {"i_d": 204, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 15}]}
                ]
            }
        }),
    );

    let world_levels: Vec<_> = (1..=6)
        .map(|id| {
            let mut row = json!({"i_d": id, "level": id - 1, "monster_level": id * 10});
            if id == 2 {
                row["world_level_info"] = json!([{"achieve_i_d": 88, "flag_i_d": 77}]);
            }
            row
        })
        .collect();
    add(
        "data/Level.json",
        json!({
            "world_level": {"datas": world_levels},
            "player_level": {"datas": [{"i_d": 1, "need_exp": 100, "reward_i_d": 201}]}
        }),
    );

    let mut scenes =
        vec![json!({"i_d": 9999, "scene_name": "Synthetic garden", "gather_rule_i_d": 9999})];
    scenes.extend((1..=5).map(|id| {
        json!({"i_d": id, "scene_name": "World", "new_scene_type": 1, "gather_rule_i_d": id,
        "new_scene_unlock_type": if id == 2 { 5 } else { 4 }, "para1": 100_020 + id})
    }));
    scenes.push(json!({"i_d": 1001, "scene_name": "Expansion", "new_scene_type": 3}));
    add("data/Scene.json", json!({"scene": {"datas": scenes}}));
    add(
        "data/Quest.json",
        json!({"quest": {"datas": [{"i_d": 100_021}, {"i_d": 100_022}, {"i_d": 100_023}]}}),
    );

    add(
        "data/Achieve.json",
        json!({"achieve": {"datas": [{"i_d": 88}, {"i_d": 5001, "new_achieve_condition": 6, "param": [4001], "count_param": 1}, {"i_d": 5004, "new_achieve_condition": 4, "param": [5004], "count_param": 1}, {"i_d": 6101},
          {"i_d":9001,"new_achieve_condition":59,"count_param":1},
          {"i_d":9101,"new_achieve_condition":178,"count_param":100000},
          {"i_d":3801,"new_achieve_condition":188,"count_param":1}]}}),
    );
    add(
        "data/AchieveQuest.json",
        json!({
            "achieve_quest": {"datas": [{"i_d": 11, "achieve_group_i_d": 7001, "reward_i_d": 203}]},
            "achieve_quest_group": {
                "datas": [{
                    "i_d": 7001,
                    "achieve_quest_group_info": [{"achieve_condition_i_d": 88, "reward_i_d": 203}]
                }]
            }
        }),
    );
    add(
        "data/Manual.json",
        json!({
            "manual": {"datas": [{"manual_items": [{"flag_i_d": 7, "un_lock_reward_i_d": 0}, {"flag_i_d": 77, "un_lock_reward_i_d": 0}]}]},
            "manual_dungeon": {"datas": []}
        }),
    );
    add(
        "data/Character.json",
        json!({
            "character": {"datas": [{"i_d": 101, "new_weapon_system_type": 7}, {"i_d": 102, "new_weapon_system_type": 7}]},
            "level": {"datas": []},
            "level_rule": {"datas": []},
            "character_star": {"datas": []},
            "character_achieve": {"datas": []},
            "character_achieve_reward": {"datas": []}
        }),
    );
    add(
        "data/Weapon.json",
        json!({"weapon": {"datas": [{"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1}, {"i_d": 678, "new_weapon_system_type": 7, "weapon_property_i_d": 1}]}, "weapon_property": {"datas": []}, "weapon_strengthen": {"datas": []}, "weapon_disassemble": {"datas": []}}),
    );
    add(
        "data/Armor.json",
        json!({"armor": {"datas": [{"i_d": 679, "new_equip_type": 3, "armor_property_i_d": 1}, {"i_d": 681, "new_equip_type": 2, "armor_property_i_d": 1}]}, "armor_property": {"datas": []}, "armor_strengthen": {"datas": []}, "armor_disassemble": {"datas": []}}),
    );
    add(
        "data/Poster.json",
        json!({"poster": {"datas": [{"i_d": 54_000_001, "item_i_d": 54_000_001, "illustration_i_d": 54_000_001, "property_i_d": 1}]}, "poster_illustration": {"datas": []}, "poster_property": {"datas": []}}),
    );
    add(
        "data/Fashion.json",
        json!({"fashion_info": {"datas": [{"i_d": 8001}]}}),
    );
    add("data/Head.json", json!({"head": {"datas": [{"i_d": 777}]}}));

    // Batch 4: Combat & Dungeon
    add(
        "data/Dungeon.json",
        json!({
            "dungeon": {
                "datas": [
                    {
                        "i_d": 4001, "need_player_level": 1, "use_character_max_number": 3,
                        "is_can_sweep": true, "new_consumption_mode": 1,
                        "item_i_d": 11, "item_num": 10, "reward_i_d": 201, "show_reward_i_d": 201,
                        "star_reward_i_d": 201,
                        "star_timer1": 60, "star_timer2": 120, "star_timer3": 180,
                        "dengeon_quest_i_d": 1
                    },
                    {
                        "i_d": 4003, "need_player_level": 1, "use_character_max_number": 3,
                        "is_can_sweep": true, "new_mission_type": 7, "new_consumption_mode": 2,
                        "item_i_d": 10, "item_num": 20, "monster_lv": 15,
                        "show_reward_i_d": 999999
                    },
                    {
                        "i_d": 4002, "need_player_level": 1, "use_character_max_number": 3,
                        "item_i_d": 11, "item_num": 10, "reward_i_d": 201, "show_reward_i_d": 201,
                        "star_timer1": 60, "star_timer2": 120, "star_timer3": 180
                    },
                    {
                        "i_d": 99_030_001, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3,
                        "fight_time": 300, "star_timer1": 200, "star_timer2": 150, "star_timer3": 100,
                        "reward_i_d": 201, "new_mission_type": 8
                    },
                    {
                        "i_d": 99_030_002, "dungeon_i_d": 99_030_001, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3,
                        "fight_time": 300, "star_timer1": 200, "star_timer2": 150, "star_timer3": 100,
                        "reward_i_d": 201, "new_mission_type": 8
                    },
                    {
                        "i_d": 99_034_801, "scene_i_d": 10201, "need_player_level": 1, "use_character_max_number": 3,
                        "fight_time": 600, "star_timer1": 300, "star_timer2": 240, "star_timer3": 180,
                        "reward_i_d": 201, "new_mission_type": 8
                    }
                ]
            },
            "dungeon_quest": {
                "datas": [{"i_d": 1, "dungeon_quest_group_info": [{"achieve_condition_i_d": 5001}]}]
            }
        }),
    );
    add(
        "data/Flag.json",
        json!({"flag": {"datas": [{"i_d": 6001, "mission_type": 1}, {"i_d": 5004, "mission_type": 1}]}}),
    );
    add(
        "data/BattleEncounter.json",
        json!({"battle_encounter": {"datas": [{"i_d": 6101}]}}),
    );
    add(
        "data/Monster.json",
        json!({"monster_character_data": {"datas": [
            {"i_d": 6201},
            {"i_d": 1205},
            {"i_d": 1014},
            {"i_d": 1004}
        ]}}),
    );
    add(
        "data/Abyss.json",
        json!({
            "abyss_season": {"datas": [
                {"i_d": 1, "season_stage": 1, "season_achieve": 1},
                {"i_d": 30, "start_time": "2026-12-12 08:00:00", "end_time": "2027-01-01 22:00:00", "season_stage": 10030, "season_achieve": 1},
                {"i_d": 9_000_001, "season_stage": 1000, "season_achieve": 1}
            ]},
            "abyss_stage": {"datas": [
                {"i_d": 1, "abyss_stage_group_info": [{"dungeon_i_d": 4001}]},
                {"i_d": 1000, "abyss_stage_group_info": [{"dungeon_i_d": 99_030_001}, {"dungeon_i_d": 99_030_002}]},
                {"i_d": 10030, "abyss_stage_group_info": [{"dungeon_i_d": 99_034_801, "is_double_team": true}]}
            ]},
            "season_achieve": {"datas": [{"i_d": 1, "season_achieve_group_info": [{"achieve_i_d": 9001, "reward_i_d": 202}]}]}
        }),
    );
    add(
        "data/BossRush.json",
        json!({
            "boss_rush_season": {"datas": [{"i_d": 1001, "season_stage": 1, "season_achieve": 1, "battle_time": 3600}]},
            "boss_rush_stage": {
                "datas": [{
                    "i_d": 1,
                    "boss_rush_stage_group_info": [
                        {"dungeon_i_d": 4001, "max_h_p": 100_000},
                        {"dungeon_i_d": 4002, "max_h_p": 100_000}
                    ]
                }]
            },
            "boss_rush_achieve": {
                "datas": [{"i_d": 1, "boss_rush_achieve_group_info": [{"achieve_i_d": 9101, "reward_i_d": 203}]}]
            }
        }),
    );

    // Batch 5: Exploration & Ability Systems
    add(
        "data/Challenge.json",
        json!({"challenge": {"datas": [{"i_d": 3001, "star_timer1": 30, "star_timer2": 60, "star_timer3": 90}]}}),
    );
    add(
        "data/Riddle.json",
        json!({"riddle": {"datas": [{"i_d": 3101}]}}),
    );
    add(
        "data/CollectionItem.json",
        json!({
            "collection_item": {"datas": [
                {"i_d": 3201, "new_collection_type": 1, "reward_i_d": 204},
                {"i_d": 3202, "new_collection_type": 1},
                {"i_d": 3203, "new_collection_type": 1},
                {"i_d": 801, "new_collection_type": 10},
                {"i_d": 802, "new_collection_type": 11}
            ]},
            "collect_item_photo_item": {"datas": [{"i_d": 3201, "reward_i_d": 204}]}
        }),
    );
    add(
        "data/TreasureBox.json",
        json!({"treasure_box": {"datas": [{"i_d": 3301, "relate_i_d": 201},
            {"i_d": 103001, "relate_i_d": 201, "new_treasure_box_type": 1},
            {"i_d": 151001, "relate_i_d": 201, "new_treasure_box_type": 1}]},
            "collection_treasure_box": {"datas": [{"i_d": 151001, "refresh_time": [120]}]}}),
    );
    add(
        "data/Gather.json",
        json!({
            "gather": {"datas": [{"i_d": 3401, "gather_group_info": [{"reward": 1, "new_weapon_type": 5}]},
                                   {"i_d": 3402, "gather_group_info": [{"reward": 3, "new_weapon_type": 4}]}]},
            "gather_reward": {"datas": [{"i_d": 1, "gather_reward_group_info": [{"item_i_d": 101, "count": 5}]},
                                        {"i_d": 2, "gather_reward_group_info": [{"item_i_d": 101, "count": 99}]},
                                        {"i_d": 3, "gather_reward_group_info": [{"item_i_d": 101, "count": 3}]}]},
            "gather_rule": {"datas": [{"wood_num": 2, "flower_num": 1}, {"i_d": 1, "wood_num": 50}]}
        }),
    );
    add(
        "data/ScenesConfigAsset.json",
        json!({"Scenes": [{"ID": 9999,
        "GatherPointSetInfo": [{"GatherPointSets": [{"LifeGatherPointers": [{"Index": 993401, "GatherID": 3401},
            {"Index": 993402, "GatherID": 3402}]}]}]},
        {"ID": 1, "Born": [{"Position": {"x": 12, "y": 34, "z": 56}}]}, {"ID": 2},
        {"ID": 3, "CollectionTreasureInfos": [{"ID": 103001}]},
        {"ID": 1001, "CollectionTreasureInfos": [{"ID": 151001}]}],
        "Dungeons": [
            {"ID": 99_030_001, "Born": [{"Position": {"x": 7.84, "y": 8.97, "z": 0.0}, "Rotation": {"y": 270.0}}, {"Position": {"x": 9.84, "y": 8.97, "z": -1.75}, "Rotation": {"y": 270.0}}]},
            {"ID": 99_030_002, "Born": [{"Position": {"x": 7.84, "y": 8.97, "z": 0.0}, "Rotation": {"y": 270.0}}]},
            {"ID": 99_034_801, "Born": [{"Position": {"x": 7.84, "y": 8.97, "z": 0.0}, "Rotation": {"y": 270.0}}]}
        ]}),
    );
    add(
        "data/Area.json",
        json!({
            "area_data": {"datas": [{"i_d": 1, "area_data_group": [{"area_i_d": 501, "area_level_i_d": 1}]},
                {"i_d": 1001, "area_data_group": [{"area_i_d": 502, "relevance_pool_i_d": 502}]}]},
            "area_relation_data": {"datas": [{"i_d": 502, "area_relation_data_group": [
                {"collect_file_i_d": 3201}, {"collect_file_i_d": 3202}, {"collect_file_i_d": 3203}]}]},
            "area_level_data": {
                "datas": [{
                    "i_d": 1,
                    "area_level_data_group": [
                        {"level": 1, "mission_pool_i_d": 1, "reward_i_d": 201},
                        {"level": 2, "mission_pool_i_d": 1, "reward_i_d": 202}
                    ]
                }]
            },
            "area_mission_data": {"datas": [{"i_d": 1, "area_mission_data_group": [{"achieve_condition_i_d": 5001}]}]}
        }),
    );
    add(
        "data/MoonSpot.json",
        json!({"moon_spot": {"datas": [{"i_d": 3501}]}}),
    );
    add(
        "data/VoiceRegion.json",
        json!({"region": {"datas": [{"i_d": 3601}]}}),
    );
    add(
        "data/Book.json",
        json!({"book": {"datas": [{"i_d": 3701, "collection_i_d": 201}]}}),
    );
    add(
        "data/Treasure.json",
        json!({"treasure": {"datas": [{"i_d": 3702, "collection_i_d": 201}]}}),
    );
    add(
        "data/Utensil.json",
        json!({"utensil": {"datas": [{"i_d": 3703, "collection_i_d": 201}]}}),
    );
    add(
        "data/Shovel.json",
        json!({"shovel": {"datas": [{"i_d": 3704, "collection_i_d": 201}]}}),
    );
    add(
        "data/ArchaeologyAchieve.json",
        json!({
            "archaeology_achieve": {
                "datas": [{"i_d": 1, "new_archaeology_type": 1, "items": [{"achieve_i_d": 3801, "reward_i_d": 202}]}]
            }
        }),
    );
    add(
        "data/Ability.json",
        json!({
            "ability": {
                "datas": [
                    {
                        "i_d": 1,
                        "level_info": [{"level": 2}]
                    },
                    {
                        "i_d": 401,
                        "level_info": [
                            {"level": 1, "cost_item_i_d": 101, "cost_count": 50, "reward_item_i_d": 0},
                            {"level": 2, "cost_item_i_d": 101, "cost_count": 100, "reward_item_i_d": 0}
                        ]
                    }
                ]
            }
        }),
    );
    add(
        "data/MoonStone.json",
        json!({
            "stone_area_data": {"datas": [{"i_d": 1, "scene_i_d": 1, "unlock_i_d": 1, "unlock_count": 3, "reward_quest_i_d": 1, "item_i_d": 102}]},
            "stone_unlock_data": {
                "datas": [{
                    "i_d": 1,
                    "stone_unlock_data_group_info": [
                        {"box_i_d": 11, "item_i_d": 101, "item_count": 20, "relate_box_i_ds": [], "unlock_achieve_i_d": []},
                        {"box_i_d": 21, "item_i_d": 101, "item_count": 25, "relate_box_i_ds": [11], "unlock_achieve_i_d": [50001001]},
                        {"box_i_d": 12, "item_i_d": 101, "item_count": 25, "relate_box_i_ds": [11], "unlock_achieve_i_d": []}
                    ]
                }]
            },
            "stone_reward_quest_data": {
                "datas": [{"i_d": 1, "stone_reward_quest_data_group_info": [{"achieve_condition_i_d": 5004}]}]
            }
        }),
    );
    add(
        "data/BlessingTree.json",
        json!({
            "blessing_tree": {"datas": [{"i_d": 101, "blessing_tree_info_i_d": 101}]},
            "blessing_tree_info": {
                "datas": [{
                    "i_d": 101,
                    "blessing_tree_info_group_info": [
                        {"box_i_d": 1, "relate_box_i_d": 0, "item_i_d": 101, "item_count": 30, "reward_item_i_d": 102, "reward_item_count": 5},
                        {"box_i_d": 2, "relate_box_i_d": 1, "item_i_d": 101, "item_count": 40, "reward_item_i_d": 0, "reward_item_count": 0}
                    ]
                }]
            }
        }),
    );

    let manifest = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest), "m0_synthetic").unwrap())
}

#[tokio::test]
async fn exploration_chest_open_1745_uses_zero_based_scene_index() {
    use lh_application::handlers::ability_systems::{AbilitySystemsRepository, BadgePageRow};
    use lh_application::handlers::exploration::{CollectionItemRow, ExplorationRepository};
    use lh_application::ports::{Repository, UnitOfWork};

    let (dir, store) = setup_batch4_5().await;
    let mut tx = store.begin().await.unwrap();
    tx.upsert_collection(
        PlayerId(42),
        &CollectionItemRow {
            collection_type: 1,
            item_id: 3203,
            rewarded: false,
        },
    )
    .await
    .unwrap();
    use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
    tx.upsert_achieve(
        PlayerId(42),
        &AchieveRow {
            achieve_id: 50001001,
            count: 1,
            finished: true,
            finish_time: 1_700_000_000,
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.save_badge_page(
        PlayerId(42),
        &BadgePageRow {
            page_id: 1,
            is_rewarded: false,
            active_box_ids: vec![11, 21],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let moonstone: pb::AbilityBadgeListRsp = client
        .rpc(
            cmd::ABILITY_BADGE_LIST_REQ,
            cmd::ABILITY_BADGE_LIST_RSP,
            pb::AbilityBadgeListReq::default(),
        )
        .await;
    assert_eq!(moonstone.status, OK);
    assert_eq!(moonstone.ability_badge_pages[0].active_box_ids, [11, 21]);
    assert!(
        moonstone
            .ability_badge_achieves
            .iter()
            .any(|a| a.achieve_id == 50001001 && a.count == 1)
    );
    assert!(
        !moonstone
            .ability_badge_reward_achieve_ids
            .contains(&50001001)
    );
    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let request = pb::TreasureBoxOpenReq {
        loc_type: 0,
        box_type: 0,
        treasure_box_index: 0,
    };
    let opened: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            request,
        )
        .await;
    assert_eq!(opened.status, OK);
    assert!(opened.next_refresh_time > 1_000_000_000_000);
    assert!(!opened.items.is_empty());
    let _ = client.pack_notice().await;
    let repeated: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            request,
        )
        .await;
    assert_ne!(repeated.status, OK);
    let collected: pb::CollectingRsp = client
        .rpc(
            cmd::COLLECTING_REQ,
            cmd::COLLECTING_RSP,
            pb::CollectingReq { item_id: 3201 },
        )
        .await;
    assert_eq!(collected.status, OK);
    let file = pb::CollectingReq { item_id: 3202 };
    let pickup: pb::CollectingRsp = client
        .rpc(cmd::COLLECTING_REQ, cmd::COLLECTING_RSP, file)
        .await;
    assert_eq!(pickup.status, OK);
    assert_eq!(pickup.items[0].main_item.as_ref().unwrap().item_id, 3202);
    let _ = client.pack_notice().await;
    let reward_status = pb::RewardStatus::Reward as i32;
    assert_eq!(pickup.collections[0].item_map[&3202].status, reward_status);
    // Only the item just picked up: the client opens a panel for every entry.
    assert_eq!(pickup.collections[0].item_map.len(), 1);
    let replay: pb::CollectingRsp = client
        .rpc(cmd::COLLECTING_REQ, cmd::COLLECTING_RSP, file)
        .await;
    assert_eq!(replay.status, OK);
    assert!(replay.items.is_empty());
    for item_id in [3202, 3203] {
        let rsp: pb::CollectionRewardRsp = client
            .rpc(
                cmd::COLLECTION_REWARD_REQ,
                cmd::COLLECTION_REWARD_RSP,
                pb::CollectionRewardReq { item_id },
            )
            .await;
        assert_eq!(rsp.status, OK);
        assert!(rsp.items.is_empty());
        assert_eq!(rsp.collection_reward_data.unwrap().status, reward_status);
    }
    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let mut scene = notice.data.unwrap();
    assert_eq!(scene.collections[0].item_map[&3201].item_id, 3201);
    assert_eq!(scene.collections[0].item_map[&3202].status, reward_status);
    assert_eq!(scene.collections[0].item_map[&3203].status, reward_status);
    let chest = scene.treasure_boxes.pop().unwrap();
    assert_eq!(chest.next_refresh_time, opened.next_refresh_time);
    assert_eq!(
        (chest.index, chest.box_id, chest.state),
        (0, 151001, pb::TreasureBoxState::Open as i32)
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 3,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let scene3: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert!(scene3.data.unwrap().treasure_boxes.is_empty());
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let other: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            request,
        )
        .await;
    assert_eq!(other.status, OK);
    assert!(!other.items.is_empty());
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

pub(super) async fn setup_batch4_5() -> (tempfile::TempDir, SqliteStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save["characters"]["roster"].as_array_mut().unwrap() {
        c["appearance"] = json!({});
    }
    save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save["boot_projections"] = json!({
        "m1_boot_v1_2.ability_nodes": {"state": "known"}
    });
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (11_u32, 200_i64),
        (12, 1),
        (101, 5_000),
        (102, 500),
        (117, 2),
        (124, 150),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    (dir, store)
}

pub(super) async fn spawn_server(
    store: &SqliteStore,
    catalog: VerifiedCatalog,
    test_credential: Credential,
) -> (
    std::net::SocketAddr,
    CancellationToken,
    tokio::task::JoinHandle<()>,
) {
    spawn_with_namespace(store, catalog, test_credential, None).await
}

async fn spawn_with_namespace(
    store: &SqliteStore,
    catalog: VerifiedCatalog,
    test_credential: Credential,
    test_namespace: Option<&'static str>,
) -> (
    std::net::SocketAddr,
    CancellationToken,
    tokio::task::JoinHandle<()>,
) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    test_namespace,
                    credential: Some(test_credential),
                    catalog: Some(catalog),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });
    (address, shutdown, task)
}

#[tokio::test]
async fn batch4_combat_dungeon_abyss_bossrush_and_online_rejections() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = batch4_5_catalog(dir.path());
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // 1. FlagBattle & BattleEncounter (+ encounter achieve progress)
    let fb: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 6001,
                battle_state: 1,
                mission_type: 1,
            },
        )
        .await;
    assert_eq!(fb.status, OK);
    assert_eq!(fb.battle_data.unwrap().finish_times, 1);

    let enc: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 6101,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(enc.status, OK);
    let enc_info: pb::BattleEncounterInfoRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_INFO_REQ,
            cmd::BATTLE_ENCOUNTER_INFO_RSP,
            pb::BattleEncounterInfoReq {
                encounter_ids: vec![6101],
            },
        )
        .await;
    assert_eq!(enc_info.status, OK);
    assert_eq!(enc_info.encounters[0].state, 1);

    // 2. Dungeon lifecycle: View -> Enter -> Operate -> CharDead -> CharRevive -> MonsterDead -> Exit -> RepeatEnter -> Finish -> TaskReward -> StarReward -> Sweep
    let view0: pb::DungeonViewRsp = client
        .rpc(
            cmd::DUNGEON_VIEW_REQ,
            cmd::DUNGEON_VIEW_RSP,
            pb::DungeonViewReq { dungeon_id: 4001 },
        )
        .await;
    assert_eq!(view0.status, OK);
    assert_eq!(view0.dungeon_data.unwrap().dungeon_id, 4001);

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 4001,
                char1: 101,
                char2: 102,
                char3: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);

    let op0: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                bonus_type: 0,
            },
        )
        .await;
    assert_eq!(op0.status, OK);

    let dead: pb::CharacterDeadRsp = client
        .rpc(
            cmd::CHARACTER_DEAD_REQ,
            cmd::CHARACTER_DEAD_RSP,
            pb::CharacterDeadReq { character_id: 101 },
        )
        .await;
    assert_eq!(dead.status, OK);

    let revive: pb::CharacterReviveRsp = client
        .rpc(
            cmd::CHARACTER_REVIVE_REQ,
            cmd::CHARACTER_REVIVE_RSP,
            pb::CharacterReviveReq { character_id: 101 },
        )
        .await;
    assert_eq!(revive.status, OK);

    let mon: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 6201,
                monster_index: 1,
            },
        )
        .await;
    assert_eq!(mon.status, OK);
    assert!(mon.drop_item.is_none());

    let exit: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    assert_eq!(exit.status, OK);
    let ch_rsp: pb::ChangeSceneChannelRsp = client.next().await.decode_message().unwrap();
    assert_eq!((ch_rsp.status, ch_rsp.scene_id), (OK, exit.scene_id));
    let scene_back: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert_eq!(scene_back.status, OK);
    assert_eq!(scene_back.data.unwrap().scene_id, exit.scene_id);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let enter2: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 4001,
                char1: 101,
                char2: 102,
                char3: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter2.status, OK);

    let repeat: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                char2: 102,
                char3: 0,
            },
        )
        .await;
    assert_eq!(repeat.status, OK);

    let fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin.status, OK);
    // A win pays nothing by itself: the two buttons below do.
    assert_eq!(client.next().await.msg_id(), cmd::ACHIEVE_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::ACHIEVE_FINISH_NOTICE);

    let task_rw: pb::DungeonTaskFinishRewardRsp = client
        .rpc(
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            pb::DungeonTaskFinishRewardReq { dungeon_id: 4001 },
        )
        .await;
    assert_eq!(task_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let star_rw: pb::DungeonStarRewardRsp = client
        .rpc(
            cmd::DUNGEON_STAR_REWARD_REQ,
            cmd::DUNGEON_STAR_REWARD_RSP,
            pb::DungeonStarRewardReq { dungeon_id: 4001 },
        )
        .await;
    assert_eq!(star_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let sweep: pb::DungeonSweepRsp = client
        .rpc(
            cmd::DUNGEON_SWEEP_REQ,
            cmd::DUNGEON_SWEEP_RSP,
            pb::DungeonSweepReq { dungeon_id: 4001 },
        )
        .await;
    assert_eq!(sweep.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // CollapseFailReq (4700) returns explicit Fail
    let collapse: pb::CollapseFailRsp = client
        .rpc(
            cmd::COLLAPSE_FAIL_REQ,
            cmd::COLLAPSE_FAIL_RSP,
            pb::CollapseFailReq {},
        )
        .await;
    assert_eq!(collapse.status, pb::StatusCode::Fail as i32);

    // 3. Solo Abyss
    let abyss0: pb::AbyssInfoRsp = client
        .rpc(
            cmd::ABYSS_INFO_REQ,
            cmd::ABYSS_INFO_RSP,
            pb::AbyssInfoReq {},
        )
        .await;
    assert_eq!(abyss0.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::ACHIEVE_NOTICE);

    let team_upd: pb::AbyssTeamUpdateRsp = client
        .rpc(
            cmd::ABYSS_TEAM_UPDATE_REQ,
            cmd::ABYSS_TEAM_UPDATE_RSP,
            pb::AbyssTeamUpdateReq {
                dungeon_id: 4001,
                bonus_type: 0,
                abyss_team: Some(pb::Team {
                    char1: 101,
                    char2: 102,
                    char3: 0,
                }),
                team_index: 0,
            },
        )
        .await;
    assert_eq!(team_upd.status, OK);

    let team_sw: pb::AbyssTeamSwitchRsp = client
        .rpc(
            cmd::ABYSS_TEAM_SWITCH_REQ,
            cmd::ABYSS_TEAM_SWITCH_RSP,
            pb::AbyssTeamSwitchReq { bonus_type: 0 },
        )
        .await;
    assert_ne!(
        team_sw.status, OK,
        "a different active dungeon cannot switch Abyss teams"
    );

    {
        use lh_application::{
            handlers::combat_and_dungeon::{AbyssEntryRow, CombatDungeonRepository},
            ports::{Repository, UnitOfWork},
        };
        let mut tx = store.begin().await.unwrap();
        tx.upsert_abyss_entry(
            PlayerId(42),
            &AbyssEntryRow {
                season_id: 1,
                dungeon_id: 4001,
                best_star: 3,
                finish_time: 1000,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let abyss_rw: pb::AbyssQuestRewardRsp = client
        .rpc(
            cmd::ABYSS_QUEST_REWARD_REQ,
            cmd::ABYSS_QUEST_REWARD_RSP,
            pb::AbyssQuestRewardReq {
                season_id: 1,
                condition_id: 9001,
            },
        )
        .await;
    assert_eq!(abyss_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 4. Solo BossRush: one challenge with several teams, each character once, and 2701 after reopen
    let br_start: pb::BossRushStartChallengeRsp = client
        .rpc(
            cmd::BOSS_RUSH_START_CHALLENGE_REQ,
            cmd::BOSS_RUSH_START_CHALLENGE_RSP,
            pb::BossRushStartChallengeReq {
                season_id: 1001,
                stage_index: 0,
            },
        )
        .await;
    assert_eq!(br_start.status, OK);

    let br_enter: pb::BossRushEnterStageRsp = client
        .rpc(
            cmd::BOSS_RUSH_ENTER_STAGE_REQ,
            cmd::BOSS_RUSH_ENTER_STAGE_RSP,
            pb::BossRushEnterStageReq {
                season_id: 1001,
                characters: vec![101],
            },
        )
        .await;
    assert_eq!(br_enter.status, OK);

    let br_battle: pb::BossRushStartBattleRsp = client
        .rpc(
            cmd::BOSS_RUSH_START_BATTLE_REQ,
            cmd::BOSS_RUSH_START_BATTLE_RSP,
            pb::BossRushStartBattleReq { season_id: 1001 },
        )
        .await;
    assert_eq!(br_battle.status, OK);

    let rejected: pb::BossRushLeaveStageRsp = client
        .rpc(
            cmd::BOSS_RUSH_LEAVE_STAGE_REQ,
            cmd::BOSS_RUSH_LEAVE_STAGE_RSP,
            pb::BossRushLeaveStageReq {
                season_id: 1001,
                win: true,
                total_damage_hp: 100_000,
                battle_info: Some(pb::BossRushStageBattleInfo {
                    stage_index: 1,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_ne!(rejected.status, OK, "another stage");
    tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    let br_leave: pb::BossRushLeaveStageRsp = client
        .rpc(
            cmd::BOSS_RUSH_LEAVE_STAGE_REQ,
            cmd::BOSS_RUSH_LEAVE_STAGE_RSP,
            pb::BossRushLeaveStageReq {
                season_id: 1001,
                win: true,
                total_damage_hp: 100_000,
                battle_info: Some(pb::BossRushStageBattleInfo {
                    stage_index: 0,
                    trigger_id: 4001,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(br_leave.status, OK);
    assert_eq!(br_leave.stage_best_score, 100_000);

    // The won challenge is over, so character 101 may fight again, but once per challenge.
    let br_start1: pb::BossRushStartChallengeRsp = client
        .rpc(
            cmd::BOSS_RUSH_START_CHALLENGE_REQ,
            cmd::BOSS_RUSH_START_CHALLENGE_RSP,
            pb::BossRushStartChallengeReq {
                season_id: 1001,
                stage_index: 1,
            },
        )
        .await;
    assert_eq!(br_start1.status, OK);

    let br_again: pb::BossRushEnterStageRsp = client
        .rpc(
            cmd::BOSS_RUSH_ENTER_STAGE_REQ,
            cmd::BOSS_RUSH_ENTER_STAGE_RSP,
            pb::BossRushEnterStageReq {
                season_id: 1001,
                characters: vec![101],
            },
        )
        .await;
    assert_eq!(br_again.status, OK);

    let br_term: pb::BossRushTerminateChallengeRsp = client
        .rpc(
            cmd::BOSS_RUSH_TERMINATE_CHALLENGE_REQ,
            cmd::BOSS_RUSH_TERMINATE_CHALLENGE_RSP,
            pb::BossRushTerminateChallengeReq { season_id: 1001 },
        )
        .await;
    assert_eq!(br_term.status, OK);

    let br_rw: pb::BossRushQuestRewardRsp = client
        .rpc(
            cmd::BOSS_RUSH_QUEST_REWARD_REQ,
            cmd::BOSS_RUSH_QUEST_REWARD_RSP,
            pb::BossRushQuestRewardReq {
                season_id: 1001,
                achieve_id: 9101,
            },
        )
        .await;
    assert_eq!(br_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 5. Unavailable online RPCs return Fail. Challenge browsing can read the local cache.
    let check_fail = |rsp_status: i32| assert_eq!(rsp_status, pb::StatusCode::Fail as i32);
    let r: pb::ChallengeFriendRankRsp = client
        .rpc(
            cmd::CHALLENGE_FRIEND_RANK_REQ,
            cmd::CHALLENGE_FRIEND_RANK_RSP,
            pb::ChallengeFriendRankReq::default(),
        )
        .await;
    assert_eq!(r.status, OK);
    assert!(r.rank_info.is_empty());
    assert!(r.self_challenge.unwrap().challenge_infos.is_empty());
    let r: pb::AbyssFriendRankRsp = client
        .rpc(
            cmd::ABYSS_FRIEND_RANK_REQ,
            cmd::ABYSS_FRIEND_RANK_RSP,
            pb::AbyssFriendRankReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamCreateRsp = client
        .rpc(
            cmd::MP_TEAM_CREATE_REQ,
            cmd::MP_TEAM_CREATE_RSP,
            pb::MpTeamCreateReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpSwapCharacterRsp = client
        .rpc(
            cmd::MP_SWAP_CHARACTER_REQ,
            cmd::MP_SWAP_CHARACTER_RSP,
            pb::MpSwapCharacterReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpBeaconActionRsp = client
        .rpc(
            cmd::MP_BEACON_ACTION_REQ,
            cmd::MP_BEACON_ACTION_RSP,
            pb::MpBeaconActionReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamGameModeChangeRsp = client
        .rpc(
            cmd::MP_TEAM_GAME_MODE_CHANGE_REQ,
            cmd::MP_TEAM_GAME_MODE_CHANGE_RSP,
            pb::MpTeamGameModeChangeReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamInfoRsp = client
        .rpc(
            cmd::MP_TEAM_INFO_REQ,
            cmd::MP_TEAM_INFO_RSP,
            pb::MpTeamInfoReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpGameStartRsp = client
        .rpc(
            cmd::MP_GAME_START_REQ,
            cmd::MP_GAME_START_RSP,
            pb::MpGameStartReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamRenameRsp = client
        .rpc(
            cmd::MP_TEAM_RENAME_REQ,
            cmd::MP_TEAM_RENAME_RSP,
            pb::MpTeamRenameReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamInviteRsp = client
        .rpc(
            cmd::MP_TEAM_INVITE_REQ,
            cmd::MP_TEAM_INVITE_RSP,
            pb::MpTeamInviteReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamJoinRsp = client
        .rpc(
            cmd::MP_TEAM_JOIN_REQ,
            cmd::MP_TEAM_JOIN_RSP,
            pb::MpTeamJoinReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamQuitRsp = client
        .rpc(
            cmd::MP_TEAM_QUIT_REQ,
            cmd::MP_TEAM_QUIT_RSP,
            pb::MpTeamQuitReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamKickMemberRsp = client
        .rpc(
            cmd::MP_TEAM_KICK_MEMBER_REQ,
            cmd::MP_TEAM_KICK_MEMBER_RSP,
            pb::MpTeamKickMemberReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpTeamDismissRsp = client
        .rpc(
            cmd::MP_TEAM_DISMISS_REQ,
            cmd::MP_TEAM_DISMISS_RSP,
            pb::MpTeamDismissReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpBeaconPlayerReadyRsp = client
        .rpc(
            cmd::MP_BEACON_PLAYER_READY_REQ,
            cmd::MP_BEACON_PLAYER_READY_RSP,
            pb::MpBeaconPlayerReadyReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpPlayRoomEventRsp = client
        .rpc(
            cmd::MP_PLAY_ROOM_EVENT_REQ,
            cmd::MP_PLAY_ROOM_EVENT_RSP,
            pb::MpPlayRoomEventReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpPlayRoomReadyRsp = client
        .rpc(
            cmd::MP_PLAY_ROOM_READY_REQ,
            cmd::MP_PLAY_ROOM_READY_RSP,
            pb::MpPlayRoomReadyReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpPlayRoomRewardInfoRsp = client
        .rpc(
            cmd::MP_PLAY_ROOM_REWARD_INFO_REQ,
            cmd::MP_PLAY_ROOM_REWARD_INFO_RSP,
            pb::MpPlayRoomRewardInfoReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::MpPlayRoomExitRsp = client
        .rpc(
            cmd::MP_PLAY_ROOM_EXIT_REQ,
            cmd::MP_PLAY_ROOM_EXIT_RSP,
            pb::MpPlayRoomExitReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::AbyssAllServerRankRsp = client
        .rpc(
            cmd::ABYSS_ALL_SERVER_RANK_REQ,
            cmd::ABYSS_ALL_SERVER_RANK_RSP,
            pb::AbyssAllServerRankReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::BossRushFriendRankRsp = client
        .rpc(
            cmd::BOSS_RUSH_FRIEND_RANK_REQ,
            cmd::BOSS_RUSH_FRIEND_RANK_RSP,
            pb::BossRushFriendRankReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::BossRushFriendDetailRsp = client
        .rpc(
            cmd::BOSS_RUSH_FRIEND_DETAIL_REQ,
            cmd::BOSS_RUSH_FRIEND_DETAIL_RSP,
            pb::BossRushFriendDetailReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GomokuOnlinePlayerReadyRsp = client
        .rpc(
            cmd::GOMOKU_ONLINE_PLAYER_READY_REQ,
            cmd::GOMOKU_ONLINE_PLAYER_READY_RSP,
            pb::GomokuOnlinePlayerReadyReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GomokuOnlinePlayerWatchRsp = client
        .rpc(
            cmd::GOMOKU_ONLINE_PLAYER_WATCH_REQ,
            cmd::GOMOKU_ONLINE_PLAYER_WATCH_RSP,
            pb::GomokuOnlinePlayerWatchReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GetGomokuOnlineChessboardRsp = client
        .rpc(
            cmd::GET_GOMOKU_ONLINE_CHESSBOARD_REQ,
            cmd::GET_GOMOKU_ONLINE_CHESSBOARD_RSP,
            pb::GetGomokuOnlineChessboardReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GomokuOnlinePlayerPlaceStoneRsp = client
        .rpc(
            cmd::GOMOKU_ONLINE_PLAYER_PLACE_STONE_REQ,
            cmd::GOMOKU_ONLINE_PLAYER_PLACE_STONE_RSP,
            pb::GomokuOnlinePlayerPlaceStoneReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GomokuOnlinePlayerLeaveRsp = client
        .rpc(
            cmd::GOMOKU_ONLINE_PLAYER_LEAVE_REQ,
            cmd::GOMOKU_ONLINE_PLAYER_LEAVE_RSP,
            pb::GomokuOnlinePlayerLeaveReq::default(),
        )
        .await;
    check_fail(r.status);
    let r: pb::GomokuOnlinePlayerStartPlayRsp = client
        .rpc(
            cmd::GOMOKU_ONLINE_PLAYER_START_PLAY_REQ,
            cmd::GOMOKU_ONLINE_PLAYER_START_PLAY_RSP,
            pb::GomokuOnlinePlayerStartPlayReq::default(),
        )
        .await;
    check_fail(r.status);

    // Reopen SQLite and verify BossRush 2701 boot overlay + Dungeon + Abyss persistence
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let catalog2 = batch4_5_catalog(dir.path());
    let (addr2, shutdown2, task2) = spawn_server(&reopened, catalog2, credential()).await;
    let (mut client2, _, _, _, _) = boot_client(addr2).await;

    let br2: pb::BossRushInfoRsp = client2
        .rpc(
            cmd::BOSS_RUSH_INFO_REQ,
            cmd::BOSS_RUSH_INFO_RSP,
            pb::BossRushInfoReq { season_id: 1001 },
        )
        .await;
    assert_eq!(br2.status, OK);
    let info = br2.info.expect("BossRush season 1001 overlaid");
    assert_eq!(info.best_total_score, 100_000);
    assert_eq!(info.current_stage_index, -1);
    assert!(info.used_characters.is_empty(), "no challenge is running");
    assert_eq!(info.stage_infos[0].teams[0].characters, vec![101]);

    let view2: pb::DungeonViewRsp = client2
        .rpc(
            cmd::DUNGEON_VIEW_REQ,
            cmd::DUNGEON_VIEW_RSP,
            pb::DungeonViewReq { dungeon_id: 4001 },
        )
        .await;
    assert_eq!(view2.status, OK);
    assert_eq!(view2.dungeon_data.as_ref().unwrap().finish_times, 1);
    assert_eq!(view2.dungeon_data.unwrap().star_reward, 1);

    let abyss2: pb::AbyssInfoRsp = client2
        .rpc(
            cmd::ABYSS_INFO_REQ,
            cmd::ABYSS_INFO_RSP,
            pb::AbyssInfoReq {},
        )
        .await;
    assert_eq!(abyss2.status, OK);
    assert!(!abyss2.abyss_info.unwrap().season_info.is_empty());

    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    reopened.close().await;
}

/// Gives a small catalog the tables of the common chests, in the shape of the game's own: gold, two pools
/// of armor, one of weapons and three of materials, filled from the items the catalog already has.
/// Gear needs to have been owned before, so each test decides what its chests can hold.
pub(super) fn add_world_chests(cat_dir: &Path, files: &mut serde_json::Map<String, Value>) {
    let read = |rel: &str| -> Value {
        fs::read(cat_dir.join(rel))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_else(|| json!({}))
    };
    let items = read("data/Item.json");
    let of_tag = |tag: u64, owned: bool| -> Vec<Value> {
        items["item"]["datas"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|item| item["new_bag_item_tag"] == tag)
            .map(|item| {
                let id = &item["i_d"];
                let mut spec = json!({"item_i_d": id, "item_min_count": 1, "item_max_count": 1});
                if owned {
                    spec["need_items"] = json!([id]);
                }
                spec
            })
            .collect()
    };
    let gold: Vec<Value> = (1..=9)
        .map(|n| json!({"item_i_d": 101, "item_min_count": n * 10, "item_max_count": n * 10}))
        .collect();
    let mut reward = read("data/Reward.json");
    let mut push = |table: &str, row: Value| {
        let rows = &mut reward[table]["datas"];
        if rows.is_null() {
            *rows = json!([]);
        }
        rows.as_array_mut().unwrap().push(row);
    };
    for (id, pool) in [
        (990_001, gold),
        (990_002, of_tag(3, true)),
        (990_003, of_tag(2, true)),
        (990_004, of_tag(8, false)),
    ] {
        push(
            "reward_item_pool",
            json!({"i_d": id, "reward_item_pool_group": pool}),
        );
    }
    let links = [
        990_001, 990_002, 990_002, 990_003, 990_004, 990_004, 990_004,
    ]
    .map(|id| json!({"reward_pool_group_i_d": id}));
    push(
        "reward_pool",
        json!({"i_d": 990_000, "reward_pool_group": links}),
    );
    for id in [
        1_012_010, 1_022_010, 1_032_010, 1_042_010, 1_052_010, 1_512_010, 1_522_010,
    ] {
        push(
            "world_level_pool",
            json!({"i_d": id, "world_level_pool_group": [{"pool_i_d": 990_000}]}),
        );
    }
    let bytes = serde_json::to_vec(&reward).unwrap();
    fs::write(cat_dir.join("data/Reward.json"), &bytes).unwrap();
    files.insert(
        "data/Reward.json".to_owned(),
        json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
    );
}

pub(super) fn build_exploration_test_catalog(
    dir: &Path,
    name: &str,
    entries: Vec<(&str, Value)>,
) -> VerifiedCatalog {
    let base_dir = dir.join("batch4_5_catalog");
    if !base_dir.exists() {
        let _ = batch4_5_catalog(dir);
    }
    let cat_dir = dir.join(name);
    let _ = fs::remove_dir_all(&cat_dir);
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(base_dir.join(MANIFEST)).unwrap()).unwrap();
    let files = manifest["files"].as_object_mut().unwrap();
    for key in files.keys() {
        let src = base_dir.join(key);
        let dst = cat_dir.join(key);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::copy(src, dst).unwrap();
    }
    for (rel, value) in entries {
        let bytes = serde_json::to_vec(&value).unwrap();
        let dst = cat_dir.join(rel);
        if let Some(p) = dst.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(&dst, &bytes).unwrap();
        files.insert(
            rel.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    }
    add_world_chests(&cat_dir, files);
    manifest["file_count"] = json!(files.len());
    let mbytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(cat_dir.join(MANIFEST), &mbytes).unwrap();
    VerifiedCatalog(lh_catalog::Catalog::load(&cat_dir, &sha256(&mbytes), "m0_synthetic").unwrap())
}

#[tokio::test]
async fn world_chest_modal_single_pick_pick_all_and_temp_pack_relog_persistence() {
    use lh_application::{
        handlers::exploration::ExplorationRepository,
        ports::{Repository, UnitOfWork},
    };
    let (dir, store) = setup_batch4_5().await;
    {
        let mut tx = store.begin().await.unwrap();
        tx.record_collected_item(PlayerId(42), 1_101_301)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let chests: Vec<Value> = (0..20)
        .map(|index| json!({"Index": index, "ID": 151001}))
        .collect();
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Player_Energy_Max_Count", "values": ["600"]},
                {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                {"key": "Player_BattleBag_Max_Count", "values": ["30"]},
                {"key": "Player_Level_Max", "values": ["50"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [
                {"i_d": 1, "scene_name": "s1", "new_scene_type": 1},
                {"i_d": 1001, "scene_name": "snow", "new_scene_type": 1},
                {"i_d": 9999, "scene_name": "garden", "new_scene_type": 2}
            ]}}),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 102, "quality": 4, "new_bag_item_tag": 9},
                    {"i_d": 2070, "quality": 2, "stack_count": 50, "new_bag_item_tag": 8},
                    {"i_d": 1101301, "quality": 3, "new_bag_item_tag": 2}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 2, "new_tag": 2, "in_battle_bag": true},
                    {"i_d": 8, "new_tag": 8, "in_battle_bag": true},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/Weapon.json",
            json!({
                "weapon": {"datas": [
                    {"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1},
                    {"i_d": 678, "new_weapon_system_type": 7, "weapon_property_i_d": 1},
                    {"i_d": 1101301, "new_weapon_system_type": 1, "weapon_property_i_d": 1}
                ]},
                "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [{"min_level": 1, "max_level": 10, "min_attack": 10, "min_damage_balance": 0.5, "min_critical_ratio": 0.05}]}]},
                "weapon_strengthen": {"datas": []},
                "weapon_disassemble": {"datas": []}
            }),
        ),
        (
            "data/Armor.json",
            json!({
                "armor": {"datas": [
                    {"i_d": 679, "new_equip_type": 3, "armor_property_i_d": 1},
                    {"i_d": 681, "new_equip_type": 2, "armor_property_i_d": 1}
                ]},
                "armor_property": {"datas": []},
                "armor_strengthen": {"datas": []},
                "armor_disassemble": {"datas": []}
            }),
        ),
        (
            "data/TreasureBox.json",
            json!({
                "treasure_box": {"datas": [{"i_d": 151001, "relate_i_d": 151001, "new_treasure_box_type": 1}]},
                "collection_treasure_box": {"datas": [{"i_d": 151001, "refresh_time": [0]}]}
            }),
        ),
        (
            "data/Reward.json",
            json!({"reward_pool": {"datas": []}, "reward_item_pool": {"datas": []}}),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({"Scenes": [
                {"ID": 9999, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                {"ID": 1001, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}], "CollectionTreasureInfos": chests}
            ]}),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "chest_temp_pack", entries.clone());
    let catalog2 = build_exploration_test_catalog(dir.path(), "chest_temp_pack_relog", entries);

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // 1. Open chest -> modal loot (TempStorageArea=2), NO PackNotice yet
    // A chest may hold no weapon, and this test needs one: take the first that does.
    let mut index = 0;
    let opened = loop {
        let opened: pb::TreasureBoxOpenRsp = client
            .rpc(
                cmd::TREASURE_BOX_OPEN_REQ,
                cmd::TREASURE_BOX_OPEN_RSP,
                pb::TreasureBoxOpenReq {
                    loc_type: 0,
                    box_type: 0,
                    treasure_box_index: index,
                },
            )
            .await;
        assert_eq!(opened.status, OK);
        if opened.items[0].main_item.as_ref().unwrap().item_id == 1101301 {
            break opened;
        }
        index += 1;
    };
    let total = opened.items.len();
    assert!(
        (2..=3).contains(&total),
        "expected 2 or 3 modal items, got {total}"
    );
    let has_toy = total == 3;
    assert!(
        opened
            .items
            .iter()
            .all(|d| d.pack_type == pb::item_detail::PackType::TempStorageArea as i32)
    );

    // 2. Single 拾取 (pick_index = 0, weapon) -> routes to TempPack (1)
    let pick0: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 0,
                box_index: index,
                pick_index: 0,
            },
        )
        .await;
    assert_eq!(pick0.status, OK);
    assert_eq!(pick0.items.len(), 1);
    assert_eq!(
        pick0.items[0].pack_type,
        pb::item_detail::PackType::TempPack as i32
    );
    let notice0 = client.pack_notice().await;
    assert_eq!(
        notice0.items[0].pack_type,
        pb::item_detail::PackType::TempPack as i32
    );
    assert_eq!(
        notice0.items[0].main_item.as_ref().unwrap().temp_pack_index,
        0
    );

    // 3. Re-enter scene before pick-all -> chest still shows remaining unpicked items.
    let enter2: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter2.status, OK);
    let scene_notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let boxes = scene_notice.data.unwrap().treasure_boxes;
    let tbox = boxes.iter().find(|b| b.index == index).unwrap();
    assert_eq!(tbox.state, pb::TreasureBoxState::Close as i32);
    assert_eq!(tbox.rewards.len(), total - 1);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // 4. 拾取全部 (pick_index = -1) -> Material goes to TempPack and gold to Inventory.
    let pick_all: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 0,
                box_index: index,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(pick_all.status, OK);
    assert_eq!(pick_all.items.len(), total - 1);
    let notice_all = client.pack_notice().await;
    if has_toy {
        assert!(notice_all.items.iter().any(|d| d.pack_type
            == pb::item_detail::PackType::TempPack as i32
            && d.main_item.as_ref().unwrap().item_id == 2070
            && d.main_item.as_ref().unwrap().temp_pack_index == 1));
    }
    assert!(notice_all.items.iter().any(|d| d.pack_type
        == pb::item_detail::PackType::Inventory as i32
        && d.main_item.as_ref().unwrap().item_id == 101));

    // 5. Sort TempPack -> confirms dynamic max_size >= 30
    let sorted: pb::TempPackSortRsp = client
        .rpc(
            cmd::TEMP_PACK_SORT_REQ,
            cmd::TEMP_PACK_SORT_RSP,
            pb::TempPackSortReq {},
        )
        .await;
    assert_eq!(sorted.status, OK);
    let expected_tp = if has_toy { 2 } else { 1 };
    let tp = sorted.temp_pack.unwrap();
    assert_eq!(tp.max_size, 30);
    assert_eq!(tp.item_infos.len(), expected_tp);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();

    // 6. Relog -> boot PACK_NOTICE hydrates TempPack items cleanly with temp_pack_max_size == 0
    let (addr2, shutdown2, task2) = spawn_server(&store, catalog2, credential()).await;
    let (_client2, _, _, packs2, _) = boot_client(addr2).await;
    let temp_boot_items: Vec<_> = packs2
        .iter()
        .flat_map(|p| {
            assert_eq!(p.temp_pack_max_size, 0);
            p.items.iter()
        })
        .filter(|d| d.pack_type == pb::item_detail::PackType::TempPack as i32)
        .collect();
    assert_eq!(temp_boot_items.len(), expected_tp);

    shutdown2.cancel();
    task2.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn scenic_spot_open_updates_1016_and_1872_in_unison() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "scenic_unified",
        vec![
            (
                "data/GlobalConfig.json",
                json!({"config": {"datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_Level_Max", "values": ["50"]}
                ]}}),
            ),
            (
                "data/Scene.json",
                json!({
                    "scene": {"datas": [
                        {"i_d": 1, "scene_name": "s1", "new_scene_type": 1},
                        {"i_d": 1001, "scene_name": "snow", "new_scene_type": 1, "progress_i_d": 1001},
                        {"i_d": 9999, "scene_name": "garden", "new_scene_type": 2}
                    ]},
                    "scene_progress": {"datas": [
                        {"i_d": 1001, "scene_progress_info": [{"new_progress_type": 12, "total": 1}, {"total": 1}]}
                    ]}
                }),
            ),
            (
                "data/Area.json",
                json!({
                    "area_data": {"datas": [{"i_d": 1001, "area_data_group": [{"area_i_d": 1001001, "relevance_pool_i_d": 1001001}]}]},
                    "area_relation_data": {"datas": [{"i_d": 1001001, "area_relation_data_group": [{"scenic_i_d": 91001}]}]}
                }),
            ),
            (
                "data/Scenic.json",
                json!({"scenic": {"datas": [{"i_d": 91001, "first_reward_i_d": 202, "guide_voice": 555}]}}),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": [{"i_d": 202, "reward_pool_group": [{"reward_pool_group_i_d": 202}]}]},
                    "reward_item_pool": {"datas": [{"i_d": 202, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 20}]}]}
                }),
            ),
            (
                "data/Item.json",
                json!({"item": {"datas": [{"i_d": 102, "new_bag_item_tag": 9}]}}),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({"Scenes": [{"ID": 9999, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]}, {"ID": 1001, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]}]}),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    let rsp: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 91001,
                battle_state: 0,
                mission_type: pb::EMissionType::ScenicSpot as i32,
            },
        )
        .await;
    assert_eq!(rsp.status, OK);
    let bd = rsp.battle_data.unwrap();
    assert_eq!(
        (bd.battle_id, bd.state, bd.r#type, bd.voice_id),
        (91001, 1, 1, 555)
    );
    let _ = client.pack_notice().await;

    let proc_list: pb::SceneProcessListRsp = client
        .rpc(
            cmd::SCENE_PROCESS_LIST_REQ,
            cmd::SCENE_PROCESS_LIST_RSP,
            pb::SceneProcessListReq {},
        )
        .await;
    assert_eq!(
        proc_list.scene_process_list,
        vec![pb::SceneProcess {
            scene_id: 1001,
            process: 1
        }]
    );

    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let flags = notice.data.unwrap().flags;
    assert_eq!(flags.len(), 1);
    assert_eq!(
        (flags[0].battle_id, flags[0].state, flags[0].r#type),
        (91001, 1, 1)
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn pinned_cn_nov25_battle_bag_49_and_unified_exploration_parity() {
    use lh_application::boot::{compute_scene_process, provable_exploration_plan};
    use lh_application::canonical::ImportRepository;
    use lh_application::handlers::exploration::{CollectionItemRow, ExplorationRepository};
    use lh_application::ports::{Repository, UnitOfWork};

    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    // 1. Verify exact AnhDat_Canonical MoonStone capacity: Base 30 + Ability 0 + MoonStone +19 = 49
    let pages = vec![
        (1, vec![38, 39, 40]),
        (2, vec![38, 39, 40]),
        (3, vec![38, 39, 40]),
        (5, vec![38]),
        (1001, vec![34]),
        (1002, vec![35]),
        (1003, vec![31]),
    ];
    assert_eq!(catalog.battle_bag_max_capacity(&[], &pages), 49);

    // 2. Verify Garden 9999 & Snowdome 1001 schemas
    assert_eq!(catalog.scene_collection_items(9999).len(), 57);
    let snow = catalog.scene_exploration_schema(1001).unwrap();
    assert_eq!(
        (
            snow.areas.len(),
            snow.scenics.len(),
            snow.challenges.len(),
            snow.riddles.len(),
            snow.collections.len(),
            snow.catalog_total
        ),
        (4, 3, 4, 6, 212, 229)
    );

    // 3. Seed temporary DB and verify provable backfill + non-fabrication + 1016==1872 parity
    let (_dir, store) = setup_batch4_5().await;
    let player = PlayerId(42);
    let all_snow_cols: Vec<u32> = snow.collections.keys().copied().collect();
    let mut col_ids = all_snow_cols.clone();
    let garden_cols = catalog.scene_collection_items(9999);
    col_ids.extend(garden_cols.keys().copied());
    let s4 = catalog.scene_exploration_schema(4).unwrap();
    col_ids.extend(s4.collections.keys().copied().take(174));
    let mut tx = store.begin().await.unwrap();
    tx.insert_retained(
        player,
        &[
            (
                "m1_boot_v1_2.scene_process",
                json!({
                    "state": "known",
                    "sceneProcessList": [
                        {"sceneId": 100, "process": 8},
                        {"sceneId": 1, "process": 440},
                        {"sceneId": 2, "process": 799},
                        {"sceneId": 4, "process": 178},
                        {"sceneId": 1001, "process": 229},
                        {"sceneId": 1003, "process": 28},
                        {"sceneId": 9999, "process": 57}
                    ]
                }),
            ),
            ("m1_boot_v1_2.collected_items", json!({"itemIds": col_ids})),
            (
                "m1_boot_v1_2.ability_badges",
                json!({
                    "state": "known",
                    "abilityBadgePages": [],
                    "abilityBadgeAchieves": [
                        {"achieveId": 50101070, "count": 4},
                        {"achieveId": 50201101, "count": 16},
                        {"achieveId": 55301101, "count": 2},
                        {"achieveId": 55101121, "count": 4}
                    ],
                    "abilityBadgeRewardAchieveIds": []
                }),
            ),
            (
                "m1_boot_v1_2.achievement_groups",
                json!({"state": "known", "groups": {}}),
            ),
        ]
        .into_iter()
        .collect(),
    )
    .await
    .unwrap();
    for (&id, &col_type) in snow.collections.iter().chain(garden_cols.iter()) {
        tx.upsert_collection(
            player,
            &CollectionItemRow {
                collection_type: col_type,
                item_id: id,
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();

    let plan = provable_exploration_plan(&catalog);
    store
        .backfill_provable_exploration(player, &plan)
        .await
        .unwrap();
    let snap = store.load_unified_exploration(player).await.unwrap();

    assert_eq!(compute_scene_process(&catalog, &snap, 1001), 229);
    assert_eq!(compute_scene_process(&catalog, &snap, 9999), 57);

    // Snowdome 1001 category counts
    assert_eq!(
        snow.areas
            .iter()
            .filter(|id| snap
                .areas
                .iter()
                .any(|a| a.0 == **id && a.1 == 1 && a.2 == 1))
            .count(),
        4
    );
    assert_eq!(
        snow.scenics
            .iter()
            .filter(|id| snap
                .flags
                .iter()
                .any(|f| f.0 == **id && f.2 == 1 && f.1 == 1))
            .count(),
        3
    );

    // Scene 2 16/16 areas proved by 50201101, Scene 1003 2/2 areas proved by 55301101
    let s2 = catalog.scene_exploration_schema(2).unwrap();
    assert_eq!(
        s2.areas
            .iter()
            .filter(|id| snap
                .areas
                .iter()
                .any(|a| a.0 == **id && a.1 == 1 && a.2 == 1))
            .count(),
        16
    );
    let s1003 = catalog.scene_exploration_schema(1003).unwrap();
    assert_eq!(
        s1003
            .areas
            .iter()
            .filter(|id| snap
                .areas
                .iter()
                .any(|a| a.0 == **id && a.1 == 1 && a.2 == 1))
            .count(),
        2
    );

    // Partial unobserved Scene 4 non-collection nodes must NOT be fabricated
    assert_eq!(
        s4.scenics
            .iter()
            .filter(|id| snap.flags.iter().any(|f| f.0 == **id))
            .count(),
        0
    );

    store.close().await;
}

#[tokio::test]
async fn cp4_transfers_between_preserved_public_maps_and_home() {
    let (dir, store) = setup_batch4_5().await;
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    for scene_id in [1, 2, 1001, 9999] {
        let switched: pb::ChangeSceneChannelRsp = client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id,
                    target_player_label: 8150155,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!((switched.status, switched.scene_id), (OK, scene_id));
        let frame = client.next().await;
        assert_eq!(frame.msg_id(), cmd::SCENE_DATA_NOTICE);
        let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
        let data = notice.data.unwrap();
        assert_eq!(data.scene_id, scene_id);
        if scene_id == 1 {
            let lead = data.players[0]
                .team
                .as_ref()
                .unwrap()
                .char1
                .as_ref()
                .unwrap();
            let pos = lead.pos.as_ref().unwrap();
            let scale = 10_f64.powi(pos.decimal_places as i32);
            assert_eq!(
                [pos.x, pos.y, pos.z].map(|value| f64::from(value) / scale),
                [12., 34., 56.]
            );
        }
        if crate::m1::initial_scene_sync(&data).is_some() {
            assert_eq!(
                client.next().await.msg_id(),
                cmd::SERVER_SCENE_SYNC_DATA_NOTICE
            );
        }
    }
    let missing_asset: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 4,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(missing_asset.status, pb::StatusCode::SceneNotUnlock as i32);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn wave2e_scene_enter_projects_gather_usage() {
    let (dir, store) = setup_batch4_5().await;
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, home) = boot_client(addr).await;
    assert_eq!(home.gather_limits.len(), 2);
    assert!(home.gather_limits.iter().all(|limit| {
        limit.gather_num == 0 && limit.gather_limit_num == 0 && limit.lucky_gather_limit_num == 0
    }));
    let switched: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(switched.status, OK);
    let notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let scene = notice.data.unwrap();
    assert_eq!(scene.current_gather_group_id, 1);
    assert_eq!(scene.gather_limits[0].gather_limit_num, 0);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn wave2e_travel_decodes_native_pose_in_hundredths() {
    let (dir, store) = setup_batch4_5().await;
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let switched: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                pos: Some(pb::Vector3 {
                    x: 1250,
                    y: -75,
                    z: 300,
                    ..Default::default()
                }),
                rot: Some(pb::Vector3 {
                    y: 9000,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(switched.status, OK);
    let pose = store.scene_pose(PlayerId(42), 1).await.unwrap();
    assert_eq!(pose.position(), Some([12.5, -0.75, 3.]));
    assert_eq!(pose.yaw(), Some(90.));
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn wave2e_garden_furniture_boot_and_reentry_use_native_coordinates() {
    let (dir, store) = setup_batch4_5().await;
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, home) = boot_client(addr).await;
    let assert_placement = |scene: pb::SceneData| {
        let furniture = scene.scene_garden_data.unwrap().garden_furniture_info_map;
        assert_eq!(furniture.len(), 1);
        let entry = &furniture[&1];
        let pos = entry.pos.as_ref().unwrap();
        let rot = entry.rotation.as_ref().unwrap();
        assert_eq!(
            (entry.furniture_id, entry.furniture_item_id, entry.layer_num),
            (1, 31_000, 2)
        );
        assert_eq!([pos.x, pos.y, pos.z], [50, 200, 300]);
        assert_eq!([rot.x, rot.y, rot.z], [0, 150, 0]);
    };
    assert_placement(home);
    let switched: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(switched.status, OK);
    let notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert_placement(notice.data.unwrap());
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn cp4b_seeded_life_and_travel_keep_saved_quest_progress() {
    use lh_application::{
        ProvisionPlayer, boot,
        canonical::seed_profile,
        handlers::progression::{ProgressionRepository, QuestConditionRow, QuestRow},
        ports::{OsUidRandom, Repository, UnitOfWork},
    };
    use lh_types::UidTier;

    let dir = tempfile::tempdir().unwrap();
    let catalog = batch4_5_catalog(dir.path());
    let store = SqliteStore::open(&dir.path().join("fresh.sqlite3"), 1)
        .await
        .unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let profile = seed_profile(
        &store,
        &catalog.0,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 30114,
            sdk_uid: "cp4-seeded-fixture".into(),
            player: PlayerId(11),
            name: "CP4Fresh".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    assert!(
        store
            .is_seeded_standard_profile(profile.id())
            .await
            .unwrap()
    );
    let mut main = pb::PlayerMainDataRsp::default();
    let access = crate::m1::seeded_play_access(&catalog.0, &mut main);
    assert_eq!(main.unlock_functions, vec![100_000_011]);
    assert_eq!(
        access.quests.iter().map(|q| q.quest_id).collect::<Vec<_>>(),
        [100_021, 100_022, 100_023]
    );
    for kind in 1..=6 {
        let boot::Reply::GetLifeInfoRsp(life) =
            boot::read(&store, &catalog.0, profile.id(), boot::Query::Life(kind))
                .await
                .unwrap()
        else {
            panic!("unexpected life response");
        };
        assert_eq!(life.life_base_info.unwrap().life_type, kind);
        assert_eq!(life.life_skill.unwrap().life_type, kind);
    }
    let mut tx = store.begin().await.unwrap();
    tx.upsert_quest(
        profile.id(),
        &QuestRow {
            quest_id: 100_022,
            quest_type: pb::EQuestType::MainQuest as i32,
            status: pb::QuestStatus::Finish as i32,
            complete_count: 2,
            bonus_times: 1,
            activity_id: 0,
            conditions: vec![QuestConditionRow {
                condition_id: 22,
                progress: 9,
                status: 2,
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (addr, shutdown, task) = spawn_server(
        &store,
        catalog,
        Credential::new(
            30114,
            "cp4-seeded-fixture".into(),
            "synthetic-quest-test-token",
        )
        .unwrap(),
    )
    .await;
    let mut client = Client {
        socket: framed(TcpStream::connect(addr).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                account_type: 30114,
                sdk_uid: "cp4-seeded-fixture".into(),
                login_token: "synthetic-quest-test-token".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verified.status, OK);
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(login.status, OK);
    let main: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert!(main.unlock_functions.contains(&100_000_011));
    client.boot_notices().await;
    let frame = client.next().await;
    assert_eq!(frame.msg_id(), cmd::QUEST_NOTICE);
    let echoed: pb::QuestNotice = frame.decode_message().unwrap();
    let q = echoed
        .quests
        .iter()
        .find(|q| q.quest_id == 100_022)
        .unwrap();
    assert_eq!(
        (q.status, q.complete_count, q.bonus_times),
        (pb::QuestStatus::Finish as i32, 2, 1)
    );
    assert_eq!(q.conditions[0].progress, 9);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.check_integrity().await.unwrap();
    store.close().await;
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn cp4_pinned_catalog_gather_and_travel_contract() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = Catalog::load_cn_nov25(&root).unwrap();
    let snowdome = catalog.scene_collection_items(1001);
    assert_eq!(snowdome.values().filter(|&&kind| kind == 5).count(), 6);
    assert_eq!(snowdome.values().filter(|&&kind| kind == 8).count(), 144);
    assert_eq!(catalog.scene_treasure_boxes(1001).unwrap()[0], (0, 151001));
    let night = catalog.scene_treasure_boxes(3).unwrap();
    assert_eq!((night[0], night[126]), ((0, 103001), (126, 10302)));
    let night_collections = catalog.scene_collection_items(3);
    assert_eq!(
        night_collections
            .values()
            .filter(|&&kind| kind == 8)
            .count(),
        264
    );
    assert_eq!(night_collections.get(&10_803_264), Some(&8));
    assert!(!night_collections.contains_key(&10_803_265));
    assert!(catalog.moonstone_unlock_condition(50001001));
    for (point, reward, group, kind, items) in [
        (298_531_613, 100_100_003, 100_003, 0, vec![(20_100_003, 1)]),
        (
            1_284_465_289,
            200_000_101,
            200_003,
            1,
            vec![(20_200_001, 1), (20_200_002, 1)],
        ),
        (
            711_783_484,
            300_000_101,
            300_001,
            2,
            vec![(20_300_001, 1), (20_300_002, 1)],
        ),
        (644_781_229, 400_000_201, 400_002, 3, vec![(20_400_009, 1)]),
        (861_373_568, 600_000_001, 600_002, 5, vec![(20_600_001, 1)]),
    ] {
        let got = catalog.gather_reward(9999, point, reward).unwrap();
        assert_eq!((got.group_id, got.kind, got.items), (group, kind, items));
    }
    assert!(
        (1..=5).all(|id| catalog.is_public_scene(id) && catalog.public_scene_spawn(id).is_some())
    );
    assert!(!catalog.is_public_scene(6));
    assert!((1000..=1003).all(|id| catalog.is_public_scene(id)));
    let mut main = pb::PlayerMainDataRsp::default();
    let quests = crate::m1::seeded_play_access(&catalog, &mut main);
    assert!(main.unlock_functions.contains(&100_000_011));
    assert_eq!(quests.quests.len(), 8);
}

#[tokio::test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn wave2d_pinned_fresh_boot_map_gather_and_make() {
    use lh_application::{ProvisionPlayer, boot, canonical::seed_profile, ports::OsUidRandom};

    let root = Path::new(&std::env::var("LH_TEST_CN_CATALOG").unwrap()).to_path_buf();
    let catalog = Catalog::load_cn_nov25(&root).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gather_make.sqlite3");
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let player = PlayerId(11);
    let uid = "wave2b-synthetic";
    let token = "wave2b-fixture-token";
    seed_profile(
        &store,
        &catalog,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 30114,
            sdk_uid: uid.into(),
            player,
            name: "Wave2BFixture".into(),
            tier: lh_types::UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let (addr, shutdown, task) = spawn_with_namespace(
        &store,
        VerifiedCatalog(catalog),
        Credential::new(30114, uid.into(), token).unwrap(),
        // entropy % 10000: Make 5041003 packet 15 -> 1877,
        // Cooking 5012002 packet 17 -> 311. Both exercise the success path.
        Some("craft-fixture-17"),
    )
    .await;
    let mut client = Client {
        socket: framed(TcpStream::connect(addr).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                account_type: 30114,
                sdk_uid: uid.into(),
                login_token: token.into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(verified.status, OK);
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(login.status, OK);
    let main: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!(main.status, OK);
    for id in [
        100_000_007,
        100_000_009,
        100_000_011,
        100_000_013,
        100_000_014,
        100_000_015,
        100_000_023,
        100_000_026,
        100_000_027,
        100_000_034,
        100_000_035,
    ] {
        assert!(
            main.unlock_functions.contains(&id),
            "missing boot unlock {id}"
        );
    }
    let quests = main.quest_detail.unwrap().quests;
    for id in [100_013, 100_021, 100_025] {
        assert!(
            quests
                .iter()
                .any(|q| q.quest_id == id && q.status == pb::QuestStatus::Finish as i32)
        );
    }
    let (packs, home) = client.boot_notices().await;
    assert_eq!(home.scene_id, 9999);
    assert_eq!(home.gather_limits.len(), 6);
    let items: Vec<_> = packs
        .iter()
        .flat_map(|pack| &pack.items)
        .filter_map(|detail| detail.main_item.as_ref())
        .collect();
    for id in [4_011_012, 4_011_013] {
        assert!(items.iter().any(|item| matches!(&item.item,
            Some(pb::item_info::Item::Outfit(outfit))
                if outfit.outfit_id == id && outfit.dye_schemes.iter().any(|s| s.is_un_lock))));
    }
    for id in [
        1_001_001,
        1_002_001,
        1_003_001,
        5_041_003,
        5_011_003,
        100_000_007,
    ] {
        assert!(
            items.iter().any(|item| item.item_id == id),
            "missing packed starter item {id}"
        );
    }
    assert_eq!(
        home.players[0]
            .team
            .as_ref()
            .unwrap()
            .char1
            .as_ref()
            .unwrap()
            .outfit_preset
            .as_ref()
            .unwrap()
            .clothes,
        4_011_013
    );
    assert_eq!(client.next().await.msg_id(), cmd::QUEST_NOTICE);

    async fn rpc_after_achieve_notices<R: Message + Default>(
        client: &mut Client,
        req: MsgId,
        rsp: MsgId,
        body: impl Message,
    ) -> R {
        let (packet, cs_seq_id) = client.counters.next(req);
        client
            .socket
            .send(Frame::message(req, packet, cs_seq_id, &body))
            .await
            .unwrap();
        loop {
            let frame = client.next().await;
            if frame.msg_id() == cmd::ACTIVITY_SIGN_IN_DATA_NOTICE {
                assert_eq!(frame.head.packet_id, 0);
                let sign: pb::ActivitySignInDataNotice = frame.decode_message().unwrap();
                assert_eq!(sign.status, OK);
                assert!(!sign.info.is_empty());
                assert!(sign.info.iter().all(|row| {
                    row.login_day > 0
                        && row.open_time > 1_000_000_000_000
                        && (row.close_time == 0 || row.close_time > row.open_time)
                }));
                continue;
            }
            // The four daily tasks are drawn by the real date, and some of them count gathering.
            if frame.msg_id() == cmd::QUEST_NOTICE {
                let notice: pb::QuestNotice = frame.decode_message().unwrap();
                assert!(!notice.quests.is_empty());
                for quest in &notice.quests {
                    assert!((520_001..=524_008).contains(&quest.quest_id), "{quest:?}");
                    assert!(quest.conditions.iter().any(|c| c.progress > 0));
                }
                assert!(frame.head.packet_id < packet);
                continue;
            }
            // The wish fragments of a gathering come after its own reward.
            if frame.msg_id() == cmd::PACK_NOTICE {
                let pack: pb::PackNotice = frame.decode_message().unwrap();
                assert!(
                    pack.items
                        .iter()
                        .all(|detail| detail.main_item.as_ref().unwrap().item_id == 124)
                );
                continue;
            }
            if matches!(
                frame.msg_id(),
                cmd::ACHIEVE_NOTICE
                    | cmd::MOON_QUEST_GAME_PLAY_REWARD_NOTICE
                    | cmd::ACHIEVE_FINISH_NOTICE
                    | cmd::ACTIVITY_CHANGE_NOTICE
                    | cmd::ACTIVITY_QUEST_DATA_NOTICE
                    | cmd::ACTIVITY_REGULAR_DATA_NOTICE
                    | cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE
                    | cmd::ACTIVITY_TURNTABLE_DATA_NOTICE
                    | cmd::ACTIVITY_GIFT_DATA_NOTICE
                    | cmd::LIFE_SKILL_LEVEL_UP_NOTICE
                    | cmd::BLESS_TREE_NOTICE
                    | cmd::SCENE_WEATHER_CHANGE_NOTICE
                    | cmd::SHOP_INIT_NOTICE
                    | cmd::ACHIEVE_ACTION_UN_LOCK_NOTICE
                    | cmd::CHAT_UN_LOCK_EXPRESSION_NOTICE
                    | cmd::GM_RECOMMEND_CHANNEL_NOTICE
            ) {
                assert!(frame.head.packet_id < packet);
                continue;
            }
            assert_eq!(
                (frame.msg_id(), frame.head.packet_id, frame.head.seq_id),
                (rsp, packet, client.response_sequence)
            );
            return frame.decode_message().unwrap();
        }
    }

    let fragments = store
        .read_test_stackable_balance(player, 124)
        .await
        .unwrap();
    for (index, reward, item) in [
        (298_531_613, 100_100_003, 20_100_003),
        (1_284_465_289, 200_000_101, 20_200_001),
        (644_781_229, 400_000_201, 20_400_009),
        (861_373_568, 600_000_001, 20_600_001),
    ] {
        let gathered: pb::GatherRsp = rpc_after_achieve_notices(
            &mut client,
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index,
                    reward,
                    is_lucky: false,
                }),
            },
        )
        .await;
        assert_eq!(gathered.status, OK);
        assert_pack_balance(&client.pack_notice().await, item, 1);
    }
    assert_eq!(
        store
            .read_test_stackable_balance(player, 124)
            .await
            .unwrap(),
        fragments + 5 * 50,
        "picking on the beach is two tasks at once: `MoonQuest_Tips1104` and `1110`"
    );

    let transfer: pb::ChangeSceneChannelRsp = rpc_after_achieve_notices(
        &mut client,
        cmd::CHANGE_SCENE_CHANNEL_REQ,
        cmd::CHANGE_SCENE_CHANNEL_RSP,
        pb::ChangeSceneChannelReq {
            scene_id: 1,
            ..Default::default()
        },
    )
    .await;
    assert_eq!(transfer.status, OK);
    let scene: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let scene = scene.data.unwrap();
    assert_eq!(scene.scene_id, 1);
    assert_eq!(scene.current_gather_group_id, 1);
    assert!(
        scene
            .gather_limits
            .iter()
            .any(|r| r.gather_type == 1 && r.gather_limit_num == 0)
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let recipe = pb::MakePropReq { make_id: 5_041_003 };
    let denied: pb::MakePropRsp = client
        .rpc(cmd::MAKE_PROP_REQ, cmd::MAKE_PROP_RSP, recipe)
        .await;
    assert_eq!(denied.status, pb::StatusCode::ItemNotEnough as i32);
    assert_eq!(
        store.read_test_stackable_balance(player, 11).await.unwrap(),
        600
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 20_300_002)
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 5_041_003)
            .await
            .unwrap(),
        1
    );

    for (used, index) in [
        972_583_175,
        1_833_766_306,
        522_997_391,
        2_034_814_282,
        254_605_065,
    ]
    .into_iter()
    .enumerate()
    {
        let gathered: pb::GatherRsp = rpc_after_achieve_notices(
            &mut client,
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index,
                    reward: 300_000_101,
                    is_lucky: false,
                }),
            },
        )
        .await;
        assert_eq!(gathered.status, OK);
        assert_pack_balance(&client.pack_notice().await, 20_300_002, (used + 1) as i64);
    }
    // Keep packet order and the full test session namespace fixed for the 90% roll.
    let _: pb::GetLifeInfoRsp = rpc_after_achieve_notices(
        &mut client,
        cmd::GET_LIFE_INFO_REQ,
        cmd::GET_LIFE_INFO_RSP,
        pb::GetLifeInfoReq { life_type: 3 },
    )
    .await;
    let crafted: pb::MakePropRsp =
        rpc_after_achieve_notices(&mut client, cmd::MAKE_PROP_REQ, cmd::MAKE_PROP_RSP, recipe)
            .await;
    assert_eq!(crafted.status, OK);
    let pack = client.pack_notice().await;
    assert_pack_balance(&pack, 11, 550);
    assert_pack_balance(&pack, 20_300_002, 0);
    assert_pack_balance(&pack, 5_041_003, 2);
    let proficiency = client.next().await;
    assert_eq!(proficiency.msg_id(), cmd::LIFE_PROFICIENCY_NOTICE);
    let proficiency: pb::LifeProficiencyNotice = proficiency.decode_message().unwrap();
    assert_eq!(proficiency.life_proficiency.unwrap().proficiency_value, 500);
    let notice = client.next().await;
    assert_eq!(notice.msg_id(), cmd::LIFE_ACHIEVE_NOTICE);
    let notice: pb::LifeAchieveNotice = notice.decode_message().unwrap();
    assert!(
        notice.life_achieves[0]
            .life_achieve
            .iter()
            .any(|a| a.achieve_id == 150_410_031 && a.count == 1)
    );

    let early: pb::GetLifeAchievementRewardRsp = rpc_after_achieve_notices(
        &mut client,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_REQ,
        cmd::GET_LIFE_ACHIEVEMENT_REWARD_RSP,
        pb::GetLifeAchievementRewardReq {
            life_type: 3,
            achieve_id: 150_410_032,
        },
    )
    .await;
    assert_eq!(early.status, pb::StatusCode::Fail as i32);
    assert!(early.items.is_empty());
    let cooked: pb::CookingFoodRsp = client
        .rpc(
            cmd::COOKING_FOOD_REQ,
            cmd::COOKING_FOOD_RSP,
            pb::CookingFoodReq {
                food_id: 5_012_002,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(cooked.status, OK);
    let pack = client.pack_notice().await;
    assert_pack_balance(&pack, 11, 547);
    assert_pack_balance(&pack, 5_011_003, 0);
    assert_pack_balance(&pack, 5_012_002, 1);
    assert_eq!(client.next().await.msg_id(), cmd::LIFE_PROFICIENCY_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::LIFE_ACHIEVE_NOTICE);
    // The client asks for season 0 and opens the mode only when the answer names a season.
    let asked = store.utc_now().await.unwrap();
    let rush: pb::BossRushInfoRsp = rpc_after_achieve_notices(
        &mut client,
        cmd::BOSS_RUSH_INFO_REQ,
        cmd::BOSS_RUSH_INFO_RSP,
        pb::BossRushInfoReq { season_id: 0 },
    )
    .await;
    assert_eq!(rush.status, OK);
    let info = rush.info.unwrap_or_else(|| panic!("no season at {asked}"));
    assert!((1_001..=1_014).contains(&info.season_id));
    assert!(info.start_time > 0 && info.current_stage_index == -1);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let catalog = Catalog::load_cn_nov25(&root).unwrap();
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let boot::Reply::GetLifeInfoRsp(life) =
        boot::read(&store, &catalog, player, boot::Query::Life(3))
            .await
            .unwrap()
    else {
        panic!("expected Make profession boot projection");
    };
    assert_eq!(life.life_base_info.unwrap().proficiency_value, 500);
    assert!(
        life.life_achieve
            .unwrap()
            .life_achieve
            .iter()
            .any(|a| a.achieve_id == 150_410_031 && a.count == 1)
    );
    for (item, count) in [(11, 547), (20_300_002, 0), (5_041_003, 2), (5_012_002, 1)] {
        assert_eq!(
            store
                .read_test_stackable_balance(player, item)
                .await
                .unwrap(),
            count
        );
    }
    store.check_integrity().await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn batch5_exploration_archaeology_moon_suppression_gomoku_and_abilities() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = batch4_5_catalog(dir.path());
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, main0, _, _) = boot_client(addr).await;
    let start_scene_id = main0.scene_id;

    // 1. Challenge, Riddle, Collecting, CollectionReward
    let ch_start: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 3001,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch_start.status, OK);
    let ch: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 3001,
                battle_state: 1,
                use_time: 12_000,
            },
        )
        .await;
    assert_eq!(ch.status, OK);
    assert_eq!(ch.challenge_data.unwrap().star, 3);
    let rank: pb::ChallengeFriendRankRsp = client
        .rpc(
            cmd::CHALLENGE_FRIEND_RANK_REQ,
            cmd::CHALLENGE_FRIEND_RANK_RSP,
            pb::ChallengeFriendRankReq {},
        )
        .await;
    assert_eq!(rank.status, OK);
    let me = rank.self_challenge.unwrap();
    assert_eq!(me.player_id, 42);
    assert_eq!(
        me.challenge_infos,
        vec![pb::PlayerChallengeInfo {
            challenge_id: 3001,
            use_time: 12_000,
        }]
    );

    let rid: pb::RiddleStateUpdateRsp = client
        .rpc(
            cmd::RIDDLE_STATE_UPDATE_REQ,
            cmd::RIDDLE_STATE_UPDATE_RSP,
            pb::RiddleStateUpdateReq {
                riddle_id: 3101,
                battle_state: 1,
                is_win: true,
            },
        )
        .await;
    assert_eq!(rid.status, OK);

    let col: pb::CollectingRsp = client
        .rpc(
            cmd::COLLECTING_REQ,
            cmd::COLLECTING_RSP,
            pb::CollectingReq { item_id: 3201 },
        )
        .await;
    assert_eq!(col.status, OK);

    let col_rw: pb::CollectionRewardRsp = client
        .rpc(
            cmd::COLLECTION_REWARD_REQ,
            cmd::COLLECTION_REWARD_RSP,
            pb::CollectionRewardReq { item_id: 3201 },
        )
        .await;
    assert_eq!(col_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 2. A dungeon box requires a run. Keep floor pickup and gather coverage.
    let tb_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 1,
                treasure_box_index: 3301,
            },
        )
        .await;
    assert_ne!(tb_open.status, OK);

    let tb_pick: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 1,
                box_index: 3301,
                pick_index: 0,
            },
        )
        .await;
    assert_ne!(tb_pick.status, OK);

    let pick: pb::PickupRsp = client
        .rpc(
            cmd::PICKUP_REQ,
            cmd::PICKUP_RSP,
            pb::PickupReq {
                drop_item_index: 7001,
                pick_index: 0,
            },
        )
        .await;
    assert_ne!(pick.status, OK);

    let foreign_reward: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 993401,
                    reward: 2,
                    is_lucky: false,
                }),
            },
        )
        .await;
    assert_eq!(foreign_reward.status, pb::StatusCode::CfgNotFound as i32);
    for used in 1..=2 {
        let g: pb::GatherRsp = client
            .rpc(
                cmd::GATHER_REQ,
                cmd::GATHER_RSP,
                pb::GatherReq {
                    gather_item: Some(pb::GatherItem {
                        index: 993401,
                        reward: 1,
                        is_lucky: false,
                    }),
                },
            )
            .await;
        assert_eq!(g.status, OK);
        let group = g.group_gather_limit.unwrap();
        assert_eq!(group.gather_group_id, 3401);
        let limit = group.gather_limit.unwrap();
        assert_eq!(
            (
                limit.gather_num,
                limit.gather_limit_num,
                limit.lucky_gather_limit_num,
            ),
            (used, used, 0)
        );
        assert_eq!(g.scene_gather_limit.unwrap().gather_limits, vec![limit]);
        assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    }
    let g_cap: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 993401,
                    reward: 1,
                    is_lucky: false,
                }),
            },
        )
        .await;
    assert_eq!(g_cap.status, pb::StatusCode::GatherLimit as i32);

    let flower = pb::GatherReq {
        gather_item: Some(pb::GatherItem {
            index: 993402,
            reward: 3,
            is_lucky: false,
        }),
    };
    let g: pb::GatherRsp = client.rpc(cmd::GATHER_REQ, cmd::GATHER_RSP, flower).await;
    assert_eq!(g.status, OK);
    let limit = g.group_gather_limit.unwrap().gather_limit.unwrap();
    assert_eq!(
        (limit.gather_type, limit.gather_num, limit.gather_limit_num),
        (0, 1, 1)
    );
    assert!(g.items.iter().any(
        |item| matches!(item.main_item.as_ref().and_then(|info| info.item.as_ref()),
        Some(pb::item_info::Item::BaseItem(grant)) if grant.item_id == 101 && grant.num == 3)
    ));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 3. Area Unlock -> LevelUp -> AchieveList -> Close
    let area_u: pb::AreaUnlockRsp = client
        .rpc(
            cmd::AREA_UNLOCK_REQ,
            cmd::AREA_UNLOCK_RSP,
            pb::AreaUnlockReq { area_id: 501 },
        )
        .await;
    assert_eq!(area_u.status, OK);
    {
        use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
        use lh_application::ports::{Repository, UnitOfWork};
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 5001,
                count: 1,
                finished: true,
                finish_time: 1_700_000_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let area_lv: pb::AreaLevelUpRsp = client
        .rpc(
            cmd::AREA_LEVEL_UP_REQ,
            cmd::AREA_LEVEL_UP_RSP,
            pb::AreaLevelUpReq { area_id: 501 },
        )
        .await;
    assert_eq!(area_lv.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let area_ach: pb::AreaAchieveListRsp = client
        .rpc(
            cmd::AREA_ACHIEVE_LIST_REQ,
            cmd::AREA_ACHIEVE_LIST_RSP,
            pb::AreaAchieveListReq { area_id: 501 },
        )
        .await;
    assert_eq!(area_ach.status, OK);

    let area_c: pb::AreaCloseRsp = client
        .rpc(
            cmd::AREA_CLOSE_REQ,
            cmd::AREA_CLOSE_RSP,
            pb::AreaCloseReq { area_id: 501 },
        )
        .await;
    assert_eq!(area_c.status, OK);

    // 4. Moon collection MUST NOT emit 2580 CollectMoonInfoUpdateNotice; EmotionMoon, PlaceMoonSpot, VoiceRegion
    let moon: pb::CollectMoonRsp = client
        .rpc(
            cmd::COLLECT_MOON_REQ,
            cmd::COLLECT_MOON_RSP,
            pb::CollectMoonReq { moon_id: 801 },
        )
        .await;
    assert_eq!(moon.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    // Immediate Ping confirms 2580 was NOT emitted after CollectMoonRsp/PackNotice
    let ping_chk: pb::PlayerPingRsp = client
        .rpc(
            cmd::PLAYER_PING_REQ,
            cmd::PLAYER_PING_RSP,
            pb::PlayerPingReq { client_time_ms: 42 },
        )
        .await;
    assert_eq!(ping_chk.status, OK);

    let em: pb::EmotionMoonInteractRsp = client
        .rpc(
            cmd::EMOTION_MOON_INTERACT_REQ,
            cmd::EMOTION_MOON_INTERACT_RSP,
            pb::EmotionMoonInteractReq {
                emotion_moon_id: 802,
            },
        )
        .await;
    assert_eq!(em.status, OK);

    let ms: pb::PlaceMoonSpotRsp = client
        .rpc(
            cmd::PLACE_MOON_SPOT_REQ,
            cmd::PLACE_MOON_SPOT_RSP,
            pb::PlaceMoonSpotReq {
                operate: 1,
                data: Some(pb::MoonSpotData {
                    id: 3501,
                    instance_id: 1,
                    pos: Some(pb::Vector3 {
                        x: 100,
                        y: 200,
                        z: 300,
                        decimal_places: 2,
                    }),
                    rot: None,
                    create_time: 0,
                }),
            },
        )
        .await;
    assert_eq!(ms.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PLACE_MOON_SPOT_NOTICE);

    let vr: pb::CollectVoiceRegionRsp = client
        .rpc(
            cmd::COLLECT_VOICE_REGION_REQ,
            cmd::COLLECT_VOICE_REGION_RSP,
            pb::CollectVoiceRegionReq { voice_id: 3601 },
        )
        .await;
    assert_eq!(vr.status, OK);

    // 5. Archaeology D1 isolated from TreasureBox: 4521/4525/4527
    {
        use lh_application::{
            handlers::item_ops::BatchInventoryRepository,
            ports::{Repository, UnitOfWork},
        };
        let mut tx = store.begin().await.unwrap();
        tx.adjust_stackable(PlayerId(42), 3702, 1, 1).await.unwrap();
        tx.adjust_stackable(PlayerId(42), 3704, 1, 1).await.unwrap();
        tx.commit().await.unwrap();
    }
    // A dig names one placed map, never an item. Digging itself is tested in `treasure_and_titles`.
    let bad_dig: pb::TreasureDigRsp = client
        .rpc(
            cmd::TREASURE_DIG_REQ,
            cmd::TREASURE_DIG_RSP,
            pb::TreasureDigReq { treasure_id: 3702 },
        )
        .await;
    assert_ne!(bad_dig.status, OK);

    let ill_rw: pb::TreasureIllustrationRewardRsp = client
        .rpc(
            cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
            cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
            pb::TreasureIllustrationRewardReq {
                archaeology_type: 1,
                id: 3702,
            },
        )
        .await;
    assert_eq!(ill_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let sh_rw: pb::TreasureIllustrationRewardRsp = client
        .rpc(
            cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
            cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
            pb::TreasureIllustrationRewardReq {
                archaeology_type: 4,
                id: 3704,
            },
        )
        .await;
    assert_eq!(sh_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let arch_rw: pb::GetTreasureAchieveRewardRsp = client
        .rpc(
            cmd::GET_TREASURE_ACHIEVE_REWARD_REQ,
            cmd::GET_TREASURE_ACHIEVE_REWARD_RSP,
            pb::GetTreasureAchieveRewardReq {
                archaeology_type: 1,
                achieve_id: 3801,
            },
        )
        .await;
    assert_eq!(arch_rw.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 6. Solo Gomoku (4600): valid 5-in-a-row win + game coin spend; invalid board rolled back
    let mut board = vec![0_i32; 225];
    for cell in board.iter_mut().take(5) {
        *cell = 1;
    }
    let gomoku_ok: pb::GomokuSinglePlayerRewardRsp = client
        .rpc(
            cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ,
            cmd::GOMOKU_SINGLE_PLAYER_REWARD_RSP,
            pb::GomokuSinglePlayerRewardReq {
                board,
                self_: 1,
                last_row: 0,
                last_col: 4,
                is_use_game_coin: false,
            },
        )
        .await;
    assert_eq!(gomoku_ok.status, OK);
    assert!(gomoku_ok.is_self_win);
    assert!(gomoku_ok.items.is_empty());

    let gomoku_bad: pb::GomokuSinglePlayerRewardRsp = client
        .rpc(
            cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ,
            cmd::GOMOKU_SINGLE_PLAYER_REWARD_RSP,
            pb::GomokuSinglePlayerRewardReq {
                board: vec![0; 10],
                self_: 1,
                last_row: 0,
                last_col: 0,
                is_use_game_coin: true,
            },
        )
        .await;
    assert_eq!(gomoku_bad.status, pb::StatusCode::BadReq as i32);

    // 7. Ability Systems: 1613, 1633/1635/1637 (with prereq check), 2585/2587 (with prereq check)
    let ab_up: pb::PlayerAbilityLevelUpRsp = client
        .rpc(
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
            cmd::PLAYER_ABILITY_LEVEL_UP_RSP,
            pb::PlayerAbilityLevelUpReq { ability_id: 401 },
        )
        .await;
    assert_eq!(ab_up.status, OK);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::PLAYER_ABILITY_UNLOCK_NOTICE
    );
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Box 12 requires Box 11 -> rejected first
    let badge_no_pre: pb::AbilityBadgePageBoxActiveRsp = client
        .rpc(
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
            pb::AbilityBadgePageBoxActiveReq {
                page: 1,
                box_id: 12,
            },
        )
        .await;
    assert_eq!(badge_no_pre.status, pb::StatusCode::Fail as i32);

    let badge_11: pb::AbilityBadgePageBoxActiveRsp = client
        .rpc(
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
            cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_RSP,
            pb::AbilityBadgePageBoxActiveReq {
                page: 1,
                box_id: 11,
            },
        )
        .await;
    assert_eq!(badge_11.status, OK);
    assert!(badge_11.items.is_empty());
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Two of the three nodes are still closed, and the core reward needs them all.
    let badge_page_rw: pb::AbilityBadgePageRewardRsp = client
        .rpc(
            cmd::ABILITY_BADGE_PAGE_REWARD_REQ,
            cmd::ABILITY_BADGE_PAGE_REWARD_RSP,
            pb::AbilityBadgePageRewardReq { page: 1 },
        )
        .await;
    assert_eq!(badge_page_rw.status, pb::StatusCode::Fail as i32);

    // 5004 not finished yet -> Claim fails; complete via FlagBattle(5004) or BlessTree prereq test
    let bless_bad: pb::BlessTreeUnlockRsp = client
        .rpc(
            cmd::BLESS_TREE_UNLOCK_REQ,
            cmd::BLESS_TREE_UNLOCK_RSP,
            pb::BlessTreeUnlockReq {
                def_id: 101,
                tree_id: 2,
            },
        )
        .await;
    assert_eq!(bless_bad.status, pb::StatusCode::Fail as i32);

    let bless_1: pb::BlessTreeUnlockRsp = client
        .rpc(
            cmd::BLESS_TREE_UNLOCK_REQ,
            cmd::BLESS_TREE_UNLOCK_RSP,
            pb::BlessTreeUnlockReq {
                def_id: 101,
                tree_id: 1,
            },
        )
        .await;
    assert_eq!(bless_1.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::BLESS_TREE_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let bless_2: pb::BlessTreeUnlockRsp = client
        .rpc(
            cmd::BLESS_TREE_UNLOCK_REQ,
            cmd::BLESS_TREE_UNLOCK_RSP,
            pb::BlessTreeUnlockReq {
                def_id: 101,
                tree_id: 2,
            },
        )
        .await;
    assert_eq!(bless_2.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::BLESS_TREE_NOTICE);
    client.pack_notice().await;

    let badge_ach_no: pb::AbilityBadgeAchieveRewardRsp = client
        .rpc(
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
            pb::AbilityBadgeAchieveRewardReq {
                achieve_ids: vec![5004],
            },
        )
        .await;
    assert_eq!(badge_ach_no.status, pb::StatusCode::Fail as i32);

    // Complete achieve 5004 via FlagBattle, then claim badge achieve reward
    let fb_ach: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 5004,
                battle_state: 1,
                mission_type: 1,
            },
        )
        .await;
    assert_eq!(fb_ach.status, OK);

    let badge_ach_ok: pb::AbilityBadgeAchieveRewardRsp = client
        .rpc(
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_REQ,
            cmd::ABILITY_BADGE_ACHIEVE_REWARD_RSP,
            pb::AbilityBadgeAchieveRewardReq {
                achieve_ids: vec![5004],
            },
        )
        .await;
    assert_eq!(badge_ach_ok.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Reopen persistence verification
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let catalog2 = batch4_5_catalog(dir.path());
    let (addr2, shutdown2, task2) = spawn_server(&reopened, catalog2, credential()).await;
    let (mut client2, _, _, _, _) = boot_client(addr2).await;

    // Moon info survives reopen
    let moon_info: pb::GetCollectMoonInfoRsp = client2
        .rpc(
            cmd::GET_COLLECT_MOON_INFO_REQ,
            cmd::GET_COLLECT_MOON_INFO_RSP,
            pb::GetCollectMoonInfoReq {
                scene_id: start_scene_id,
            },
        )
        .await;
    assert_eq!(moon_info.status, OK);
    assert_eq!(moon_info.collected_moon_ids, vec![801]);
    assert_eq!(moon_info.emotion_moons.len(), 1);

    // TreasureIllustration 4523 boot overlay survives reopen & stays isolated from TreasureBox 3301
    let tr: pb::TreasureIllustrationInfoRsp = client2
        .rpc(
            cmd::TREASURE_ILLUSTRATION_INFO_REQ,
            cmd::TREASURE_ILLUSTRATION_INFO_RSP,
            pb::TreasureIllustrationInfoReq {},
        )
        .await;
    assert_eq!(tr.status, OK);
    assert_eq!(tr.treasure_reward, vec![3702]);
    assert_eq!(tr.shovel_reward, vec![3704]);

    // Ability 1611, Badges 1631, and BlessTree 2585 survive reopen
    let ab: pb::PlayerAbilityListRsp = client2
        .rpc(
            cmd::PLAYER_ABILITY_LIST_REQ,
            cmd::PLAYER_ABILITY_LIST_RSP,
            pb::PlayerAbilityListReq {},
        )
        .await;
    assert_eq!(ab.status, OK);
    assert!(
        ab.ability_list
            .iter()
            .any(|a| a.ability_id == 401 && a.level == 1)
    );

    let badges: pb::AbilityBadgeListRsp = client2
        .rpc(
            cmd::ABILITY_BADGE_LIST_REQ,
            cmd::ABILITY_BADGE_LIST_RSP,
            pb::AbilityBadgeListReq::default(),
        )
        .await;
    assert_eq!(badges.status, OK);
    assert!(
        badges
            .ability_badge_pages
            .iter()
            .any(|p| p.page == 1 && !p.is_reward && p.active_box_ids == vec![11])
    );
    assert!(badges.ability_badge_reward_achieve_ids.contains(&5004));

    let bt: pb::BlessTreeRsp = client2
        .rpc(
            cmd::BLESS_TREE_REQ,
            cmd::BLESS_TREE_RSP,
            pb::BlessTreeReq { def_id: 101 },
        )
        .await;
    assert_eq!(bt.status, OK);
    assert_eq!(bt.tress.unwrap().tree_ids, vec![1, 2]);

    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    reopened.close().await;
}

#[tokio::test]
async fn abyss_enter_spawn_exit_and_clear_progression_survives_reopen() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = batch4_5_catalog(dir.path());
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, boot_scene) = boot_client(addr).await;
    let overworld_scene_id = boot_scene.scene_id;

    // 1. Prerequisite enforcement: 99030002 requires 99030001 cleared first
    let locked_enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_002,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_ne!(locked_enter.status, OK);

    // 2. Configure Abyss team on 99030001 and enter: verify arena Born spawn & character hydration
    let team_upd: pb::AbyssTeamUpdateRsp = client
        .rpc(
            cmd::ABYSS_TEAM_UPDATE_REQ,
            cmd::ABYSS_TEAM_UPDATE_RSP,
            pb::AbyssTeamUpdateReq {
                dungeon_id: 99_030_001,
                bonus_type: 0,
                abyss_team: Some(pb::Team {
                    char1: 101,
                    char2: 102,
                    char3: 0,
                }),
                team_index: 0,
            },
        )
        .await;
    assert_eq!(team_upd.status, OK);

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_001,
                char1: 101,
                char2: 102,
                char3: 0,
                pos: Some(pb::Vector3 {
                    x: 1200,
                    y: 3400,
                    z: 5600,
                    decimal_places: 2,
                }),
                rot: Some(pb::Vector3 {
                    x: 0,
                    y: 9000,
                    z: 0,
                    decimal_places: 2,
                }),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let team = enter.team.expect("missing team on DungeonEnterRsp");
    let c1 = team.char1.expect("missing char1");
    assert_eq!(c1.char_id, 101);
    assert_eq!(
        c1.pos.map(|p| (p.x, p.y, p.z, p.decimal_places)),
        Some((784, 897, 0, 2))
    );
    assert_eq!(
        c1.rot.map(|r| (r.x, r.y, r.z, r.decimal_places)),
        Some((0, 27_000, 0, 2))
    );
    assert!(c1.char_lv > 0 && c1.weapon_id > 0 && c1.outfit_preset.is_some());
    let c2 = team.char2.expect("missing char2");
    assert_eq!(
        c2.pos.map(|p| (p.x, p.y, p.z, p.decimal_places)),
        Some((984, 897, -175, 2))
    );

    // 3. Force-exit via 离开空间: must return ChangeSceneChannelRsp + SceneDataNotice + ServerSceneSyncDataNotice
    let exit_mid: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    assert_eq!(
        (exit_mid.status, exit_mid.scene_id),
        (OK, overworld_scene_id)
    );
    let ch_mid: pb::ChangeSceneChannelRsp = client.next().await.decode_message().unwrap();
    assert_eq!((ch_mid.status, ch_mid.scene_id), (OK, overworld_scene_id));
    let sd_mid: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let sd_data = sd_mid.data.expect("missing SceneData on exit");
    assert_eq!(sd_data.scene_id, overworld_scene_id);
    assert!(
        sd_data
            .dungeons
            .iter()
            .any(|d| d.dungeon_id == 99_030_001 && d.exit_times >= 1)
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // 4. Re-enter 99030001 -> Operate(START) -> Operate(END) -> Finish -> Exit
    let enter2: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_001,
                char1: 101,
                char2: 102,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter2.status, OK);

    let op_start: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 0,
                bonus_type: 0,
            },
        )
        .await;
    assert_eq!(op_start.status, OK);

    for monster_id in [1205, 1205, 1014, 1014, 1205, 1014] {
        let dead: pb::MonsterDeadRsp = client
            .rpc(
                cmd::MONSTER_DEAD_REQ,
                cmd::MONSTER_DEAD_RSP,
                pb::MonsterDeadReq {
                    monster_id,
                    monster_index: 0,
                },
            )
            .await;
        assert_eq!(dead.status, OK);
        assert_eq!(dead.monster_index, 0);
        assert!(
            dead.drop_item.is_none(),
            "Abyss monster {monster_id} must not spawn a DropItem entity"
        );
        assert_eq!(
            prost::Message::encode_to_vec(&dead),
            prost::Message::encode_to_vec(&pb::MonsterDeadRsp {
                status: OK,
                monster_index: 0,
                drop_item: None,
            }),
            "MonsterDeadRsp must omit tag 3 on the wire when there are no drops"
        );
    }
    {
        use lh_application::handlers::combat_and_dungeon::CombatDungeonRepository;
        use lh_application::ports::UnitOfWork;
        let mut tx = store.begin().await.unwrap();
        let active = tx
            .load_active_dungeon(PlayerId(42))
            .await
            .unwrap()
            .expect("missing active dungeon");
        assert!(active.pending_drops.is_empty());
    }

    let op_end: pb::DungeonOperateRsp = client
        .rpc(
            cmd::DUNGEON_OPERATE_REQ,
            cmd::DUNGEON_OPERATE_RSP,
            pb::DungeonOperateReq {
                operate_type: 1,
                bonus_type: 0,
            },
        )
        .await;
    assert_eq!((op_end.status, op_end.star), (OK, 3));

    let fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin.status, OK);
    let fin_d = fin.dungeon_data.expect("missing dungeon_data on finish");
    assert_eq!(fin_d.finish_times, 1);
    assert!(fin_d.last_finish_time > 1_000_000_000);
    let counter = client.next().await;
    assert_eq!(counter.msg_id(), cmd::ACHIEVE_NOTICE);
    let counter: pb::AchieveNotice = counter.decode_message().unwrap();
    assert!(
        counter
            .achieves
            .iter()
            .any(|a| a.achieve_id == 9001 && a.count == 1)
    );
    let finish = client.next().await;
    assert_eq!(finish.msg_id(), cmd::ACHIEVE_FINISH_NOTICE);
    let finish: pb::AchieveFinishNotice = finish.decode_message().unwrap();
    assert_eq!(finish.finish_info.unwrap().achieve_id, 9001);

    let exit_fin: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: false,
            },
        )
        .await;
    assert_eq!(exit_fin.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::CHANGE_SCENE_CHANNEL_RSP);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    // 5. Reopen SQLite and verify SceneData.dungeons, AbyssInfoRsp, and 99030002 unlock persist
    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let (addr2, shutdown2, task2) =
        spawn_server(&reopened, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client2, _, _, _, boot_scene2) = boot_client(addr2).await;
    let cleared = boot_scene2
        .dungeons
        .iter()
        .find(|d| d.dungeon_id == 99_030_001)
        .expect("cleared Abyss stage missing from boot SceneData.dungeons");
    assert_eq!(cleared.finish_times, 1);
    assert!(cleared.last_finish_time > 1_000_000_000);

    let abyss_info: pb::AbyssInfoRsp = client2
        .rpc(
            cmd::ABYSS_INFO_REQ,
            cmd::ABYSS_INFO_RSP,
            pb::AbyssInfoReq {},
        )
        .await;
    assert_eq!(abyss_info.status, OK);
    assert_eq!(abyss_info.in_progress_season_id, 30);
    let info = abyss_info.abyss_info.unwrap();
    assert!(info.season_info.contains_key(&9_000_001));
    assert!(info.season_info.contains_key(&30));
    let reg_entry = &info.season_info[&9_000_001].dungeon_info[&99_030_001];
    assert!(reg_entry.finish_time > 0 && reg_entry.finish_time <= 100_000);
    assert_eq!(client2.next().await.msg_id(), cmd::ACHIEVE_NOTICE);

    let enter_next: pb::DungeonEnterRsp = client2
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_002,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter_next.status, OK);
    let next_pos = enter_next
        .team
        .and_then(|t| t.char1)
        .and_then(|c| c.pos)
        .expect("missing 99030002 spawn pos");
    assert_eq!((next_pos.x, next_pos.y, next_pos.z), (784, 897, 0));

    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    reopened.close().await;
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn pinned_cn_nov25_abyss_spawn_points_and_seasons() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    let s_reg = catalog.abyss_stage_dungeons(lh_catalog::ABYSS_REGULAR_SEASON_ID);
    assert_eq!(s_reg.len(), 12);
    for &did in &s_reg {
        let spawns = catalog.dungeon_spawn_points(did);
        assert!(
            !spawns.is_empty(),
            "missing Born for regular Abyss stage {did}"
        );
        assert!(
            spawns[0].0[1] > 1.0,
            "expected elevated arena spawn for {did}, got {:?}",
            spawns[0]
        );
    }
    let s99030001 = catalog.dungeon_spawn_points(99_030_001);
    assert_eq!(s99030001[0].0, [7.84, 8.97, 0.0]);
    assert_eq!(s99030001[0].1[1], 270.0);

    // Check seasonal 畸变区 stages & active season lookup
    assert_eq!(catalog.abyss_active_season_id(1_795_675_737), 29); // 2026-11-26 14:48:57 UTC+8
    assert_eq!(catalog.abyss_active_season_id(1_797_056_163), 30); // 2026-12-12 14:16:03 UTC+8
    let s48 = catalog.abyss_stage_dungeons(48);
    assert_eq!(s48.len(), 4);
    for &did in &s48 {
        let spawns = catalog.dungeon_spawn_points(did);
        assert!(
            !spawns.is_empty(),
            "missing Born for seasonal Abyss stage {did}"
        );
        assert!(
            spawns[0].0[1] > 1.0,
            "expected elevated arena spawn for {did}, got {:?}",
            spawns[0]
        );
    }

    for mid in [1205, 1014, 1004] {
        let row = catalog
            .monster_row(mid)
            .unwrap_or_else(|| panic!("missing monster {mid} in Monster.json"));
        let pool = row
            .get("reward_pool_i_d")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        assert_eq!(pool, 0, "Abyss monster {mid} must have no reward_pool_i_d");
    }
    for d in catalog.rows("Dungeon", "dungeon") {
        let did = d.get("i_d").and_then(|v| v.as_u64()).unwrap_or(0);
        let mtype = d
            .get("new_mission_type")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if mtype == 8 || (99_030_000..99_040_000).contains(&did) {
            for mid in d
                .get("monster_i_ds")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64())
            {
                let row = catalog.monster_row(mid as u32).unwrap();
                let pool = row
                    .get("reward_pool_i_d")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                assert_eq!(
                    pool, 0,
                    "Abyss dungeon {did} monster {mid} unexpectedly defines reward_pool_i_d={pool}"
                );
            }
        }
    }
}

#[tokio::test]
async fn overworld_combat_event_triggers_lore_despawn_and_abyss_return_pose() {
    use lh_application::handlers::exploration::ExplorationRepository;
    use lh_application::handlers::progression::ProgressionRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let (dir, store) = setup_batch4_5().await;
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Player_Energy_Max_Count", "values": ["600"]},
                {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                {"key": "Player_BattleBag_Max_Count", "values": ["30"]},
                {"key": "Player_Level_Max", "values": ["100"]}
            ]}}),
        ),
        (
            "data/Level.json",
            json!({
                "world_level": {"datas": (1..=6).map(|id| json!({"i_d": id, "level": id - 1, "monster_level": id * 16})).collect::<Vec<_>>()},
                "file_level": {"datas": [{"i_d": 5, "file_level_info": [{"level": 1, "need_exp": 100}]}]}
            }),
        ),
        (
            "data/Scene.json",
            json!({
                "scene": {"datas": [
                    {"i_d": 9999, "scene_name": "Garden", "new_scene_type": 2},
                    {"i_d": 5, "scene_name": "Candy", "new_scene_type": 1, "scene_config": 5}
                ]},
                "scene_progress": {"datas": []}
            }),
        ),
        (
            "data/Area.json",
            json!({
                "area_data": {"datas": []},
                "area_relation_data": {"datas": []},
                "area_mission_data": {"datas": []}
            }),
        ),
        (
            "data/PlayerUnlock.json",
            json!({"player_unlock": {"datas": [{"i_d": 1, "new_unlock_function_type": 1}]}}),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": 10_105_002, "text_i_d": 10_105_002, "quality": 2, "new_bag_item_tag": 6},
                    {"i_d": 10_605_001, "new_bag_item_tag": 6}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 6, "new_tag": 6, "in_battle_bag": false},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/CollectionItem.json",
            json!({
                "collection_item": {"datas": [
                    {"i_d": 10_105_002, "relate_i_d": 10_105_002, "new_collection_type": 1},
                    {"i_d": 10_605_001, "new_collection_type": 6}
                ]},
                "collection_item_data": {"datas": [{"i_d": 10_605_001, "reward_i_d": 101}]},
                "collection_item_file": {"datas": [{"i_d": 10_105_002, "reward_i_d": 101}]},
                "collect_item_photo_item": {"datas": []},
                "collection_photo_data": {"datas": []}
            }),
        ),
        (
            "data/VoiceRegion.json",
            json!({"region": {"datas": [{"i_d": 501, "new_voice_region_refresh_type": 1}]}}),
        ),
        (
            "data/Quest.json",
            json!({
                "quest": {"datas": [{"i_d": 305022, "new_type": 2, "condition_set_group_i_d": 305022, "reward": 101}]},
                "condition_set_group": {"datas": [{"i_d": 305022, "quest_condition_set": [{"achieve_condition_i_d": [13050221]}]}]}
            }),
        ),
        (
            "data/Achieve.json",
            json!({"achieve": {"datas": [{"i_d": 13050221, "new_achieve_condition": 4, "param": [510060], "count_param": 1}]}}),
        ),
        (
            "data/Flag.json",
            json!({"flag": {"datas": [{"i_d": 51006, "icon_i_d": 4, "scene_i_d": 5, "flag_group_info": [{"index": 1, "relation_i_d": 510060}]}]}}),
        ),
        (
            "data/Reward.json",
            json!({"reward_pool": {"datas": []}, "reward_item_pool": {"datas": [{"i_d": 101, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 10, "item_max_count": 10}]}]}}),
        ),
        (
            "data/Dungeon.json",
            json!({
                "dungeon": {"datas": [{"i_d": 99_030_001, "new_mission_type": 8, "star_timer1": 240, "star_timer2": 180, "star_timer3": 120}]},
                "dungeon_quest": {"datas": []}
            }),
        ),
        (
            "data/Abyss.json",
            json!({
                "abyss_season": {"datas": [{"i_d": 9_000_001, "season_stage": 1000, "season_achieve": 1}]},
                "abyss_stage": {"datas": [{"i_d": 1000, "stage_dungeon_i_d": [99_030_001], "floor_i_d": 1, "is_double_team": false}]},
                "abyss_achieve": {"datas": []}
            }),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Scenes": [
                    {"ID": 9999, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}]},
                    {"ID": 5, "Born": [{"Position": {"x": -31.1, "y": 208.45, "z": 7.0}, "Rotation": {"y": 114.89}}]}
                ],
                "Dungeons": [
                    {"ID": 99_030_001, "Born": [{"Position": {"x": 7.84, "y": 8.97, "z": 0.0}, "Rotation": {"y": 270.0}}]}
                ]
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "world_parity", entries);
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // 1. Accept quest 305022 -> emits FlagUnlockAddNotice(51006)
    let accept: pb::AcceptQuestRsp = client
        .rpc(
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 305022,
                quest_type: 2,
            },
        )
        .await;
    assert_eq!(accept.status, OK);
    let add_flag: pb::FlagUnlockAddNotice = client.next().await.decode_message().unwrap();
    assert_eq!(add_flag.flag_ids, vec![51006]);

    // C01: Attempting to collect Scene 5 item 10105002 while still in Scene 9999 must fail cleanly
    // with zero collection/item writes.
    let wrong_scene_col: pb::CollectingRsp = client
        .rpc(
            cmd::COLLECTING_REQ,
            cmd::COLLECTING_RSP,
            pb::CollectingReq {
                item_id: 10_105_002,
            },
        )
        .await;
    assert_ne!(wrong_scene_col.status, OK);
    assert!(wrong_scene_col.items.is_empty());
    {
        let mut tx = store.begin().await.unwrap();
        assert!(
            tx.load_collection(PlayerId(42), 10_105_002)
                .await
                .unwrap()
                .is_none()
        );
        assert!(
            !tx.recorded_collection_item(PlayerId(42), 10_105_002)
                .await
                .unwrap()
        );
    }

    let enter5: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 5,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter5.status, OK);
    let sd5: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert!(sd5.data.unwrap().flag_ids.contains(&51006));
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // 2. Finish world combat event 510060 -> emits FlagUnLockRemoveNotice(51006) & increments achieve 13050221
    for state in [0, 1] {
        let fb: pb::FlagBattleStateUpdateRsp = client
            .rpc(
                cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
                cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
                pb::FlagBattleStateUpdateReq {
                    battle_id: 510060,
                    battle_state: state,
                    mission_type: 0,
                },
            )
            .await;
        assert_eq!(fb.status, OK);
        if state == 1 {
            let rm_flag: pb::FlagUnLockRemoveNotice = client.next().await.decode_message().unwrap();
            assert_eq!(rm_flag.flag_ids, vec![51006]);
            let qn: pb::QuestNotice = client.next().await.decode_message().unwrap();
            assert_eq!(qn.quests.len(), 1);
            assert_eq!((qn.quests[0].quest_id, qn.quests[0].status), (305022, 2));
            assert_eq!(
                (
                    qn.quests[0].conditions[0].condition_id,
                    qn.quests[0].conditions[0].progress,
                    qn.quests[0].conditions[0].status
                ),
                (13050221, 1, 2)
            );
        }
    }
    {
        let mut tx = store.begin().await.unwrap();
        let ach = tx
            .get_achieve(PlayerId(42), 13050221)
            .await
            .unwrap()
            .expect("missing achieve 13050221 progress");
        assert!(ach.count >= 1);
    }

    // 3. Collect lore file 10105002 (absent from area_relation_data) & voice region 501
    let col: pb::CollectingRsp = client
        .rpc(
            cmd::COLLECTING_REQ,
            cmd::COLLECTING_RSP,
            pb::CollectingReq {
                item_id: 10_105_002,
            },
        )
        .await;
    assert_eq!(col.status, OK);
    assert_eq!((col.collections[0].level, col.collections[0].exp), (1, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    let item_id = 10_105_002;
    // Paid, then unpaid: the client hides the file and keeps its claim button.
    let statuses: Vec<_> = col
        .collections
        .iter()
        .map(|c| c.item_map[&item_id].status)
        .collect();
    assert_eq!(
        statuses,
        [
            pb::RewardStatus::Reward as i32,
            pb::RewardStatus::NotReward as i32
        ]
    );
    let picked: Vec<_> = col
        .items
        .iter()
        .map(|item| item.main_item.as_ref().unwrap().item_id)
        .collect();
    assert_eq!(picked, [item_id]);
    let legacy_id = 10_605_001;
    let mut tx = store.begin().await.unwrap();
    tx.record_collected_item(PlayerId(42), legacy_id)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for id in [item_id, legacy_id] {
        for first in [true, false] {
            let reward: pb::CollectionRewardRsp = client
                .rpc(
                    cmd::COLLECTION_REWARD_REQ,
                    cmd::COLLECTION_REWARD_RSP,
                    pb::CollectionRewardReq { item_id: id },
                )
                .await;
            assert_eq!(reward.status, OK);
            assert_eq!(
                reward.collection_reward_data.unwrap().status,
                pb::RewardStatus::Reward as i32
            );
            assert_eq!(reward.items.len(), usize::from(first));
            if first {
                assert_eq!(reward.items[0].main_item.as_ref().unwrap().item_id, 101);
                let _ = client.pack_notice().await;
            }
        }
    }
    let vr: pb::CollectVoiceRegionRsp = client
        .rpc(
            cmd::COLLECT_VOICE_REGION_REQ,
            cmd::COLLECT_VOICE_REGION_RSP,
            pb::CollectVoiceRegionReq { voice_id: 501 },
        )
        .await;
    assert_eq!(vr.status, OK);
    // C07: Re-sending voice region 501 from another scene must never overwrite scene 5.
    let _enter9999_vr: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    let _ = client.next().await; // SceneDataNotice
    let _ = client.next().await; // ServerSceneSyncDataNotice
    let vr_dup: pb::CollectVoiceRegionRsp = client
        .rpc(
            cmd::COLLECT_VOICE_REGION_REQ,
            cmd::COLLECT_VOICE_REGION_RSP,
            pb::CollectVoiceRegionReq { voice_id: 501 },
        )
        .await;
    assert_eq!(vr_dup.status, OK);
    let _reenter5_vr: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 5,
                ..Default::default()
            },
        )
        .await;
    let sd5_vr: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert!(sd5_vr.data.unwrap().region_voices.contains(&501));
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // 4. Live movement sync (-4.24, 186.55, 42.33) with dp=0 (native hundredths), then idle (0,0,0),
    // enter Abyss without explicit overworld pos, send bogus pos inside Abyss, exit -> must return to (-4.24, 186.55, 42.33)!
    for (x, y, z, yaw) in [(-424, 18655, 4233, 25283), (0, 0, 0, 0)] {
        let rec: pb::PlayerSceneRecordRsp = client
            .rpc(
                cmd::PLAYER_SCENE_RECORD_REQ,
                cmd::PLAYER_SCENE_RECORD_RSP,
                pb::PlayerSceneRecordReq {
                    data: Some(pb::PlayerRecorderData {
                        char_recorder_data_lst: vec![pb::CharacterRecorderData {
                            char_id: 101,
                            pos: Some(pb::Vector3 {
                                x,
                                y,
                                z,
                                decimal_places: 0,
                            }),
                            rot: Some(pb::Vector3 {
                                y: yaw,
                                decimal_places: 0,
                                ..Default::default()
                            }),
                            ..Default::default()
                        }],
                        ..Default::default()
                    }),
                },
            )
            .await;
        assert_eq!(rec.status, OK);
    }

    let enter_ab: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 99_030_001,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter_ab.status, OK);

    let in_ab_rec: pb::PlayerSceneRecordRsp = client
        .rpc(
            cmd::PLAYER_SCENE_RECORD_REQ,
            cmd::PLAYER_SCENE_RECORD_RSP,
            pb::PlayerSceneRecordReq {
                data: Some(pb::PlayerRecorderData {
                    char_recorder_data_lst: vec![pb::CharacterRecorderData {
                        char_id: 101,
                        pos: Some(pb::Vector3 {
                            x: 111,
                            y: 222,
                            z: 333,
                            decimal_places: 2,
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(in_ab_rec.status, OK);

    let exit_ab: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    assert_eq!((exit_ab.status, exit_ab.scene_id), (OK, 5));
    assert_eq!(client.next().await.msg_id(), cmd::CHANGE_SCENE_CHANNEL_RSP);
    let ret_sd: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let d5 = ret_sd.data.expect("missing SceneData on exit");
    assert_eq!(d5.scene_id, 5);
    assert!(
        !d5.flag_ids.contains(&51006),
        "cleared combat event flag 51006 must remain gone"
    );
    assert!(
        d5.collections.iter().any(|c| c.r#type == 1
            && c.item_map
                .get(&item_id)
                .is_some_and(|item| item.status == pb::RewardStatus::Reward as i32)),
        "collected document 10105002 must project in SceneData.collections so it despawns"
    );
    assert!(d5.region_voices.contains(&501));
    let ret_pos = d5.players[0]
        .team
        .as_ref()
        .and_then(|t| t.char1.as_ref())
        .and_then(|c| c.pos)
        .expect("missing return pos");
    assert_eq!(
        (ret_pos.x, ret_pos.y, ret_pos.z, ret_pos.decimal_places),
        (-424, 18655, 4233, 2)
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn pinned_cn_nov25_world_parity_chests_flags_and_collections() {
    use std::collections::BTreeSet;
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    for id in [10_101_001, 10_201_001, 10_301_001, 10_601_001] {
        assert_eq!(catalog.collection_read_reward(id), Some(101));
    }
    assert_eq!(catalog.collection_read_reward(10_401_001), None);

    // 1. Lore file 10105002 visible in Scene 5 while Snowdome 1016/1872 schema parity remains exact
    assert_eq!(
        catalog
            .scene_visible_collection_items(5)
            .get(&10_105_002)
            .copied(),
        Some(1)
    );
    let snow = catalog.scene_exploration_schema(1001).unwrap();
    assert_eq!(
        (
            snow.areas.len(),
            snow.scenics.len(),
            snow.challenges.len(),
            snow.riddles.len(),
            snow.collections.len(),
            snow.catalog_total
        ),
        (4, 3, 4, 6, 212, 229)
    );

    // 2. Quest 305022 (cond 13050221 -> 510060) & Quest 305034 (cond 13050341 -> 570020) unlock 51006 & 57002 in Scene 5
    let visible = catalog.scene_visible_flag_ids(
        5,
        &BTreeSet::new(),
        &[13050221, 13050341],
        &BTreeSet::new(),
    );
    assert!(
        visible.contains(&51006),
        "missing 奇特的甜点们[02] flag 51006 in {visible:?}"
    );
    assert!(
        visible.contains(&57002),
        "missing 保护区域装置[08] flag 57002 in {visible:?}"
    );
    let after_clear = catalog.scene_visible_flag_ids(
        5,
        &BTreeSet::new(),
        &[13050221, 13050341],
        &BTreeSet::from([510060]),
    );
    assert!(!after_clear.contains(&51006));
    assert!(after_clear.contains(&57002));

    // The prologue sends the player to see the waterwheel (scenic spot 1002, flag 10002), so its
    // flag waits for that quest and then stays. Every other scenic spot is there from the start.
    let waterwheel = |conditions: &[u32], seen: &[u32]| {
        catalog
            .scene_visible_flag_ids(
                1,
                &BTreeSet::new(),
                conditions,
                &seen.iter().copied().collect(),
            )
            .contains(&10_002)
    };
    assert!(!waterwheel(&[], &[]));
    assert!(waterwheel(&[11_000_741], &[]));
    assert!(waterwheel(&[], &[1002]));
    let from_start = |id: &u32| catalog.is_default_scene_flag(*id);
    assert!([10_001, 15_002, 15_101, 15_301].iter().all(from_start));
    // A dungeon the manual marks as locked, a battle, and an event dungeon it does not list.
    assert!(![15_009, 51_006, 15_401].iter().any(from_start));

    // 3. World chest loot at WL 5 never picks 1101507 or blank-name/broken-asset weapons, and scales to Lv 90..=100
    assert!(!catalog.is_valid_drop_weapon(1_101_507));
    let (min_lv, max_lv) = catalog.world_level_gear_range(5);
    assert_eq!((min_lv, max_lv), (90, 100));
    let mut saw_weapon = false;
    let mut saw_armor = false;
    let mut saw_weapon_substats = false;
    let mut saw_armor_substats = false;
    let unlocked = BTreeSet::from([1_101_401_u32, 2_115_001]);
    for seed in 1_u64..=200 {
        let loot = catalog.world_chest_loot(
            5,
            (seed % 400) as u32,
            105_001,
            50,
            5,
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15),
            &unlocked,
            lh_catalog::ChestLootModifiers::default(),
        );
        for (item_id, _) in loot {
            match catalog.item_tag(item_id) {
                Some(2) => {
                    assert!(
                        catalog.is_valid_drop_weapon(item_id),
                        "invalid weapon {item_id}"
                    );
                    assert!(
                        catalog
                            .item_display_name(item_id)
                            .is_some_and(|n| !n.trim().is_empty())
                    );
                    let span = max_lv - min_lv + 1;
                    let target = min_lv + ((seed >> 3) as u32 % span);
                    let scaled = catalog
                        .scaled_weapon_template_with_profile(
                            item_id,
                            target,
                            seed,
                            lh_catalog::GearRollProfile::NormalChest,
                        )
                        .unwrap();
                    let q = catalog.item_quality(item_id).unwrap_or(0);
                    if q >= 4 {
                        assert!((90..=100).contains(&scaled.level));
                    } else {
                        assert!((1..=100).contains(&scaled.level));
                    }
                    let atk = scaled.main_stats["attack"].as_u64().unwrap();
                    let crit = scaled.main_stats["critical_ratio"].as_u64().unwrap();
                    if q >= 4 {
                        assert!(
                            atk >= 1_000,
                            "WL5 purple/gold weapon {item_id} attack too low: {atk}"
                        );
                    } else {
                        assert!(atk > 0, "WL5 weapon {item_id} attack must be > 0");
                    }
                    assert!(
                        crit <= 100,
                        "WL5 weapon {item_id} critical_ratio out of 0..100 scale: {crit}"
                    );
                    saw_weapon_substats |= !scaled.sub_stats.as_array().unwrap().is_empty();
                    saw_weapon = true;
                }
                Some(3) => {
                    assert!(
                        catalog.is_valid_drop_armor(item_id),
                        "invalid armor {item_id}"
                    );
                    let span = max_lv - min_lv + 1;
                    let target = min_lv + ((seed >> 3) as u32 % span);
                    let scaled = catalog
                        .scaled_armor_template_with_profile(
                            item_id,
                            target,
                            seed,
                            lh_catalog::GearRollProfile::NormalChest,
                        )
                        .unwrap();
                    if catalog.item_quality(item_id).unwrap_or(0) >= 4 {
                        assert!((90..=100).contains(&scaled.level));
                    } else {
                        assert!((1..=100).contains(&scaled.level));
                    }
                    assert!(scaled.main_stats["main_property_val"].as_u64().unwrap() > 0);
                    saw_armor_substats |= !scaled.sub_stats.as_array().unwrap().is_empty();
                    saw_armor = true;
                }
                _ => {}
            }
        }
    }
    assert!(
        saw_weapon && saw_armor && saw_weapon_substats && saw_armor_substats,
        "expected weapons, armors, and substats across 200 WL5 chests"
    );

    let weapon_sub = catalog.scaled_weapon_template(1_401_501, 97, 42).unwrap();
    let w_subs = weapon_sub.sub_stats.as_array().unwrap();
    assert_eq!(
        w_subs.len(),
        3,
        "expected 3 substats on 1401501: {w_subs:?}"
    );
    assert!(
        w_subs
            .iter()
            .all(|s| s["value"].as_u64().unwrap_or(0) >= 10)
    );

    let armor_sub = catalog.scaled_armor_template(2_314_001, 97, 42).unwrap();
    let a_subs = armor_sub.sub_stats.as_array().unwrap();
    assert_eq!(
        a_subs.len(),
        2,
        "expected 2 substats on 2314001: {a_subs:?}"
    );
    assert!(
        a_subs
            .iter()
            .all(|s| s["value"].as_u64().unwrap_or(0) >= 10)
    );
}

#[tokio::test]
async fn world_parity2_challenge_chest_quest_chairs_garden_isolation_archaeology_and_training_dungeon()
 {
    use lh_application::handlers::garden_and_housing::GardenRepository;
    use lh_application::handlers::progression::ProgressionRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    use lh_domain::Placement;
    use lh_types::{FurnitureInstanceId, ItemTemplateId, PlayerId};

    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("world_parity2.sqlite3");
    let store = SqliteStore::open(&db_path, 4).await.unwrap();

    // Seed owner 42 with placed chair (7001 -> 5042306), non-chair (7002 -> 5042307),
    // and collected book/treasure item IDs (3701, 3702).
    let mut save42: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save42["profile"]["world_level"] = json!({"value": 1});
    save42["profile"]["level"] = json!({"value": 1});
    save42["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save42["characters"]["roster"].as_array_mut().unwrap() {
        c["appearance"] = json!({});
    }
    save42["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save42["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save42["boot_projections"] = json!({
        "m1_boot_v1_2.ability_nodes": {"state": "known"},
        "m1_boot_v1_2.treasure_illustration": {
            "state": "known",
            "utensil_reward": [],
            "book_reward": [],
            "achieves": [],
            "treasure_reward": [],
            "shovel_reward": []
        }
    });
    let stackables = save42["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (10_u32, 100_i64),
        (11, 200),
        (12, 1),
        (101, 5_000),
        (102, 500),
        (117, 2),
        (124, 150),
        (3701, 1),
        (3702, 1),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    let placed42 = save42["garden"]["placed_furniture"].as_array_mut().unwrap();
    placed42.push(json!({
        "furniture_instance_id": 7001, "furniture_item_id": 5042306,
        "pos_x": 1.0, "pos_y": 0.0, "pos_z": 1.0, "rot_x": 0.0, "rot_y": 0.0, "rot_z": 0.0, "layer_num": 1
    }));
    placed42.push(json!({
        "furniture_instance_id": 7002, "furniture_item_id": 5042307,
        "pos_x": 2.0, "pos_y": 0.0, "pos_z": 2.0, "rot_x": 0.0, "rot_y": 0.0, "rot_z": 0.0, "layer_num": 1
    }));
    save42["garden"]["furniture_num"] = json!(placed42.len());
    let from42 = CanonicalImport::parse(&serde_json::to_vec(&save42).unwrap()).unwrap();
    import_canonical(
        &store,
        &from42,
        &"a".repeat(64),
        "p42",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();

    {
        let mut tx = store.begin().await.unwrap();
        tx.replace_room_decor(PlayerId(42), &[(40_001, 1, 510_001)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Player_Energy_Max_Count", "values": ["600"]},
                {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                {"key": "Player_BattleBag_Max_Count", "values": ["30"]},
                {"key": "Player_Level_Max", "values": ["50"]},
                {"key": "MaxPublicChannelId", "values": ["10000"]},
                {"key": "Encounter_Box_ID", "values": ["300000"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({"scene": {"datas": [
                {"i_d": 9999, "new_scene_type": 2},
                {"i_d": 5, "new_scene_type": 1, "scene_config": 5},
                {"i_d": 1000, "new_scene_type": 1},
                {"i_d": 1, "new_scene_type": 1},
                {"i_d": 120301, "new_scene_type": 4}
            ]}}),
        ),
        (
            "data/Riddle.json",
            json!({"riddle": {"datas": [{
                "i_d": 3209, "new_gain_reward_type": 1, "new_repeat_gain_reward_type": 1,
                "reward_pool_i_d": 101, "repeat_reward_pool_i_d": 101
            }]}}),
        ),
        (
            "data/BattleEncounter.json",
            json!({"battle_encounter": {"datas": [
                {"i_d": 6055, "is_special": true},
                {"i_d": 6056}
            ]}}),
        ),
        (
            "data/Challenge.json",
            json!({"challenge": {"datas": [
                {"i_d": 305004, "new_challenge_type": 2, "new_gain_reward_type": 1, "new_repeat_gain_reward_type": 1, "star_timer1": 30, "star_timer2": 60, "star_timer3": 90, "reward_i_d": 101}
            ]}}),
        ),
        (
            "data/Quest.json",
            json!({
                "quest": {"datas": [
                    {"i_d": 305022, "new_type": 2, "quest_group": 30502, "condition_set_group_i_d": 305022, "reward": 101},
                    {"i_d": 305023, "new_type": 2, "quest_group": 30502, "condition_set_group_i_d": 305023, "reward": 101}
                ]},
                "quest_resource": {"datas": [
                    {"i_d": 305022, "quest_resource_items": [{"scene_i_d": 5, "new_quest_resource_type": 1, "quest_resource_i_d": 51006}]},
                    {"i_d": 305023, "quest_resource_items": [{"scene_i_d": 5, "new_quest_resource_type": 1, "quest_resource_i_d": 51007}]}
                ]},
                "condition_set_group": {"datas": [
                    {"i_d": 305022, "quest_condition_set": [{"achieve_condition_i_d": [13050221]}]},
                    {"i_d": 305023, "quest_condition_set": [{"achieve_condition_i_d": [13050231]}]}
                ]}
            }),
        ),
        (
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 13050221, "param": [510060], "new_achieve_condition": 4, "count_param": 1},
                {"i_d": 13050231, "param": [510061], "new_achieve_condition": 4, "count_param": 1}
            ]}}),
        ),
        (
            "data/Flag.json",
            json!({"flag": {"datas": [{"i_d": 51006, "icon_i_d": 4, "scene_i_d": 5, "flag_group_info": [{"index": 1, "relation_i_d": 510060}]},
                {"i_d": 51007, "icon_i_d": 4, "scene_i_d": 5, "flag_group_info": [{"index": 1, "relation_i_d": 510061}]}
            ]}}),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 10, "new_bag_item_tag": 1, "in_battle_bag": false},
                    {"i_d": 101, "new_bag_item_tag": 1, "in_battle_bag": false},
                    {"i_d": 102, "quality": 3, "new_bag_item_tag": 9, "in_battle_bag": false},
                    {"i_d": 190, "quality": 1, "new_bag_item_tag": 19, "in_battle_bag": false},
                    {"i_d": 191, "quality": 2, "new_bag_item_tag": 19, "in_battle_bag": false},
                    {"i_d": 192, "quality": 3, "new_bag_item_tag": 19, "in_battle_bag": false},
                    {"i_d": 3701, "new_bag_item_tag": 1, "in_battle_bag": false},
                    {"i_d": 3702, "new_bag_item_tag": 1, "in_battle_bag": false},
                    {"i_d": 5042306, "new_bag_item_tag": 9, "in_battle_bag": false},
                    {"i_d": 5042307, "new_bag_item_tag": 9, "in_battle_bag": false},
                    {"i_d": 5042601, "new_bag_item_tag": 9, "in_battle_bag": false},
                    {"i_d": 5040006, "new_bag_item_tag": 9, "in_battle_bag": false},
                    {"i_d": 1101301, "new_bag_item_tag": 2, "in_battle_bag": true}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 1, "new_tag": 1, "in_battle_bag": false},
                    {"i_d": 2, "new_tag": 2, "in_battle_bag": true},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/HomeItem.json",
            json!({"home_item": {"datas": [
                {"i_d": 5042306, "item_i_d": 5042306, "new_home_item_type": 1},
                {"i_d": 5042307, "item_i_d": 5042307, "new_home_item_type": 2},
                {"i_d":31000, "home_item_point_num":1},
                {"i_d":5042601}, {"i_d":5040006}
            ]}}),
        ),
        (
            "data/Weapon.json",
            json!({
                "weapon": {"datas": [{"i_d": 1101301, "new_weapon_system_type": 1, "weapon_property_i_d": 1}]},
                "weapon_property": {"datas": [{"i_d": 1, "weapon_property_group_info": [{"min_level": 1, "max_level": 100, "min_attack": 10, "min_damage_balance": 0.5, "min_critical_ratio": 0.05}]}]},
                "weapon_strengthen": {"datas": []},
                "weapon_disassemble": {"datas": []}
            }),
        ),
        (
            "data/Reward.json",
            json!({
                "reward_pool": {"datas": [{"i_d": 101, "reward_pool_group": [{"reward_pool_group_i_d": 101}]}]},
                "reward_item_pool": {"datas": [{"i_d": 101, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 250, "item_max_count": 250}]}]}
            }),
        ),
        (
            "data/TreasureBox.json",
            json!({
                "treasure_box": {"datas": [
                    {"i_d": 300000, "relate_i_d": 101, "new_treasure_box_type": 2},
                    {"i_d": 3301, "relate_i_d": 101, "new_treasure_box_type": 1}
                ]},
                "encounter_treasure_box": {"datas": [{"i_d": 300000, "disappear_time": 120}]}
            }),
        ),
        (
            "data/Dungeon.json",
            json!({
                "dungeon": {"datas": [{
                    "i_d": 120301,
                    "new_mission_type": 7,
                    "new_consumption_mode": 2,
                    "item_i_d": 10,
                    "item_num": 20,
                    "monster_lv": 97,
                    "reward_i_d": 101,
                    "show_reward_i_d": 7001,
                    "dungeon_i_d": 0,
                    "star_timer1": 240,
                    "star_timer2": 180,
                    "star_timer3": 120
                }]},
                "dungeon_quest": {"datas": []}
            }),
        ),
        (
            "data/Manual.json",
            json!({"manual_show_reward": {"datas": [
                {"i_d": 7001, "manual_reward_items": [
                    {"item_i_d": 101, "show_num": 1500},
                    {"item_i_d": 1101301, "show_num": 1}
                ]}
            ]}}),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Scenes": [
                    {"ID": 9999, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]},
                    {"ID": 5, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]},
                    {"ID": 1000, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]},
                    {"ID": 1, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]}
                ],
                "Dungeons": [
                    {"ID": 120301, "Born": [{"Position": {"x": 5.0, "y": 1.0, "z": 5.0}}], "CollectionTreasureInfos": [{"Index": 0, "ID": 3301}]}
                ]
            }),
        ),
        (
            "data/Book.json",
            json!({"book": {"datas": [{"i_d": 3701, "collection_i_d": 3701}]}}),
        ),
        (
            "data/Treasure.json",
            json!({"treasure": {"datas": [{"i_d": 3702, "collection_i_d": 3702}]}}),
        ),
        (
            "data/Utensil.json",
            json!({"utensil": {"datas": [{"i_d": 3703, "collection_i_d": 3703}]}}),
        ),
        (
            "data/Shovel.json",
            json!({"shovel": {"datas": [{"i_d": 3704, "collection_i_d": 3704}]}}),
        ),
        (
            "data/ArchaeologyAchieve.json",
            json!({
                "archaeology_achieve": {"datas": [
                    {"i_d": 101, "new_archaeology_type": 0, "items": [{"achieve_i_d": 3801, "reward_i_d": 101}]},
                    {"i_d": 102, "new_archaeology_type": 1, "items": [{"achieve_i_d": 3802, "reward_i_d": 101}]},
                    {"i_d": 103, "new_archaeology_type": 2, "items": [{"achieve_i_d": 3803, "reward_i_d": 101}]}
                ]}
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "world_parity2", entries.clone());
    let catalog2 = build_exploration_test_catalog(dir.path(), "world_parity2_relog", entries);

    // Seed a second player (PlayerId(91)) with Halloween/voxel furniture + foreign room_decor
    // so Scene 9999 owner-scoping isolation is exercised against real multi-account rows in SQLite.
    {
        use lh_application::{ProvisionPlayer, canonical::seed_profile};
        use lh_types::UidTier;
        let utc = store.utc_now().await.unwrap();
        let foreign_profile = seed_profile(
            &store,
            &catalog.0,
            &mut crate::fixture::FixtureRandom(5),
            ProvisionPlayer {
                account_type: 0,
                sdk_uid: "foreign-world-parity2".into(),
                player: PlayerId(91),
                name: "ForeignExplorer".into(),
                tier: UidTier::Standard,
                world_level: 0.try_into().unwrap(),
                scene: lh_domain::GardenChannel::SCENE,
                utc,
            },
        )
        .await
        .unwrap();
        let other = foreign_profile.id();
        let mut tx = store.begin().await.unwrap();
        lh_application::handlers::item_ops::grant_items(
            &mut tx,
            &catalog.0,
            other,
            &[(5042601, 1), (5040006, 1)],
        )
        .await
        .unwrap();
        tx.edit_layout(
            other,
            "seed",
            lh_application::layout::LayoutEdit::Place(
                Placement::new(
                    FurnitureInstanceId(8801),
                    ItemTemplateId(5042601),
                    [0.0, 0.0, 0.0],
                    [0.0, 0.0, 0.0],
                    1,
                )
                .unwrap(),
            ),
            &catalog.0,
        )
        .await
        .unwrap();
        tx.edit_layout(
            other,
            "seed",
            lh_application::layout::LayoutEdit::Place(
                Placement::new(
                    FurnitureInstanceId(8802),
                    ItemTemplateId(5040006),
                    [1.0, 0.0, 1.0],
                    [0.0, 0.0, 0.0],
                    1,
                )
                .unwrap(),
            ),
            &catalog.0,
        )
        .await
        .unwrap();
        tx.replace_room_decor(other, &[(40_002, 1, 599_999)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Defect 6: Archaeology achieves non-empty with live collection counts for types 0..=2
    let tri: pb::TreasureIllustrationInfoRsp = client
        .rpc(
            cmd::TREASURE_ILLUSTRATION_INFO_REQ,
            cmd::TREASURE_ILLUSTRATION_INFO_RSP,
            pb::TreasureIllustrationInfoReq {},
        )
        .await;
    assert_eq!(tri.status, OK);
    assert_eq!(tri.achieves.len(), 3);
    let find_ach = |aid: u32| {
        tri.achieves
            .iter()
            .flat_map(|g| &g.treasure_achieve)
            .find(|a| a.achieve_id == aid)
            .unwrap()
            .count
    };
    assert_eq!(find_ach(3801), 1, "book 3701 collected");
    assert_eq!(find_ach(3802), 1, "treasure 3702 collected");
    assert_eq!(find_ach(3803), 0, "utensil 3703 not yet collected");

    // Defect 4 & 5: Scene 1000 chair OK, return to Garden 9999 -> strict owner isolation & chair OK, invalid furniture 12
    let enter1000: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1000,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter1000.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let sit1000: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 1001,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(sit1000.status, OK);

    let enter9999: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter9999.status, OK);
    let sd9999: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let d9999 = sd9999.data.unwrap();
    let garden = d9999.scene_garden_data.expect("missing scene_garden_data");
    assert!(
        !garden
            .garden_furniture_info_map
            .values()
            .any(|f| f.furniture_item_id == 5042601 || f.furniture_item_id == 5040006),
        "foreign furniture leaked into 9999"
    );
    assert_eq!(
        d9999.room_decor_list,
        vec![pb::RoomDecorData {
            decor_id: 40_001,
            pos_id: 1,
            item_id: 510_001,
        }]
    );

    let sit_chair: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 7001,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(sit_chair.status, OK);
    let place_char: pb::GardenPlaceCharacterRsp = client
        .rpc(
            cmd::GARDEN_PLACE_CHARACTER_REQ,
            cmd::GARDEN_PLACE_CHARACTER_RSP,
            pb::GardenPlaceCharacterReq {
                character_id: 101,
                furniture_id: 7001,
                seat_id: 1,
                is_remove: false,
            },
        )
        .await;
    assert_eq!(place_char.status, OK);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::GARDEN_PLACE_CHARACTER_NOTICE
    );
    let bad_chair: pb::SceneSitChairRsp = client
        .rpc(
            cmd::SCENE_SIT_CHAIR_REQ,
            cmd::SCENE_SIT_CHAIR_RSP,
            pb::SceneSitChairReq {
                chair_id: 7002,
                seat_id: 0,
                is_sit: true,
            },
        )
        .await;
    assert_eq!(bad_chair.status, 12);
    let bad_place: pb::GardenPlaceCharacterRsp = client
        .rpc(
            cmd::GARDEN_PLACE_CHARACTER_REQ,
            cmd::GARDEN_PLACE_CHARACTER_RSP,
            pb::GardenPlaceCharacterReq {
                character_id: 101,
                furniture_id: 999_999,
                seat_id: 0,
                is_remove: false,
            },
        )
        .await;
    assert_eq!(bad_place.status, 12);

    let plaza: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                channel_label: 64,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        (plaza.status, plaza.channel_label, plaza.target_player_id),
        (OK, 64, 0)
    );
    let public: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let public = public.data.unwrap();
    assert!(public.scene_garden_data.is_none() && public.placed_characters.is_empty());
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let remove: pb::GardenFurnitureRemoveAllRsp = client
        .rpc(
            cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
            cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
            pb::GardenFurnitureRemoveAllReq::default(),
        )
        .await;
    assert_ne!(remove.status, OK);
    let own: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                ..Default::default()
            },
        )
        .await;
    assert_eq!((own.status, own.target_player_id), (OK, 42));
    let restored: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        restored
            .data
            .unwrap()
            .scene_garden_data
            .unwrap()
            .garden_furniture_info_map,
        garden.garden_furniture_info_map
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    // Defect 1: Scene 5 Timed Challenge finish allocates dynamic chest 300000 -> open -> pickup
    let enter5: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 5,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter5.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    let ch_start: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 305004,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch_start.status, OK);
    let ch: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 305004,
                battle_state: 1,
                use_time: 18,
            },
        )
        .await;
    assert_eq!(ch.status, OK);
    let dyn_box = ch
        .dynamic_treasure_box_base_info
        .expect("expected dynamic chest 300000 on reward_type=1 challenge");
    assert_eq!(dyn_box.box_id, 300000);
    assert!(dyn_box.index >= 1_000_001);

    let open_ch: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 0,
                box_type: 1,
                treasure_box_index: dyn_box.index,
            },
        )
        .await;
    assert_eq!(open_ch.status, OK);
    assert!(!open_ch.items.is_empty());

    let pick_ch: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 0,
                box_type: 1,
                box_index: dyn_box.index,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(pick_ch.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    for (state, win) in [(0, false), (3, false), (0, false), (1, true)] {
        let rsp: pb::RiddleStateUpdateRsp = client
            .rpc(
                cmd::RIDDLE_STATE_UPDATE_REQ,
                cmd::RIDDLE_STATE_UPDATE_RSP,
                pb::RiddleStateUpdateReq {
                    riddle_id: 3209,
                    battle_state: state,
                    is_win: win,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
        assert_eq!(rsp.dynamic_treasure_box_base_info.is_some(), win);
    }
    let enc_normal: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 6056,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(enc_normal.status, OK);
    assert!(enc_normal.dynamic_treasure_box_base_info.is_none());
    assert_eq!(enc_normal.encounter.unwrap().box_id, 0);

    let enc: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 6055,
                battle_state: 1,
            },
        )
        .await;
    let chest = enc.dynamic_treasure_box_base_info.unwrap();
    assert_eq!(enc.encounter.unwrap().box_id, chest.box_id);
    assert!(chest.index > dyn_box.index + 1);
    // Defect 2: Accept quest 305022 -> finish battle 510060 -> QUEST_NOTICE status=2 -> persists across relog
    let acc: pb::AcceptQuestRsp = client
        .rpc(
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 305022,
                quest_type: 2,
            },
        )
        .await;
    assert_eq!(acc.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::FLAG_UNLOCK_ADD_NOTICE);
    let fb: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 510060,
                battle_state: 1,
                mission_type: 0,
            },
        )
        .await;
    assert_eq!(fb.status, OK);
    assert!(fb.dynamic_treasure_box_base_info.is_some());
    assert_eq!(
        client.next().await.msg_id(),
        cmd::FLAG_UN_LOCK_REMOVE_NOTICE
    );
    let qn: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        (
            qn.quests[0].quest_id,
            qn.quests[0].status,
            qn.quests[0].conditions[0].progress
        ),
        (305022, 2, 1)
    );

    // Defect 7: Training dungeon 120301 (new_mission_type=7, new_consumption_mode=2) -> enter does NOT spend Vitality,
    // clear -> TreasureBoxOpen returns Manual rewards -> Pickup debits 20 Vitality once & grants weapon+gold, re-enter resets box.
    let vit_before = store
        .energy_vitality_state(PlayerId(42))
        .await
        .unwrap()
        .vitality;
    let d_enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 120301,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(d_enter.status, OK);
    assert_eq!(
        store
            .energy_vitality_state(PlayerId(42))
            .await
            .unwrap()
            .vitality,
        vit_before
    );

    let d_fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(d_fin.status, OK);

    let d_open: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_eq!(d_open.status, OK);
    assert!(
        !d_open.items.is_empty(),
        "expected Manual reward items in training dungeon chest"
    );

    let d_pick: pb::TreasureBoxPickupRsp = client
        .rpc(
            cmd::TREASURE_BOX_PICKUP_REQ,
            cmd::TREASURE_BOX_PICKUP_RSP,
            pb::TreasureBoxPickupReq {
                loc_type: 1,
                box_type: 0,
                box_index: 0,
                pick_index: -1,
            },
        )
        .await;
    assert_eq!(d_pick.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    assert_eq!(
        store
            .energy_vitality_state(PlayerId(42))
            .await
            .unwrap()
            .vitality,
        vit_before - 20
    );

    // Repeat-enter resets chest for another clear without 4505 already-opened lock
    let d_rep: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            pb::DungeonRepeatEnterReq {
                char1: 101,
                char2: 0,
                char3: 0,
            },
        )
        .await;
    assert_eq!(d_rep.status, OK);
    let d_fin2: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(d_fin2.status, OK);
    let d_open2: pb::TreasureBoxOpenRsp = client
        .rpc(
            cmd::TREASURE_BOX_OPEN_REQ,
            cmd::TREASURE_BOX_OPEN_RSP,
            pb::TreasureBoxOpenReq {
                loc_type: 1,
                box_type: 0,
                treasure_box_index: 0,
            },
        )
        .await;
    assert_eq!(d_open2.status, OK);
    let d_exit: pb::DungeonExitRsp = client
        .rpc(
            cmd::DUNGEON_EXIT_REQ,
            cmd::DUNGEON_EXIT_RSP,
            pb::DungeonExitReq {
                is_force_exit: true,
            },
        )
        .await;
    assert_eq!(d_exit.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::CHANGE_SCENE_CHANNEL_RSP);
    assert_eq!(client.next().await.msg_id(), cmd::SCENE_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    // Relog / reopen DB check: quest 305022 stays completed (status = 2)
    let reopened = SqliteStore::open(&db_path, 4).await.unwrap();
    {
        let mut tx = reopened.begin().await.unwrap();
        let q = tx
            .get_quest(PlayerId(42), 305022)
            .await
            .unwrap()
            .expect("persisted quest 305022 missing after reopen");
        assert_eq!(q.status, 2);
    }
    let (addr, shutdown, task) = spawn_server(&reopened, catalog2, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let request = pb::ClaimQuestRewardReq {
        quest_id: 305022,
        quest_type: 2,
    };
    let paid: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            request,
        )
        .await;
    assert_eq!(paid.status, OK);
    assert_eq!(paid.items.len(), 1);
    assert_eq!(client.next().await.msg_id(), cmd::FLAG_UNLOCK_ADD_NOTICE);
    let notice: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(notice.quests.len(), 2);
    assert_eq!(notice.quests[0], paid.quest.unwrap());
    assert_eq!(notice.quests[0].conditions[0].status, 3);
    assert_eq!(
        (notice.quests[1].quest_id, notice.quests[1].status),
        (305023, 1)
    );
    assert_eq!(notice.quests[1].conditions[0].progress, 0);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    let retry: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            request,
        )
        .await;
    assert!(retry.items.is_empty());
    assert_eq!(retry.quest.unwrap().complete_count, 1);
    let notice: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(notice.quests.len(), 1);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    reopened.close().await;
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn pinned_cn_nov25_world_parity2_placeholders_challenges_and_training_dungeons() {
    use serde_json::Value;
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    // Defect 3: All dev/placeholder armors (suit_index >= 8 or dev text like 打击系-M-橙-008 / 打击系-R-橙-008) rejected
    assert!(
        !catalog.is_valid_drop_armor(2_225_008),
        "dev placeholder 2225008 must be rejected"
    );
    assert!(
        !catalog.is_valid_drop_armor(2_235_008),
        "dev placeholder 2235008 must be rejected"
    );
    for row in catalog.rows("Armor", "armor") {
        let Some(id) = row
            .get("i_d")
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
        else {
            continue;
        };
        if row.get("suit_index").and_then(Value::as_u64).unwrap_or(0) >= 8 {
            assert!(
                !catalog.is_valid_drop_armor(id),
                "suit_index >= 8 armor {id} must be rejected"
            );
        }
    }
    for seed in 1_u64..=1_000 {
        for (iid, _) in catalog.world_chest_loot(
            5,
            (seed % 300) as u32,
            105_001,
            50,
            5,
            seed,
            &BTreeSet::new(),
            lh_catalog::ChestLootModifiers::default(),
        ) {
            if catalog.item_tag(iid) == Some(2) {
                assert!(
                    catalog.is_valid_drop_weapon(iid),
                    "WL5 chest dropped invalid weapon {iid}"
                );
            } else if catalog.item_tag(iid) == Some(3) {
                assert!(
                    catalog.is_valid_drop_armor(iid),
                    "WL5 chest dropped invalid armor {iid}"
                );
            }
        }
    }

    // Defect 1: Challenge 305004 & dynamic box 300000
    assert_eq!(catalog.default_encounter_box_id(), Some(300_000));
    let ch_row = catalog
        .challenge_row(305_004)
        .expect("missing challenge 305004");
    assert_eq!(ch_row["new_gain_reward_type"].as_u64(), Some(1));
    assert_eq!(ch_row["new_repeat_gain_reward_type"].as_u64(), Some(1));
    let (disappear_s, _) = catalog.encounter_treasure_box_disappear(300_000);
    assert!(disappear_s > 0);

    // Defect 7: Training dungeon 120301 has chest index 0 and resolves scaled loot via Manual.manual_show_reward
    let d_boxes = catalog
        .dungeon_treasure_boxes(120_301)
        .expect("missing 120301 CollectionTreasureInfos");
    assert!(!d_boxes.is_empty());
    let rule = catalog.dungeon_reward_rule(120_301).unwrap();
    let loot = catalog
        .training_reward_v1(&rule, 42, &Default::default())
        .unwrap();
    let lv = rule.monster_level;
    assert!(
        !loot.is_empty(),
        "120301 dungeon_clear_chest_loot returned empty"
    );
    assert!(lv >= 1);
}

#[test]
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
fn pinned_world_parity3_event_joins_boxes_and_home_channels() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let mut events = 0;
    for row in catalog.rows("Quest", "quest") {
        if row["new_type"] != 2 {
            continue;
        }
        let id = row["i_d"].as_u64().unwrap() as u32;
        let (scene, flag, battle) = catalog.event_mission(id).expect("missing event join");
        let cfg = catalog.flag_row(flag).unwrap();
        assert_eq!(cfg["scene_i_d"], scene);
        assert!(catalog.flag_relations(flag).contains(&battle));
        events += 1;
    }
    assert_eq!(events, 138);
    assert_eq!(catalog.event_mission(301043), Some((1, 16005, 160050)));
    for (file, table) in [("Challenge", "challenge"), ("Riddle", "riddle")] {
        for row in catalog.rows(file, table) {
            for prefix in ["", "repeat_"] {
                assert_eq!(row[format!("new_{prefix}gain_reward_type")], 1);
                if file == "Riddle" {
                    let pool = row[format!("{prefix}reward_pool_i_d")].as_u64().unwrap() as u32;
                    assert!(!catalog.reward_items(pool, 50).unwrap().is_empty());
                    assert!(
                        catalog
                            .row("TreasureBox", "riddle_treasure_box", pool)
                            .is_some()
                    );
                }
            }
        }
    }
    assert_eq!(
        catalog.rows("BattleEncounter", "battle_encounter").len(),
        428
    );
    for flag in catalog.rows("Flag", "flag") {
        for group in flag["flag_group_info"].as_array().unwrap() {
            let mission = group["new_mission_type"].as_i64().unwrap_or(0) as i32;
            let scene = flag["scene_i_d"].as_u64().unwrap() as u32;
            let flag_id = flag["i_d"].as_u64().unwrap() as u32;
            let battle = group["relation_i_d"].as_u64().unwrap() as u32;
            assert_eq!(
                catalog.world_mission_matches(flag_id, battle, mission, scene),
                matches!(mission, 0 | 2 | 3 | 4 | 6)
            );
            assert!(!catalog.world_mission_matches(flag_id, battle, mission, scene + 1));
        }
    }
    assert_eq!(catalog.global_config_u32("MaxPublicChannelId"), Some(10000));
    assert_eq!(catalog.rows("Scene", "scene_theme").len(), 54);
    assert!(catalog.row("Scene", "scene", 64).is_none());
}

#[tokio::test]
async fn training_sweep_missing_preview_leaves_vitality_and_claim_untouched() {
    use lh_application::handlers::combat_and_dungeon::CombatDungeonRepository;
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    let (dir, store) = setup_batch4_5().await;
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(PlayerId(42), 10, 9, 40).await.unwrap();
    tx.upsert_dungeon(
        PlayerId(42),
        &lh_application::handlers::combat_and_dungeon::DungeonRow {
            dungeon_id: 4003,
            finish_times: 1,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (addr, stop, task) = spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, ..) = boot_client(addr).await;
    let before = store
        .read_test_stackable_balance(PlayerId(42), 10)
        .await
        .unwrap();
    assert!(before >= 20);
    for _ in 0..2 {
        let response: pb::DungeonSweepRsp = client
            .rpc(
                cmd::DUNGEON_SWEEP_REQ,
                cmd::DUNGEON_SWEEP_RSP,
                pb::DungeonSweepReq { dungeon_id: 4003 },
            )
            .await;
        assert_eq!(response.status, pb::StatusCode::CfgNotFound as i32);
        assert!(response.rewards.is_empty());
        assert_eq!(
            store
                .read_test_stackable_balance(PlayerId(42), 10)
                .await
                .unwrap(),
            before
        );
    }
    drop(client);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn dungeon_mode_one_enter_and_repeat_charge_once() {
    let (dir, store) = setup_batch4_5().await;
    let (addr, shutdown, task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut client, ..) = boot_client(addr).await;
    let player = PlayerId(42);
    use lh_application::handlers::item_ops::BatchInventoryRepository;
    use lh_application::ports::{Repository, UnitOfWork};
    let before = store.read_test_stackable_balance(player, 11).await.unwrap();
    let request = pb::DungeonEnterReq {
        dungeon_id: 4001,
        char1: 101,
        ..Default::default()
    };
    let opened: pb::DungeonEnterRsp = client
        .rpc(cmd::DUNGEON_ENTER_REQ, cmd::DUNGEON_ENTER_RSP, request)
        .await;
    assert_eq!(opened.status, OK);
    assert_eq!(
        store.read_test_stackable_balance(player, 11).await.unwrap(),
        before - 10
    );
    let repeat = pb::DungeonRepeatEnterReq {
        char1: 101,
        ..Default::default()
    };
    let result: pb::DungeonRepeatEnterRsp = client
        .rpc(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            cmd::DUNGEON_REPEAT_ENTER_RSP,
            repeat,
        )
        .await;
    assert_eq!(result.status, OK);
    assert_eq!(result.update_item.len(), 1);
    let packet = client.counters.packet_id;
    client
        .socket
        .send(Frame::message(
            cmd::DUNGEON_REPEAT_ENTER_REQ,
            packet,
            packet - 1,
            &repeat,
        ))
        .await
        .unwrap();
    let replay = client.next().await;
    assert_eq!(replay.msg_id(), cmd::DUNGEON_REPEAT_ENTER_RSP);
    assert_eq!(
        replay
            .decode_message::<pb::DungeonRepeatEnterRsp>()
            .unwrap(),
        result
    );
    assert_eq!(
        store.read_test_stackable_balance(player, 11).await.unwrap(),
        before - 20
    );
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.adjust_stackable(player, 11, 9, 30 - before)
            .await
            .unwrap(),
        Some(10)
    );
    tx.commit().await.unwrap();
    // Exercise two concurrent SQLite writers without replacing the first login.
    let (other, stop_other, other_task) =
        spawn_server(&store, batch4_5_catalog(dir.path()), credential()).await;
    let (mut peer, ..) = boot_client(other).await;
    let (left, right): (pb::DungeonEnterRsp, pb::DungeonEnterRsp) = tokio::join!(
        client.rpc(cmd::DUNGEON_ENTER_REQ, cmd::DUNGEON_ENTER_RSP, request),
        peer.rpc(cmd::DUNGEON_ENTER_REQ, cmd::DUNGEON_ENTER_RSP, request)
    );
    assert_ne!(left.status == OK, right.status == OK);
    assert_eq!(
        store.read_test_stackable_balance(player, 11).await.unwrap(),
        0
    );
    drop(peer);
    stop_other.cancel();
    other_task.await.unwrap();
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
fn w2b2_pinned_bossrush_season_and_stage_boundaries() {
    let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&path).unwrap();
    let seasons = catalog.rows("BossRush", "boss_rush_season");
    assert_eq!(seasons.len(), 14);
    let mut stages = 0;
    for season in seasons {
        let id = season["i_d"].as_u64().unwrap() as u32;
        let window = catalog.boss_rush_window(id).unwrap();
        for stage in catalog.boss_rush_stages(id) {
            let first = window.stage_opens(stage.begin_day);
            assert!(catalog.dungeon_row(stage.dungeon_id).is_some());
            assert!(
                catalog
                    .boss_rush_stage_open(id, stage.stage_index, first - 1)
                    .is_none()
            );
            assert_eq!(
                catalog.boss_rush_stage_open(id, stage.stage_index, first),
                Some(stage.clone())
            );
            assert!(
                catalog
                    .boss_rush_stage_open(id, stage.stage_index, window.end)
                    .is_some()
            );
            assert!(
                catalog
                    .boss_rush_stage_open(id, stage.stage_index, window.end + 1)
                    .is_none()
            );
            stages += 1;
        }
    }
    assert_eq!(stages, 42);
    let first = &catalog.boss_rush_stages(1001)[0];
    assert_eq!(
        (first.dungeon_id, first.max_hp, first.begin_day),
        (940001, 2_600_000, 1)
    );
    let abyss: Vec<_> = catalog
        .rows("Dungeon", "dungeon")
        .iter()
        .filter(|row| row["new_mission_type"] == 8)
        .map(|row| row["i_d"].as_u64().unwrap() as u32)
        .collect();
    assert_eq!(abyss.len(), 204);
    for id in abyss {
        assert!(catalog.dungeon_is_abyss(id));
        assert!(!catalog.dungeon_spawn_points(id).is_empty(), "{id}");
    }
}

#[tokio::test]
async fn w2b2_progress_facts_follow_commits_and_receipts() {
    use lh_application::ports::{CommandContext, InboundCommand};
    use lh_domain::{progress_fact::ProgressEvent, scene::SceneRoom};
    use lh_types::{ChallengeDurationMs, PlayerId};
    let (dir, store) = setup_batch4_5().await;
    let catalog = batch4_5_catalog(dir.path());
    let player = PlayerId(42);
    let room = SceneRoom {
        scene_id: 1,
        channel_id: 1,
        channel_label: 1,
        garden_owner: None,
    };
    let clock = super::super::SystemClock;
    let invoke = |key, msg_id, payload: Vec<u8>| {
        let ctx = CommandContext {
            store: &store,
            catalog: &catalog.0,
            player,
            room,
            scene_entered_at: None,
            clock: &clock,
            request_key: key,
            dungeon_return: None,
            garden_access: lh_application::layout::GardenAccessContext::Outside,
        };
        async move {
            let input = InboundCommand {
                msg_id,
                packet_id: 10,
                cs_seq_id: 9,
                payload: &payload,
            };
            super::super::dispatch::module_rpc(&ctx, &input)
                .await
                .unwrap()
                .unwrap()
        }
    };
    let flag = pb::FlagBattleStateUpdateReq {
        battle_id: 6001,
        battle_state: 1,
        mission_type: 1,
    };
    let out = invoke(
        "fact-flag",
        cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
        flag.encode_to_vec(),
    )
    .await;
    assert_eq!(
        out.progress_facts[0].event,
        ProgressEvent::MissionFinished {
            scene_id: 1,
            battle_id: 6001,
            mission_type: 1,
        }
    );
    assert!(
        invoke(
            "fact-flag",
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            flag.encode_to_vec()
        )
        .await
        .progress_facts
        .is_empty()
    );
    let enc = pb::BattleEncounterStateUpdateReq {
        encounter_id: 6101,
        battle_state: 1,
    };
    let out = invoke(
        "fact-enc",
        cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
        enc.encode_to_vec(),
    )
    .await;
    assert_eq!(
        out.progress_facts[0].event,
        ProgressEvent::EncounterWon {
            scene_id: 1,
            encounter_id: 6101
        }
    );
    let challenge_start = pb::ChallengeStateUpdateReq {
        challenge_id: 3001,
        battle_state: 0,
        use_time: 0,
    };
    let _ = invoke(
        "fact-challenge-start",
        cmd::CHALLENGE_STATE_UPDATE_REQ,
        challenge_start.encode_to_vec(),
    )
    .await;
    let challenge = pb::ChallengeStateUpdateReq {
        challenge_id: 3001,
        battle_state: 1,
        use_time: 2126,
    };
    let out = invoke(
        "fact-challenge",
        cmd::CHALLENGE_STATE_UPDATE_REQ,
        challenge.encode_to_vec(),
    )
    .await;
    assert!(
        matches!(out.progress_facts[0].event, ProgressEvent::ChallengeFinished { duration, .. }
        if duration == ChallengeDurationMs::from_wire(2126))
    );
    let riddle = pb::RiddleStateUpdateReq {
        riddle_id: 3101,
        battle_state: 1,
        is_win: true,
    };
    let out = invoke(
        "fact-riddle",
        cmd::RIDDLE_STATE_UPDATE_REQ,
        riddle.encode_to_vec(),
    )
    .await;
    assert_eq!(
        out.progress_facts[0].event,
        ProgressEvent::RiddleFinished {
            scene_id: 1,
            riddle_id: 3101,
            won: true,
            first_win: true
        }
    );
    let enter = pb::DungeonEnterReq {
        dungeon_id: 4001,
        char1: 101,
        ..Default::default()
    };
    let out = invoke("fact-enter", cmd::DUNGEON_ENTER_REQ, enter.encode_to_vec()).await;
    assert_eq!(out.reply.status, OK);
    assert!(out.progress_facts.is_empty());
    let out = invoke("fact-finish", cmd::DUNGEON_FINISH_REQ, vec![]).await;
    assert_eq!(out.reply.status, OK);
    assert!(
        matches!(&out.progress_facts[0].event, ProgressEvent::DungeonCleared { dungeon_id: 4001, run_id, .. } if run_id == "fact-enter")
    );
    assert!(
        invoke("fact-finish", cmd::DUNGEON_FINISH_REQ, vec![])
            .await
            .progress_facts
            .is_empty()
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog and canonical capture sidecar"]
async fn w2c1_canonical_active_quest_progress_for_all_29() {
    use lh_application::{
        handlers::progression::{ProgressionRepository, QuestConditionRow, QuestRow},
        ports::{CommandContext, Repository, UnitOfWork},
        progress_engine,
    };
    use lh_domain::{progress_fact::ProgressEvent, scene::SceneRoom};
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let capture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../OverField-LocalPlay/artifacts/beta1-world-parity3/lh-server.capture.json");
    let capture: Value = serde_json::from_slice(&fs::read(capture).unwrap()).unwrap();
    let active: Vec<_> = capture["quests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["status"] == 1)
        .collect();
    assert_eq!(active.len(), 29);
    let (dir, store) = setup_batch4_5().await;
    let player = PlayerId(42);
    let clock = super::super::SystemClock;
    let mut types = std::collections::BTreeSet::new();
    for row in active {
        let quest_id = row["quest_id"].as_u64().unwrap() as u32;
        let quest_type = catalog.quest_row(quest_id).unwrap()["new_type"]
            .as_i64()
            .unwrap_or(0) as i32;
        let source = row["conditions"].as_array().unwrap();
        assert_eq!(source.len(), 1);
        let cond = source[0]["condition_id"].as_u64().unwrap() as u32;
        assert!(
            catalog.quest_condition_ids(quest_id).contains(&cond),
            "{quest_id}/{cond}"
        );
        let rule = catalog.achieve_row(cond).unwrap();
        let kind = rule["new_achieve_condition"].as_u64().unwrap() as u32;
        types.insert(kind);
        assert!(progress_engine::producer_supported(kind));
        let target = rule["param"][0].as_u64().unwrap_or(0) as u32;
        let already = source[0]["progress"].as_u64().unwrap() as u32;
        let goal = catalog.achieve_count_param(cond);
        let room = SceneRoom {
            scene_id: target.max(1),
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        };
        let new = QuestRow {
            quest_id,
            quest_type,
            status: 1,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions: vec![QuestConditionRow {
                condition_id: cond,
                progress: already,
                status: 1,
            }],
        };
        let mut tx = store.begin().await.unwrap();
        tx.upsert_quest(player, &new).await.unwrap();
        for n in 0..goal.saturating_sub(already) {
            let event = match kind {
                4 => ProgressEvent::MissionFinished {
                    scene_id: room.scene_id,
                    battle_id: target,
                    mission_type: 0,
                },
                20 | 57 => ProgressEvent::ItemCrafted {
                    profession: if kind == 20 { 1 } else { 5 },
                    recipe_id: target,
                    item_id: target,
                    quantity: 1,
                },
                28 => ProgressEvent::FishCaught {
                    item_id: target,
                    quantity: 1,
                },
                40 => ProgressEvent::MechanismUsed {
                    mechanism_id: target,
                },
                62 | 65 | 66 | 67 | 70 | 72 => ProgressEvent::Gathered {
                    scene_id: 1,
                    tool: if kind <= 66 { kind - 61 } else { kind - 67 },
                    items: vec![(target, 1)],
                },
                74 => ProgressEvent::ActionPerformed {
                    action_id: 1,
                    emotion: true,
                },
                85 => ProgressEvent::ItemSpent {
                    item_id: 101,
                    quantity: goal - already,
                },
                104 => ProgressEvent::SideQuestClaimed {
                    quest_id: 303021,
                    scene_id: target,
                },
                176 => ProgressEvent::GardenLiked,
                _ => panic!("missing fact {quest_id}: {kind}"),
            };
            let key = format!("canonical-{quest_id}-{n}");
            let ctx = CommandContext {
                player,
                room,
                scene_entered_at: None,
                request_key: &key,
                catalog: &catalog,
                store: &store,
                clock: &clock,
                dungeon_return: None,
                garden_access: lh_application::layout::GardenAccessContext::Outside,
            };
            progress_engine::consume(&mut tx, &ctx, &key, vec![event])
                .await
                .unwrap();
            if kind == 85 {
                break;
            }
        }
        let row = tx.get_quest(player, quest_id).await.unwrap().unwrap();
        assert!(
            row.status >= 2 && row.conditions[0].progress >= goal,
            "{quest_id}/{cond}: {:?}",
            row.conditions
        );
        tx.rollback().await.unwrap();
    }
    assert_eq!(types.len(), 15);
    store.close().await;
    drop(dir);
}

fn w2c2_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("w2c2_catalog");
    fs::create_dir_all(cat_dir.join("data")).unwrap();
    let mut files = BTreeMap::new();
    let mut add = |name: &str, value: Value| {
        let bytes = serde_json::to_vec(&value).unwrap();
        fs::write(cat_dir.join(name), &bytes).unwrap();
        files.insert(
            name.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
    };

    add(
        "data/GlobalConfig.json",
        json!({
            "config": {
                "datas": [
                    {"key": "Init_Character_IDs", "values": ["101"]},
                    {"key": "Player_Energy_Max_Count", "values": ["600"]},
                    {"key": "Player_Energy_Buy_Times", "values": ["102:50:100"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_Vitality_Buy_Times", "values": ["102:50:60"]},
                    {"key": "SupplyBox_Random_Time", "values": ["10", "30"]},
                    {"key": "MoonStone_ChangeReward", "values": ["201"]},
                    {"key": "Gomoku_SubID", "values": ["202"]},
                    {"key": "Gomoku_SubIndex", "values": ["202"]},
                    {"key": "Player_Level_Max", "values": ["50"]}
                ]
            }
        }),
    );
    add(
        "data/Item.json",
        json!({
            "item": {
                "datas": [
                    {"i_d": 1, "new_bag_item_tag": 27},
                    {"i_d": 10, "new_bag_item_tag": 9},
                    {"i_d": 11, "new_bag_item_tag": 25},
                    {"i_d": 12, "new_bag_item_tag": 31},
                    {"i_d": 101, "new_bag_item_tag": 9},
                    {"i_d": 102, "new_bag_item_tag": 9},
                    {"i_d": 103, "new_bag_item_tag": 9},
                    {"i_d": 117, "new_bag_item_tag": 9},
                    {"i_d": 124, "new_bag_item_tag": 9},
                    {"i_d": 601, "new_bag_item_tag": 2},
                    {"i_d": 678, "new_bag_item_tag": 2},
                    {"i_d": 679, "new_bag_item_tag": 3},
                    {"i_d": 681, "new_bag_item_tag": 3},
                    {"i_d": 8001, "new_bag_item_tag": 21, "relate_i_d": 8001},
                    {"i_d": 54_000_001, "new_bag_item_tag": 5},
                    {"i_d": 102_000_001, "new_bag_item_tag": 24},
                    {"i_d": 110_001_011, "new_bag_item_tag": 23},
                    {"i_d": 110_001_012, "new_bag_item_tag": 23},
                    {"i_d": 100_000_022, "new_bag_item_tag": 22},
                    {"i_d": 100_000_032, "new_bag_item_tag": 22},
                    {"i_d": 100_000_033, "new_bag_item_tag": 22}
                ]
            }
        }),
    );
    add(
        "data/PlayerUnlock.json",
        json!({
            "player_unlock": {
                "datas": [
                    {"i_d": 100_000_011, "item_i_d": 100_000_011, "new_unlock_function_type": 12},
                    {"i_d": 100_000_022, "item_i_d": 100_000_022, "new_unlock_function_type": 23},
                    {"i_d": 100_000_032, "item_i_d": 100_000_032, "new_unlock_function_type": 0},
                    {"i_d": 100_000_033, "item_i_d": 100_000_033, "new_unlock_function_type": 0}
                ]
            }
        }),
    );
    add(
        "data/Reward.json",
        json!({
            "reward_pool": {
                "datas": [
                    {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]},
                    {"i_d": 202, "reward_pool_group": [{"reward_pool_group_i_d": 202}]},
                    {"i_d": 203, "reward_pool_group": [{"reward_pool_group_i_d": 203}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 30}]},
                    {"i_d": 202, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 20}]},
                    {"i_d": 203, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 50}]}
                ]
            }
        }),
    );
    let mut scenes =
        vec![json!({"i_d": 9999, "scene_name": "Synthetic garden", "gather_rule_i_d": 9999})];
    scenes.extend((1..=5).map(
        |id| json!({"i_d": id, "scene_name": "World", "new_scene_type": 1, "gather_rule_i_d": id}),
    ));
    scenes.push(json!({"i_d": 1001, "scene_name": "Area 1001", "new_scene_type": 3}));
    add("data/Scene.json", json!({"scene": {"datas": scenes}}));
    add(
        "data/ScenesConfigAsset.json",
        json!({"Scenes": [{"ID": 9999}, {"ID": 1, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]}, {"ID": 2}, {"ID": 1001}],
               "Dungeons": [{"ID": 11_107, "CoinInfos": [{"Index": 0, "ID": 999}]}]}),
    );
    add(
        "data/Monster.json",
        json!({"monster_character_data": {"datas": [{"i_d": 6201, "new_tag": 1}]}}),
    );
    add(
        "data/Character.json",
        json!({
            "character": {"datas": [{"i_d": 101, "new_weapon_system_type": 7}, {"i_d": 102, "new_weapon_system_type": 7}]},
            "level": {"datas": []},
            "level_rule": {"datas": []},
            "character_star": {"datas": []},
            "character_achieve": {"datas": []},
            "character_achieve_reward": {"datas": []}
        }),
    );
    add(
        "data/Weapon.json",
        json!({"weapon": {"datas": [{"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1}, {"i_d": 678, "new_weapon_system_type": 7, "weapon_property_i_d": 1}]}, "weapon_property": {"datas": []}, "weapon_strengthen": {"datas": []}, "weapon_disassemble": {"datas": []}}),
    );
    add(
        "data/Armor.json",
        json!({"armor": {"datas": [{"i_d": 679, "new_equip_type": 3, "armor_property_i_d": 1}, {"i_d": 681, "new_equip_type": 2, "armor_property_i_d": 1}]}, "armor_property": {"datas": []}, "armor_strengthen": {"datas": []}, "armor_disassemble": {"datas": []}}),
    );
    add(
        "data/Poster.json",
        json!({"poster": {"datas": [{"i_d": 54_000_001, "item_i_d": 54_000_001, "illustration_i_d": 54_000_001, "property_i_d": 1}]}, "poster_illustration": {"datas": []}, "poster_property": {"datas": []}}),
    );
    add(
        "data/Fashion.json",
        json!({"fashion_info": {"datas": [{"i_d": 8001}]}}),
    );
    add("data/Head.json", json!({"head": {"datas": [{"i_d": 777}]}}));
    let world_levels: Vec<_> = (1..=6)
        .map(|id| json!({"i_d": id, "level": id - 1, "monster_level": id * 10}))
        .collect();
    add(
        "data/Level.json",
        json!({"world_level": {"datas": world_levels}, "player_level": {"datas": [{"i_d": 1, "need_exp": 100}]}}),
    );
    add(
        "data/Quest.json",
        json!({
            "quest": {
                "datas": [
                    {"i_d": 301_011, "new_type": 2, "is_immed_reward": false, "first_reward": 201, "reward": 203, "condition_set_group_i_d": 7201},
                    {"i_d": 301_012, "new_type": 2, "is_immed_reward": false, "first_reward": 201, "reward": 203, "condition_set_group_i_d": 7202},
                    {"i_d": 301_013, "new_type": 2, "is_immed_reward": false, "first_reward": 201, "reward": 203, "condition_set_group_i_d": 7203},
                    {"i_d": 301_014, "new_type": 2, "is_immed_reward": false, "first_reward": 201, "reward": 203, "condition_set_group_i_d": 7204}
                ]
            },
            "quest_resource": {
                "datas": [
                    {"i_d": 301_011, "quest_resource_items": [{"new_quest_resource_type": 1, "quest_resource_i_d": 7001, "scene_i_d": 1}]},
                    {"i_d": 301_012, "quest_resource_items": [{"new_quest_resource_type": 1, "quest_resource_i_d": 7002, "scene_i_d": 1}]},
                    {"i_d": 301_013, "quest_resource_items": [{"new_quest_resource_type": 1, "quest_resource_i_d": 7003, "scene_i_d": 1}]},
                    {"i_d": 301_014, "quest_resource_items": [{"new_quest_resource_type": 1, "quest_resource_i_d": 7004, "scene_i_d": 1}]}
                ]
            },
            "condition_set_group": {
                "datas": [
                    {"i_d": 7201, "quest_condition_set": [{"achieve_condition_i_d": [7201]}]},
                    {"i_d": 7202, "quest_condition_set": [{"achieve_condition_i_d": [7202]}]},
                    {"i_d": 7203, "quest_condition_set": [{"achieve_condition_i_d": [7203]}]},
                    {"i_d": 7204, "quest_condition_set": [{"achieve_condition_i_d": [7204]}]}
                ]
            }
        }),
    );
    add(
        "data/Flag.json",
        json!({
            "flag": {
                "datas": [
                    {"i_d": 7001, "scene_i_d": 1, "icon_i_d": 1, "mission_type": 1, "flag_group_info": [{"relation_i_d": 7101}]},
                    {"i_d": 7002, "scene_i_d": 1, "icon_i_d": 1, "mission_type": 1, "flag_group_info": [{"relation_i_d": 7102}]},
                    {"i_d": 7003, "scene_i_d": 1, "icon_i_d": 1, "mission_type": 1, "flag_group_info": [{"relation_i_d": 7103}]},
                    {"i_d": 7004, "scene_i_d": 1, "icon_i_d": 1, "mission_type": 1, "flag_group_info": [{"relation_i_d": 7104}]},
                    {"i_d": 15_001, "scene_i_d": 1, "icon_i_d": 3, "flag_group_info": [{"relation_i_d": 11_107}]}
                ]
            }
        }),
    );
    add(
        "data/Achieve.json",
        json!({
            "achieve": {
                "datas": [
                    {"i_d": 7201, "new_achieve_condition": 4, "param": [7101], "count_param": 1},
                    {"i_d": 7202, "new_achieve_condition": 4, "param": [7102], "count_param": 1},
                    {"i_d": 7203, "new_achieve_condition": 4, "param": [7103], "count_param": 1},
                    {"i_d": 7204, "new_achieve_condition": 4, "param": [7104], "count_param": 1},
                    {"i_d": 10_141, "new_achieve_condition": 18, "param": [1001], "count_param": 3, "new_function_of_achievement": 0},
                    {"i_d": 60_000_218, "new_achieve_condition": 130, "param": [100_001], "count_param": 1, "new_function_of_achievement": 23},
                    {"i_d": 150_101, "new_achieve_condition": 41, "param": [11_107, 1], "count_param": 1},
                    {"i_d": 150_102, "new_achieve_condition": 34, "param": [11_107], "count_param": 1}
                ]
            }
        }),
    );
    add(
        "data/AchieveQuest.json",
        json!({
            "achieve_quest": {
                "datas": [
                    {"i_d": 7001, "achieve_group_i_d": 7001, "reward_i_d": 201},
                    {"i_d": 7002, "achieve_group_i_d": 7002, "reward_i_d": 202}
                ]
            },
            "achieve_quest_group": {
                "datas": [
                    {"i_d": 7001, "achieve_quest_group_info": [{"achieve_condition_i_d": 10_141, "reward_i_d": 201}]},
                    {"i_d": 7002, "achieve_quest_group_info": [{"achieve_condition_i_d": 60_000_218, "reward_i_d": 202}]}
                ]
            }
        }),
    );
    add(
        "data/Area.json",
        json!({
            "area_data": {"datas": [{"i_d": 1001, "area_data_group": [{"area_i_d": 1001, "relevance_pool_i_d": 1001, "area_level_i_d": 1}]}]},
            "area_relation_data": {
                "datas": [{
                    "i_d": 1001,
                    "area_relation_data_group": [
                        {"challenge_i_d": 400_001},
                        {"challenge_i_d": 200_001},
                        {"challenge_i_d": 100_001},
                        {"riddle_i_d": 100_001}
                    ]
                }]
            },
            "area_level_data": {"datas": [{"i_d": 1, "area_level_data_group": [{"level": 1, "mission_pool_i_d": 1, "reward_i_d": 201}]}]},
            "area_mission_data": {"datas": [{"i_d": 1, "area_mission_data_group": [{"achieve_condition_i_d": 10_141}]}]}
        }),
    );
    add(
        "data/Challenge.json",
        json!({
            "challenge": {
                "datas": [
                    {"i_d": 400_001, "star_timer1": 30, "star_timer2": 60, "star_timer3": 90},
                    {"i_d": 200_001, "star_timer1": 30, "star_timer2": 60, "star_timer3": 90},
                    {"i_d": 100_001, "star_timer1": 30, "star_timer2": 60, "star_timer3": 90}
                ]
            }
        }),
    );
    add(
        "data/Riddle.json",
        json!({"riddle": {"datas": [{"i_d": 100_001}]}}),
    );
    add(
        "data/BattleEncounter.json",
        json!({"battle_encounter": {"datas": [{"i_d": 6101}]}}),
    );
    add(
        "data/Dungeon.json",
        json!({
            "dungeon": {
                "datas": [{
                    "i_d": 11_107,
                    "need_player_level": 1,
                    "use_character_max_number": 3,
                    "new_consumption_mode": 1,
                    "item_i_d": 11,
                    "item_num": 10,
                    "reward_i_d": 201,
                    "star_timer1": 60,
                    "star_timer2": 120,
                    "star_timer3": 180,
                    "dengeon_quest_i_d": 11
                }]
            },
            "dungeon_quest": {
                "datas": [{
                    "i_d": 11,
                    "dungeon_quest_group_info": [
                        {"achieve_condition_i_d": 150_101},
                        {"achieve_condition_i_d": 150_102}
                    ]
                }]
            }
        }),
    );
    add(
        "data/Manual.json",
        json!({
            "manual": {"datas": []},
            "manual_dungeon": {
                "datas": [{
                    "i_d": 1,
                    "manual_dungeon_items": [{
                        "flag_i_d": 15_001,
                        "reward_i_d": 201,
                        "un_lock_reward_i_d": 202
                    }]
                }]
            }
        }),
    );
    add(
        "data/Ability.json",
        json!({
            "ability": {
                "datas": [{
                    "i_d": 1010,
                    "need_item_i_d": 102_000_001,
                    "level_info": [
                        {"level": 1, "cost_item_i_d": 103, "cost_count": 10, "reward_item_i_d": 110_001_011},
                        {"level": 2, "cost_item_i_d": 103, "cost_count": 20, "reward_item_i_d": 110_001_012}
                    ]
                }]
            }
        }),
    );
    add(
        "data/PlayerAbility.json",
        json!({
            "player_ability": {
                "datas": [
                    {"i_d": 110_001_011, "para": 0.05},
                    {"i_d": 110_001_012, "para": 0.05}
                ]
            }
        }),
    );

    let manifest = serde_json::to_vec(&json!({
        "format": "overfield-derived-gamedata/v3",
        "profile": "m0_synthetic",
        "file_count": files.len(),
        "files": files
    }))
    .unwrap();
    fs::write(cat_dir.join(MANIFEST), &manifest).unwrap();
    VerifiedCatalog(Catalog::load(&cat_dir, &sha256(&manifest), "m0_synthetic").unwrap())
}

#[tokio::test]
async fn w2c2_event_slots_rotation_retry_and_legacy_projection() {
    use lh_application::{
        handlers::progression::{ProgressionRepository, QuestConditionRow, QuestRow},
        ports::{Repository, UnitOfWork},
    };
    let (dir, store) = setup_batch4_5().await;
    let catalog = w2c2_catalog(dir.path());
    let mut tx = store.begin().await.unwrap();
    tx.upsert_quest(
        PlayerId(42),
        &QuestRow {
            quest_id: 301_011,
            quest_type: 2,
            status: 1,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions: vec![QuestConditionRow {
                condition_id: 7201,
                progress: 0,
                status: 1,
            }],
        },
    )
    .await
    .unwrap();
    tx.upsert_quest(
        PlayerId(42),
        &QuestRow {
            quest_id: 301_014,
            quest_type: 2,
            status: 3,
            complete_count: 1,
            bonus_times: 0,
            activity_id: 0,
            conditions: vec![QuestConditionRow {
                condition_id: 7204,
                progress: 0,
                status: 2,
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, main_data, _, _) = boot_client(addr).await;
    let legacy = main_data
        .quest_detail
        .as_ref()
        .unwrap()
        .quests
        .iter()
        .find(|q| q.quest_id == 301_014)
        .unwrap();
    assert_eq!((legacy.status, legacy.conditions[0].status), (3, 3));

    // Legacy 3/2 submit: returns clean Finish(3) without paying or rotating.
    let before_101 = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|i| i.item_id == 101)
        .unwrap()
        .count;
    let legacy_rsp: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            pb::ClaimQuestRewardReq {
                quest_id: 301_014,
                quest_type: 2,
            },
        )
        .await;
    assert_eq!(legacy_rsp.status, OK);
    assert!(legacy_rsp.items.is_empty());
    let legacy_notice: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(legacy_notice.quests.len(), 1);
    assert_eq!(
        (
            legacy_notice.quests[0].quest_id,
            legacy_notice.quests[0].status,
            legacy_notice.quests[0].conditions[0].status
        ),
        (301_014, 3, 3)
    );
    let after_legacy_101 = store
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .iter()
        .find(|i| i.item_id == 101)
        .unwrap()
        .count;
    assert_eq!(after_legacy_101, before_101);

    // Rotation #1: complete 7101 -> submit 301_011 -> rotates to 301_012 (gen 1 -> 2).
    let bat1: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 7101,
                battle_state: 1,
                mission_type: 1,
            },
        )
        .await;
    assert_eq!(bat1.status, OK);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::FLAG_UN_LOCK_REMOVE_NOTICE
    );
    assert_eq!(client.next().await.msg_id(), cmd::QUEST_NOTICE);

    let req1 = pb::ClaimQuestRewardReq {
        quest_id: 301_011,
        quest_type: 2,
    };
    let (pkt1, seq1) = client.counters.next(cmd::CLAIM_QUEST_REWARD_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::CLAIM_QUEST_REWARD_REQ,
            pkt1,
            seq1,
            &req1,
        ))
        .await
        .unwrap();
    let rsp1: pb::ClaimQuestRewardRsp = client.next().await.decode_message().unwrap();
    assert_eq!(rsp1.status, OK);
    let rm1: pb::FlagUnLockRemoveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(rm1.flag_ids, vec![7001]);
    let add1: pb::FlagUnlockAddNotice = client.next().await.decode_message().unwrap();
    assert_eq!(add1.flag_ids, vec![7002]);
    let qn1: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(qn1.quests.len(), 2);
    assert_eq!(
        (
            qn1.quests[0].quest_id,
            qn1.quests[0].status,
            qn1.quests[0].conditions[0].status,
            qn1.quests[0].complete_count
        ),
        (301_011, 3, 3, 1)
    );
    assert_eq!((qn1.quests[1].quest_id, qn1.quests[1].status), (301_012, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Same-packet replay AND fresh-packet retry must not double-pay or rotate again.
    client
        .socket
        .send(Frame::message(
            cmd::CLAIM_QUEST_REWARD_REQ,
            pkt1,
            seq1,
            &req1,
        ))
        .await
        .unwrap();
    let replay1: pb::ClaimQuestRewardRsp = client.next().await.decode_message().unwrap();
    assert_eq!(replay1.status, OK);
    let retry1: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            req1,
        )
        .await;
    assert_eq!(retry1.status, OK);
    assert!(retry1.items.is_empty());
    assert_eq!(client.next().await.msg_id(), cmd::QUEST_NOTICE);

    let mut tx = store.begin().await.unwrap();
    let slots = tx.list_event_slots(PlayerId(42)).await.unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!((slots[0].quest_id, slots[0].generation), (301_012, 2));
    tx.rollback().await.unwrap();

    // Rotation #2: complete 7102 -> submit 301_012 -> rotates to 301_013 (gen 2 -> 3, no repeat).
    let bat2: pb::FlagBattleStateUpdateRsp = client
        .rpc(
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
            cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
            pb::FlagBattleStateUpdateReq {
                battle_id: 7102,
                battle_state: 1,
                mission_type: 1,
            },
        )
        .await;
    assert_eq!(bat2.status, OK);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::FLAG_UN_LOCK_REMOVE_NOTICE
    );
    assert_eq!(client.next().await.msg_id(), cmd::QUEST_NOTICE);
    let rsp2: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            pb::ClaimQuestRewardReq {
                quest_id: 301_012,
                quest_type: 2,
            },
        )
        .await;
    assert_eq!(rsp2.status, OK);
    let rm2: pb::FlagUnLockRemoveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(rm2.flag_ids, vec![7002]);
    let add2: pb::FlagUnlockAddNotice = client.next().await.decode_message().unwrap();
    assert_eq!(add2.flag_ids, vec![7003]);
    let qn2: pb::QuestNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        (qn2.quests[0].quest_id, qn2.quests[1].quest_id),
        (301_012, 301_013)
    );
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let mut tx = store.begin().await.unwrap();
    let slots = tx.list_event_slots(PlayerId(42)).await.unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!((slots[0].quest_id, slots[0].generation), (301_013, 3));
    assert_eq!(
        tx.get_quest(PlayerId(42), 301_011)
            .await
            .unwrap()
            .unwrap()
            .complete_count,
        1
    );
    assert_eq!(
        tx.get_quest(PlayerId(42), 301_012)
            .await
            .unwrap()
            .unwrap()
            .complete_count,
        1
    );
    tx.rollback().await.unwrap();

    // Relog confirms active quest 301_013 and flag 7003 persist cleanly.
    drop(client);
    let (mut client2, _, main2, _, _) = boot_client(addr).await;
    assert!(
        main2
            .quest_detail
            .as_ref()
            .unwrap()
            .quests
            .iter()
            .any(|q| q.quest_id == 301_013 && q.status == 1)
    );
    let enter1: pb::ChangeSceneChannelRsp = client2
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter1.status, OK);
    let sd1: pb::SceneDataNotice = client2.next().await.decode_message().unwrap();
    let scene2 = sd1.data.unwrap();
    assert_eq!(
        client2.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    assert!(scene2.flag_ids.contains(&7003));
    assert!(!scene2.flag_ids.contains(&7001) && !scene2.flag_ids.contains(&7002));
    drop(client2);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w2c2_achieve_threshold_delta_notices_and_id_isolation() {
    use lh_application::{
        handlers::progression::ProgressionRepository,
        ports::{Repository, UnitOfWork},
    };
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save["characters"]["roster"].as_array_mut().unwrap() {
        c["appearance"] = json!({});
    }
    save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save["boot_projections"] = json!({
        "m1_boot_v1_2.ability_nodes": {"state": "known"},
        "m1_boot_v1_2.manual_flags": {"state": "known", "flags": []}
    });
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (11_u32, 200_i64),
        (12, 1),
        (101, 5_000),
        (102, 500),
        (117, 2),
        (124, 150),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    let (addr, shutdown, task) = spawn_server(&store, w2c2_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // 1. Challenge 400_001 -> 10_141 becomes 1/3 with AchieveNotice(1720), no AchieveFinishNotice(1764).
    let ch1_start: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 400_001,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch1_start.status, OK);
    let ch1: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 400_001,
                battle_state: 1,
                use_time: 1000,
            },
        )
        .await;
    assert_eq!(ch1.status, OK);
    let n1: pb::AchieveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        n1.achieves
            .iter()
            .find(|a| a.achieve_id == 10_141)
            .map(|a| a.count),
        Some(1)
    );

    // Claiming 1755/1759 before threshold 3/3 must be DENIED.
    let early_one: pb::GetOneAchieveAwardRsp = client
        .rpc(
            cmd::GET_ONE_ACHIEVE_AWARD_REQ,
            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
            pb::GetOneAchieveAwardReq { achieve_id: 10_141 },
        )
        .await;
    assert_ne!(early_one.status, OK);
    let early_grp: pb::GetAchieveGroupAwardRsp = client
        .rpc(
            cmd::GET_ACHIEVE_GROUP_AWARD_REQ,
            cmd::GET_ACHIEVE_GROUP_AWARD_RSP,
            pb::GetAchieveGroupAwardReq { group_id: 7001 },
        )
        .await;
    assert_ne!(early_grp.status, OK);

    // Repeat Challenge 400_001 must NOT increment 10_141 (stays 1/3).
    let ch1_rst: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 400_001,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch1_rst.status, OK);
    let ch1_rep: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 400_001,
                battle_state: 1,
                use_time: 900,
            },
        )
        .await;
    assert_eq!(ch1_rep.status, OK);

    // Challenge 200_001 -> 2/3 with AchieveNotice(1720), no 1764.
    let ch2_start: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 200_001,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch2_start.status, OK);
    let ch2: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 200_001,
                battle_state: 1,
                use_time: 1000,
            },
        )
        .await;
    assert_eq!(ch2.status, OK);
    let n2: pb::AchieveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        n2.achieves
            .iter()
            .find(|a| a.achieve_id == 10_141)
            .map(|a| a.count),
        Some(2)
    );

    // Challenge 100_001 -> 3/3 with AchieveNotice(1720) AND AchieveFinishNotice(1764).
    let ch3_start: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 100_001,
                battle_state: 0,
                use_time: 0,
            },
        )
        .await;
    assert_eq!(ch3_start.status, OK);
    let ch3: pb::ChallengeStateUpdateRsp = client
        .rpc(
            cmd::CHALLENGE_STATE_UPDATE_REQ,
            cmd::CHALLENGE_STATE_UPDATE_RSP,
            pb::ChallengeStateUpdateReq {
                challenge_id: 100_001,
                battle_state: 1,
                use_time: 1000,
            },
        )
        .await;
    assert_eq!(ch3.status, OK);
    let n3: pb::AchieveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        n3.achieves
            .iter()
            .find(|a| a.achieve_id == 10_141)
            .map(|a| a.count),
        Some(3)
    );
    let f3: pb::AchieveFinishNotice = client.next().await.decode_message().unwrap();
    let f3_info = f3.finish_info.unwrap();
    assert_eq!(f3_info.achieve_id, 10_141);
    assert!(f3_info.finish_time > 0);

    // Claiming 1755 & 1759 after threshold succeeds, plus cond 130 OrientRiddle (60_000_218).
    let claim_one: pb::GetOneAchieveAwardRsp = client
        .rpc(
            cmd::GET_ONE_ACHIEVE_AWARD_REQ,
            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
            pb::GetOneAchieveAwardReq { achieve_id: 10_141 },
        )
        .await;
    assert_eq!(claim_one.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    let claim_grp: pb::GetAchieveGroupAwardRsp = client
        .rpc(
            cmd::GET_ACHIEVE_GROUP_AWARD_REQ,
            cmd::GET_ACHIEVE_GROUP_AWARD_RSP,
            pb::GetAchieveGroupAwardReq { group_id: 7001 },
        )
        .await;
    assert_eq!(claim_grp.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let riddle: pb::RiddleStateUpdateRsp = client
        .rpc(
            cmd::RIDDLE_STATE_UPDATE_REQ,
            cmd::RIDDLE_STATE_UPDATE_RSP,
            pb::RiddleStateUpdateReq {
                riddle_id: 100_001,
                battle_state: 1,
                is_win: true,
            },
        )
        .await;
    assert_eq!(riddle.status, OK);
    let nr: pb::AchieveNotice = client.next().await.decode_message().unwrap();
    assert_eq!(
        nr.achieves
            .iter()
            .find(|a| a.achieve_id == 60_000_218)
            .map(|a| a.count),
        Some(1)
    );
    let fr: pb::AchieveFinishNotice = client.next().await.decode_message().unwrap();
    let fr_info = fr.finish_info.unwrap();
    assert_eq!(fr_info.achieve_id, 60_000_218);
    assert!(fr_info.finish_time > 0);

    let enc: pb::BattleEncounterStateUpdateRsp = client
        .rpc(
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
            pb::BattleEncounterStateUpdateReq {
                encounter_id: 6101,
                battle_state: 1,
            },
        )
        .await;
    assert_eq!(enc.status, OK);

    let mut tx = store.begin().await.unwrap();
    for raw_id in [400_001, 200_001, 100_001, 6101] {
        assert!(
            tx.get_achieve(PlayerId(42), raw_id)
                .await
                .unwrap()
                .is_none()
        );
    }
    let a = tx.get_achieve(PlayerId(42), 10_141).await.unwrap().unwrap();
    assert!((a.count, a.finished, a.rewarded) == (3, true, true));
    tx.rollback().await.unwrap();

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w2c2_manual_dungeon_progress_and_unlock_reward_split() {
    use lh_application::{
        handlers::progression::ProgressionRepository,
        ports::{Repository, UnitOfWork},
    };
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save["characters"]["roster"].as_array_mut().unwrap() {
        c["appearance"] = json!({});
    }
    save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save["boot_projections"] = json!({
        "m1_boot_v1_2.ability_nodes": {"state": "known"},
        "m1_boot_v1_2.manual_flags": {"state": "known", "flags": []}
    });
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (11_u32, 200_i64),
        (12, 1),
        (101, 5_000),
        (102, 500),
        (117, 2),
        (124, 150),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-09T00:00:00Z",
    )
    .await
    .unwrap();
    let (addr, shutdown, task) = spawn_server(&store, w2c2_catalog(dir.path()), credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    let before_list: pb::ManualListRsp = client
        .rpc(
            cmd::MANUAL_LIST_REQ,
            cmd::MANUAL_LIST_RSP,
            pb::ManualListReq {},
        )
        .await;
    assert_eq!(before_list.status, OK);
    assert!(
        before_list
            .flags
            .iter()
            .all(|f| f.flag_id != 15_001 || f.dungeon_task_finish_num == Some(0))
    );

    let enter: pb::DungeonEnterRsp = client
        .rpc(
            cmd::DUNGEON_ENTER_REQ,
            cmd::DUNGEON_ENTER_RSP,
            pb::DungeonEnterReq {
                dungeon_id: 11_107,
                char1: 101,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    let kill: pb::MonsterDeadRsp = client
        .rpc(
            cmd::MONSTER_DEAD_REQ,
            cmd::MONSTER_DEAD_RSP,
            pb::MonsterDeadReq {
                monster_id: 6201,
                monster_index: 1,
            },
        )
        .await;
    assert_eq!(kill.status, OK);
    let coin: pb::CollectCoinRsp = client
        .rpc(
            cmd::COLLECT_COIN_REQ,
            cmd::COLLECT_COIN_RSP,
            pb::CollectCoinReq { coin_index: 0 },
        )
        .await;
    assert_eq!(coin.status, OK);
    let fin: pb::DungeonFinishRsp = client
        .rpc(
            cmd::DUNGEON_FINISH_REQ,
            cmd::DUNGEON_FINISH_RSP,
            pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(fin.status, OK);

    // player_manual_flags updated in same transaction and projected across 1861 / 1863.
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.get_manual_flag(PlayerId(42), 15_001).await.unwrap(),
        Some((0, Some(2)))
    );
    tx.rollback().await.unwrap();

    let after_list: pb::ManualListRsp = client
        .rpc(
            cmd::MANUAL_LIST_REQ,
            cmd::MANUAL_LIST_RSP,
            pb::ManualListReq {},
        )
        .await;
    assert_eq!(after_list.status, OK);
    let f_list = after_list
        .flags
        .iter()
        .find(|f| f.flag_id == 15_001)
        .unwrap();
    assert_eq!(f_list.dungeon_task_finish_num, Some(2));

    let unlock: pb::ManualFlagUnlockRsp = client
        .rpc(
            cmd::MANUAL_FLAG_UNLOCK_REQ,
            cmd::MANUAL_FLAG_UNLOCK_RSP,
            pb::ManualFlagUnlockReq { flag_id: 15_001 },
        )
        .await;
    assert_eq!(unlock.status, OK);
    assert_eq!(unlock.flag.unwrap().dungeon_task_finish_num, Some(2));

    // 1865 claims un_lock_reward_i_d (202 -> item 102x20), NOT display reward_i_d (201 -> 101).
    let reward_rsp: pb::ManualFlagRewardRsp = client
        .rpc(
            cmd::MANUAL_FLAG_REWARD_REQ,
            cmd::MANUAL_FLAG_REWARD_RSP,
            pb::ManualFlagRewardReq { flag_id: 15_001 },
        )
        .await;
    assert_eq!(reward_rsp.status, OK);
    assert_eq!(
        reward_rsp.flag.unwrap().status,
        pb::RewardStatus::Reward as i32
    );
    assert_eq!(reward_rsp.items[0].main_item.as_ref().unwrap().item_id, 102);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[tokio::test]
async fn w2c2_ability_prereq_reward_item_and_anti_double_buff() {
    use lh_application::{
        handlers::item_ops::grant_items,
        ports::{Repository, UnitOfWork},
    };
    let (dir, store) = setup_batch4_5().await;
    let catalog = w2c2_catalog(dir.path());
    let mut tx = store.begin().await.unwrap();
    grant_items(&mut tx, &catalog.0, PlayerId(42), &[(103, 50)])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Missing need_item_i_d (102_000_001) -> DENIED.
    let denied: pb::PlayerAbilityLevelUpRsp = client
        .rpc(
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
            cmd::PLAYER_ABILITY_LEVEL_UP_RSP,
            pb::PlayerAbilityLevelUpReq { ability_id: 1010 },
        )
        .await;
    assert_ne!(denied.status, OK);
    drop(client);

    // Grant unlock item 102_000_001 + pre-seed Lv2 reward_item 110_001_012 x1.
    let cat2 = w2c2_catalog(dir.path());
    let mut tx = store.begin().await.unwrap();
    grant_items(
        &mut tx,
        &cat2.0,
        PlayerId(42),
        &[(102_000_001, 1), (110_001_012, 1)],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (mut client, _, _, _, _) = boot_client(addr).await;
    let req = pb::PlayerAbilityLevelUpReq { ability_id: 1010 };
    let (pkt, seq) = client.counters.next(cmd::PLAYER_ABILITY_LEVEL_UP_REQ);
    client
        .socket
        .send(Frame::message(
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
            pkt,
            seq,
            &req,
        ))
        .await
        .unwrap();
    let lv1: pb::PlayerAbilityLevelUpRsp = client.next().await.decode_message().unwrap();
    assert_eq!(lv1.status, OK);
    assert_eq!(lv1.ability.unwrap().level, 1);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::PLAYER_ABILITY_UNLOCK_NOTICE
    );
    let pack = client.pack_notice().await;
    assert_pack_balance(&pack, 103, 40);
    assert_pack_balance(&pack, 110_001_011, 1);

    // Replay same packet_id -> no extra debit or item grant.
    client
        .socket
        .send(Frame::message(
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
            pkt,
            seq,
            &req,
        ))
        .await
        .unwrap();
    let replay: pb::PlayerAbilityLevelUpRsp = client.next().await.decode_message().unwrap();
    assert_eq!(replay.status, OK);

    // Lv2 with 110_001_012 already owned -> debits 20, skips duplicate reward item grant.
    let lv2: pb::PlayerAbilityLevelUpRsp = client
        .rpc(
            cmd::PLAYER_ABILITY_LEVEL_UP_REQ,
            cmd::PLAYER_ABILITY_LEVEL_UP_RSP,
            req,
        )
        .await;
    assert_eq!(lv2.status, OK);
    assert_eq!(lv2.ability.unwrap().level, 2);
    let pack2 = client.pack_notice().await;
    assert_pack_balance(&pack2, 103, 20);

    let inv = store.inventory(PlayerId(42)).await.unwrap();
    assert_eq!(
        inv.stackables
            .iter()
            .find(|i| i.item_id == 102_000_001)
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        inv.stackables
            .iter()
            .find(|i| i.item_id == 110_001_011)
            .unwrap()
            .count,
        1
    );
    assert_eq!(
        inv.stackables
            .iter()
            .find(|i| i.item_id == 110_001_012)
            .unwrap()
            .count,
        1
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn w2c2_pinned_138_event_joins_and_rotation_policy() {
    use lh_domain::progression::{EventSlotCandidate, select_next_event_candidate};
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let mut by_scene: BTreeMap<u32, Vec<EventSlotCandidate>> = BTreeMap::new();
    for cfg in catalog.rows("Quest", "quest") {
        let qid = cfg["i_d"].as_u64().unwrap() as u32;
        if cfg["new_type"].as_u64() == Some(2) && !catalog.quest_is_immed_reward(qid) {
            let (scene, flag, battle) = catalog
                .event_mission(qid)
                .unwrap_or_else(|| panic!("broken event join for {qid}"));
            assert!(catalog.quest_reward_id(qid, true).is_some(), "{qid}");
            assert!(catalog.quest_reward_id(qid, false).is_some(), "{qid}");
            by_scene.entry(scene).or_default().push(EventSlotCandidate {
                quest_id: qid,
                complete_count: 0,
                bonus_times: 0,
                flag_id: flag,
                battle_id: battle,
            });
        }
    }
    let total: usize = by_scene.values().map(Vec::len).sum();
    assert_eq!(total, 138);
    assert_eq!(
        by_scene
            .iter()
            .map(|(s, v)| (*s, v.len()))
            .collect::<Vec<_>>(),
        vec![
            (1, 20),
            (2, 20),
            (3, 20),
            (4, 20),
            (5, 20),
            (1001, 10),
            (1002, 28)
        ]
    );
    for (scene, list) in &by_scene {
        let first = select_next_event_candidate(list).unwrap();
        let remaining: Vec<_> = list
            .iter()
            .copied()
            .filter(|c| c.quest_id != first.quest_id)
            .collect();
        let second = select_next_event_candidate(&remaining).unwrap();
        assert_ne!(first.quest_id, second.quest_id, "scene {scene}");
        assert!(first.quest_id < second.quest_id, "scene {scene}");
    }
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn w2c2_pinned_achieve_threshold_matrix() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let r10141 = catalog.achieve_row(10_141).unwrap();
    assert_eq!(r10141["new_achieve_condition"].as_u64(), Some(18));
    assert_eq!(r10141["param"][0].as_u64(), Some(1001));
    assert_eq!(catalog.achieve_count_param(10_141), 3);
    assert!(catalog.is_area_mission_achieve(10_141));

    let r600 = catalog.achieve_row(60_000_218).unwrap();
    assert_eq!(r600["new_achieve_condition"].as_u64(), Some(130));
    assert_eq!(r600["param"][0].as_u64(), Some(100_001));
    assert_eq!(r600["new_function_of_achievement"].as_u64(), Some(23));

    let area_ids: std::collections::BTreeSet<u32> = catalog
        .rows("Area", "area_relation_data")
        .iter()
        .filter_map(|r| r["i_d"].as_u64().and_then(|v| u32::try_from(v).ok()))
        .collect();
    let (mut cond18, mut cond19) = (0_usize, 0_usize);
    for row in catalog.rows("Achieve", "achieve") {
        let kind = row["new_achieve_condition"].as_u64().unwrap_or(0);
        if kind == 18 || kind == 19 {
            let aid = row["param"][0].as_u64().unwrap() as u32;
            assert!(
                area_ids.contains(&aid),
                "missing area {aid} for {:?}",
                row["i_d"]
            );
            assert!(row["count_param"].as_u64().unwrap_or(0) >= 1);
            if kind == 18 {
                cond18 += 1;
            } else {
                cond19 += 1;
            }
        }
    }
    assert_eq!((cond18, cond19), (95, 88));
    for (file, table) in [
        ("Challenge", "challenge"),
        ("Riddle", "riddle"),
        ("BattleEncounter", "battle_encounter"),
    ] {
        for row in catalog.rows(file, table) {
            let id = row["i_d"].as_u64().unwrap() as u32;
            assert!(
                catalog.achieve_row(id).is_none(),
                "unexpected overlap {file}:{id}"
            );
        }
    }
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn w2c2_pinned_102_manual_dungeon_entries() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let mut count = 0_usize;
    for group in catalog.rows("Manual", "manual_dungeon") {
        for item in group["manual_dungeon_items"].as_array().unwrap() {
            let flag_id = item["flag_i_d"].as_u64().unwrap() as u32;
            let detail = catalog.manual_flag_entry_detail(flag_id).unwrap();
            assert!(detail.is_dungeon);
            let did = detail.dungeon_id.unwrap();
            assert_eq!(catalog.dungeon_quest_achieves(did).len(), 4, "{flag_id}");
            assert_ne!(detail.unlock_reward_id, 0, "{flag_id}");
            assert_ne!(
                detail.unlock_reward_id, detail.display_reward_id,
                "{flag_id}"
            );
            if flag_id == 15_001 {
                assert_eq!(did, 11_107);
            }
            count += 1;
        }
    }
    assert_eq!(count, 102);
    for group in catalog.rows("Manual", "manual") {
        for item in group["manual_items"].as_array().unwrap() {
            if let Some(flag_id) = item.get("flag_i_d").and_then(Value::as_u64) {
                let detail = catalog.manual_flag_entry_detail(flag_id as u32).unwrap();
                assert!(!detail.is_dungeon);
                if detail.display_reward_id != 0 {
                    assert_ne!(
                        detail.unlock_reward_id, detail.display_reward_id,
                        "{flag_id}"
                    );
                }
            }
        }
    }
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn w2c2_pinned_389_ability_reward_tiers() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let abilities = catalog.rows("Ability", "ability");
    assert_eq!(abilities.len(), 79);
    let mut tiers = std::collections::BTreeSet::new();
    for ab in abilities {
        let aid = ab["i_d"].as_u64().unwrap() as u32;
        let need = catalog.ability_need_item_id(aid).unwrap();
        assert_eq!(catalog.item_tag(need), Some(24), "ability {aid}");
        if aid == 1010 {
            assert_eq!(need, 102_000_001);
        }
        for lvl in ab["level_info"].as_array().unwrap() {
            let lv = lvl["level"].as_u64().unwrap() as u32;
            let step = catalog.ability_level_entry(aid, lv).unwrap();
            assert_ne!(step.reward_item_id, 0, "{aid}:{lv}");
            assert!(
                tiers.insert(step.reward_item_id),
                "dup {}",
                step.reward_item_id
            );
            assert_eq!(catalog.item_tag(step.reward_item_id), Some(23));
            assert!(catalog.player_ability_row(step.reward_item_id).is_some());
            if aid == 1010 && lv == 1 {
                assert_eq!(
                    (step.cost_item_id, step.cost_count, step.reward_item_id),
                    (103, 10, 110_001_011)
                );
                assert_eq!(
                    catalog.player_ability_row(step.reward_item_id).unwrap()["para"].as_f64(),
                    Some(0.05)
                );
            }
        }
    }
    assert_eq!(tiers.len(), 389);
}

#[tokio::test]
async fn dlc_scene_gather_number_and_area_level_self_heal() {
    use lh_application::{
        canonical::ImportRepository,
        ports::{Repository, UnitOfWork},
    };

    let (dir, store) = setup_batch4_5().await;
    let player = PlayerId(42);
    // Simulate a legacy save whose exploration backfill already ran and left level = 0.
    {
        let mut tx = store.begin().await.unwrap();
        let retained = [(
            "canonical_dmp_v3.exploration_backfill_v1",
            json!({"version": 1, "applied": true}),
        )]
        .into_iter()
        .collect();
        tx.insert_retained(player, &retained).await.unwrap();
        tx.commit().await.unwrap();
    }
    store
        .seed_test_legacy_zero_level_area(player, 502, 1)
        .await
        .unwrap();
    assert_eq!(
        store.read_test_area_row(player, 502).await.unwrap(),
        Some((1, 0))
    );

    let mut scenes =
        vec![json!({"i_d": 9999, "scene_name": "Synthetic garden", "gather_rule_i_d": 9999})];
    scenes.extend((1..=5).map(|id| {
        json!({"i_d": id, "scene_name": "World", "new_scene_type": 1, "gather_rule_i_d": id,
        "new_scene_unlock_type": if id == 2 { 5 } else { 4 }, "para1": 100_020 + id})
    }));
    scenes.push(json!({
        "i_d": 1001,
        "scene_name": "SceneChristmas",
        "new_scene_type": 3,
        "gather_rule_i_d": 1001,
        "progress_i_d": 1001
    }));

    let catalog = build_exploration_test_catalog(
        dir.path(),
        "dlc_gather_number_and_area_level",
        vec![
            (
                "data/Scene.json",
                json!({
                    "scene": {"datas": scenes},
                    "scene_progress": {"datas": [{
                        "i_d": 1001,
                        "scene_progress_info": [{"total": 1}]
                    }]},
                    "gather_number": {"datas": [{
                        "i_d": 1001,
                        "flower_num": 4,
                        "wood_num": 2,
                        "stone_num": 1,
                        "butterfly_num": 2,
                        "water_num": 1,
                        "pick_num": 2,
                        "lucky_finishflower_num": 1,
                        "lucky_finishwood_num": 2,
                        "lucky_finishstone_num": 1,
                        "lucky_finishbutterfly_num": 2,
                        "lucky_finishwater_num": 1,
                        "lucky_finishpick_num": 2
                    }]}
                }),
            ),
            (
                "data/Gather.json",
                json!({
                    "gather": {"datas": [
                        {"i_d": 100206, "gather_group_info": [{"reward": 100200201, "new_weapon_type": 4}]},
                        {"i_d": 300002, "gather_group_info": [{"reward": 300000101, "new_weapon_type": 6}]},
                        {"i_d": 500001, "gather_group_info": [{"reward": 500000101, "new_weapon_type": 8}]}
                    ]},
                    "gather_reward": {"datas": [
                        {"i_d": 100200201, "gather_reward_group_info": [{"item_i_d": 101, "count": 2},
                            {"item_i_d": 101, "count": 6, "lucky": true}]},
                        {"i_d": 300000101, "gather_reward_group_info": [{"item_i_d": 101, "count": 3}]},
                        {"i_d": 500000101, "gather_reward_group_info": [{"item_i_d": 101, "count": 4}]}
                    ]},
                    // Intentionally omit i_d = 1001 from gather_rule to match cn_nov25_compiled.
                    "gather_rule": {"datas": [{"wood_num": 2, "flower_num": 1}, {"i_d": 1, "wood_num": 50}]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({
                    "Scenes": [
                        {"ID": 9999},
                        {"ID": 1, "Born": [{"Position": {"x": 0, "y": 0, "z": 0}}]},
                        {"ID": 1001, "Born": [{"Position": {"x": 1, "y": 2, "z": 3}}],
                         "GatherPointSetInfo": [{"GatherPointSets": [{"LifeGatherPointers": [
                             {"Index": 95670040, "GatherID": 100206},
                             {"Index": 437276481, "GatherID": 300002},
                             {"Index": 1152888357, "GatherID": 500001}
                         ]}]}]}
                    ],
                    "Dungeons": []
                }),
            ),
            (
                "data/Area.json",
                json!({
                    "area_data": {"datas": [
                        {"i_d": 1001, "area_data_group": [{"area_i_d": 502, "area_level_i_d": 502}]}
                    ]},
                    "area_level_data": {"datas": [{
                        "i_d": 502,
                        "area_level_data_group": [
                            {"level": 1, "mission_pool_i_d": 1, "reward_i_d": 201},
                            {"level": 2, "mission_pool_i_d": 1, "reward_i_d": 202}
                        ]
                    }]},
                    "area_mission_data": {"datas": [{
                        "i_d": 1,
                        "area_mission_data_group": [{"achieve_condition_i_d": 5001}]
                    }]}
                }),
            ),
        ],
    );

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Login self-heals legacy player_areas.level = 0 -> 1 even with backfill marker present.
    assert_eq!(
        store.read_test_area_row(player, 502).await.unwrap(),
        Some((1, 1))
    );

    let switched: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(switched.status, OK);
    let notice: pb::SceneDataNotice = client.next().await.decode_message().unwrap();
    let scene = notice.data.unwrap();
    assert_eq!(scene.scene_id, 1001);
    assert_eq!(scene.current_gather_group_id, 1001);
    assert_eq!(scene.gather_limits.len(), 6);
    assert_eq!(
        scene
            .areas
            .iter()
            .find(|a| a.area_id == 502)
            .map(|a| (a.area_state, a.level)),
        Some((1, 1))
    );
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );

    // Gather succeeds for CollectionGloves (4), MiningHammer (6), and WaterBottle (8).
    for (index, reward) in [
        (95670040, 100200201),
        (437276481, 300000101),
        (1152888357, 500000101),
    ] {
        let rsp: pb::GatherRsp = client
            .rpc(
                cmd::GATHER_REQ,
                cmd::GATHER_RSP,
                pb::GatherReq {
                    gather_item: Some(pb::GatherItem {
                        index,
                        reward,
                        is_lucky: false,
                    }),
                },
            )
            .await;
        assert_eq!(rsp.status, OK, "index={index} reward={reward}");
        assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    }

    // A lucky finish gives the lucky items until its own daily limit is used up.
    for (count, lucky) in [(6, 1), (2, 1)] {
        let rsp: pb::GatherRsp = client
            .rpc(
                cmd::GATHER_REQ,
                cmd::GATHER_RSP,
                pb::GatherReq {
                    gather_item: Some(pb::GatherItem {
                        index: 95670040,
                        reward: 100200201,
                        is_lucky: true,
                    }),
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
        let Some(pb::item_info::Item::BaseItem(item)) =
            &rsp.items[0].main_item.as_ref().unwrap().item
        else {
            panic!("not a stack");
        };
        assert_eq!(item.num, count);
        let limits = rsp.scene_gather_limit.unwrap().gather_limits;
        assert_eq!(
            limits.iter().map(|l| l.lucky_gather_limit_num).max(),
            Some(lucky)
        );
        assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    }

    // Daily cap from Scene/gather_number (water_num = 1) is enforced.
    let capped: pb::GatherRsp = client
        .rpc(
            cmd::GATHER_REQ,
            cmd::GATHER_RSP,
            pb::GatherReq {
                gather_item: Some(pb::GatherItem {
                    index: 1152888357,
                    reward: 500000101,
                    is_lucky: false,
                }),
            },
        )
        .await;
    assert_eq!(capped.status, pb::StatusCode::GatherLimit as i32);

    // AreaLevelUpReq advances cleanly from healed level 1 -> level 2 once level 1 mission is met.
    {
        use lh_application::handlers::progression::{AchieveRow, ProgressionRepository};
        use lh_application::ports::{Repository, UnitOfWork};
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            player,
            &AchieveRow {
                achieve_id: 5001,
                count: 1,
                finished: true,
                finish_time: 1_700_000_000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let leveled: pb::AreaLevelUpRsp = client
        .rpc(
            cmd::AREA_LEVEL_UP_REQ,
            cmd::AREA_LEVEL_UP_RSP,
            pb::AreaLevelUpReq { area_id: 502 },
        )
        .await;
    assert_eq!(leveled.status, OK);
    assert_eq!(leveled.area.unwrap().level, 2);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn pinned_dlc_scene_gather_number_and_logged_nodes() {
    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();

    assert_eq!(catalog.scene_gather_group(1001), 1001);
    assert_eq!(catalog.scene_gather_group(1002), 1002);
    for kind in 0..6 {
        assert_eq!(catalog.gather_limit(1001, kind), Some((100, 100)));
        assert_eq!(catalog.gather_limit(1002, kind), Some((100, 100)));
    }
    for (index, reward) in [
        (2088956258, 400100102),
        (95670040, 100200201),
        (1864417032, 400100101),
        (1909667028, 100200203),
        (1152888357, 500000101),
        (77801968, 500000101),
        (282868270, 400100201),
        (437276481, 300000101),
        (1963984013, 200000101),
        (594293941, 100100202),
    ] {
        let got = catalog
            .gather_reward(1001, index, reward)
            .unwrap_or_else(|| panic!("scene 1001 gather missing: ({index}, {reward})"));
        assert!(!got.items.is_empty());
        assert_eq!(got.cap, 100);
    }
    for (index, reward) in [
        (1038700748, 300000101),
        (1097714007, 300000101),
        (1372233510, 500000101),
        (624978397, 500000101),
        (468193583, 200000101),
        (1052964718, 400200103),
        (280646606, 300000101),
    ] {
        let got = catalog
            .gather_reward(1002, index, reward)
            .unwrap_or_else(|| panic!("scene 1002 gather missing: ({index}, {reward})"));
        assert!(!got.items.is_empty());
        assert_eq!(got.cap, 100);
    }
}

#[tokio::test]
async fn collection_reward_stays_claimable_until_the_next_scene() {
    use lh_application::handlers::exploration::ExplorationRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let (dir, store) = setup_batch4_5().await;
    let book_id = 10_351_001_u32;
    let new_book_id = 10_351_002_u32;
    let older_book_id = 10_351_003_u32;
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Init_Scene", "values": ["1001"]},
                {"key": "Init_Gold", "values": ["0"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({
                "scene": {"datas": [
                    {"i_d": 1001, "scene_name": "Xmas", "new_scene_type": 1, "scene_config": 1001}
                ]},
                "scene_progress": {"datas": []}
            }),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                    {"i_d": book_id, "text_i_d": book_id, "quality": 2, "new_bag_item_tag": 6},
                    {"i_d": new_book_id, "text_i_d": new_book_id, "quality": 2, "new_bag_item_tag": 6},
                    {"i_d": older_book_id, "text_i_d": older_book_id, "quality": 2, "new_bag_item_tag": 6}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 6, "new_tag": 6, "in_battle_bag": false},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/CollectionItem.json",
            json!({
                "collection_item": {"datas": [
                    {"i_d": book_id, "relate_i_d": book_id, "new_collection_type": 3},
                    {"i_d": new_book_id, "relate_i_d": new_book_id, "new_collection_type": 3},
                    {"i_d": older_book_id, "relate_i_d": older_book_id, "new_collection_type": 3}
                ]},
                "collection_item_book": {"datas": [
                    {"i_d": book_id, "reward_i_d": 101},
                    {"i_d": new_book_id, "reward_i_d": 101},
                    {"i_d": older_book_id, "reward_i_d": 101}
                ]},
                "collection_item_file": {"datas": []},
                "collection_item_data": {"datas": []},
                "collect_item_photo_item": {"datas": []},
                "collection_photo_data": {"datas": []}
            }),
        ),
        (
            "data/Reward.json",
            json!({
                "reward_pool": {"datas": []},
                "reward_item_pool": {"datas": [
                    {"i_d": 101, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 50, "item_max_count": 50}]}
                ]}
            }),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Scenes": [
                    {"ID": 1001, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}]}
                ],
                "Dungeons": []
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "col_relog", entries);
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Returns the scene and whether a pack notice came before it.
    let enter_1001 = async |client: &mut Client| -> (pb::SceneData, bool) {
        let enter: pb::ChangeSceneChannelRsp = client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 1001,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(enter.status, OK);
        let mut frame = client.next().await;
        let paid = frame.msg_id() == cmd::PACK_NOTICE;
        if paid {
            frame = client.next().await;
        }
        let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
        assert_eq!(
            client.next().await.msg_id(),
            cmd::SERVER_SCENE_SYNC_DATA_NOTICE
        );
        (notice.data.unwrap(), paid)
    };
    let claim = async |client: &mut Client, item_id: u32| -> usize {
        let rsp: pb::CollectionRewardRsp = client
            .rpc(
                cmd::COLLECTION_REWARD_REQ,
                cmd::COLLECTION_REWARD_RSP,
                pb::CollectionRewardReq { item_id },
            )
            .await;
        assert_eq!(rsp.status, OK);
        assert_eq!(
            rsp.collection_reward_data.unwrap().status,
            pb::RewardStatus::Reward as i32
        );
        rsp.items.len()
    };
    let statuses = |collections: &[pb::CollectionData], id: u32| -> Vec<i32> {
        collections
            .iter()
            .filter(|c| c.r#type == 3)
            .filter_map(|c| c.item_map.get(&id).map(|item| item.status))
            .collect()
    };
    let gold = async || {
        store
            .read_test_stackable_balance(PlayerId(42), 101)
            .await
            .unwrap()
    };
    const PAID: i32 = pb::RewardStatus::Reward as i32;
    const UNPAID: i32 = pb::RewardStatus::NotReward as i32;

    let _ = enter_1001(&mut client).await;

    let start = gold().await;

    // The client hides a document by the status it held before an entry, so the
    // pickup lists the book as paid and then as unpaid: hidden, still claimable.
    let pick = async |client: &mut Client, item_id: u32| -> pb::CollectingRsp {
        let rsp: pb::CollectingRsp = client
            .rpc(
                cmd::COLLECTING_REQ,
                cmd::COLLECTING_RSP,
                pb::CollectingReq { item_id },
            )
            .await;
        assert_eq!(rsp.status, OK);
        // Every entry opens a panel, so no other book may be listed.
        assert!(rsp.collections.iter().all(|c| c.item_map.len() == 1));
        rsp
    };
    let col = pick(&mut client, new_book_id).await;
    let _ = client.pack_notice().await;
    let picked: Vec<_> = col
        .items
        .iter()
        .map(|item| item.main_item.as_ref().unwrap().item_id)
        .collect();
    assert_eq!(picked, [new_book_id]);
    assert_eq!(statuses(&col.collections, new_book_id), [PAID, UNPAID]);
    assert!(col.collections.iter().all(|c| (c.level, c.exp) == (1, 1)));
    assert_eq!(gold().await, start);

    // The claim pays once. A later pickup lists the book as paid only.
    assert_eq!(claim(&mut client, new_book_id).await, 1);
    let _ = client.pack_notice().await;
    assert_eq!(claim(&mut client, new_book_id).await, 0);
    assert_eq!(gold().await, start + 50);
    let again = pick(&mut client, new_book_id).await;
    assert!(again.items.is_empty());
    assert_eq!(statuses(&again.collections, new_book_id), [PAID]);

    // The client shows unclaimed books again when it builds a scene, so entering
    // one pays them first and tells the client about the new balance.
    let _ = pick(&mut client, book_id).await;
    let _ = client.pack_notice().await;
    let (scene, paid) = enter_1001(&mut client).await;
    assert!(paid);
    assert_eq!(statuses(&scene.collections, book_id), [PAID]);
    assert_eq!(statuses(&scene.collections, new_book_id), [PAID]);
    assert_eq!(gold().await, start + 100);
    assert_eq!(claim(&mut client, book_id).await, 0);
    let (_, paid) = enter_1001(&mut client).await;
    assert!(!paid);

    // Logging in pays what an older version recorded without a reward row.
    drop(client);
    {
        let mut tx = store.begin().await.unwrap();
        tx.record_collected_item(PlayerId(42), older_book_id)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (mut client, _, _, _, _) = boot_client(addr).await;
    assert_eq!(gold().await, start + 150);
    let (scene, paid) = enter_1001(&mut client).await;
    assert!(!paid);
    assert_eq!(statuses(&scene.collections, older_book_id), [PAID]);
    assert_eq!(claim(&mut client, older_book_id).await, 0);
    assert_eq!(gold().await, start + 150);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn pickup_lists_only_the_item_for_every_collection_type() {
    let (dir, store) = setup_batch4_5().await;
    // Files, items, books and data entries go to the bag as documents.
    let is_document = |kind: u32| matches!(kind, 1 | 2 | 3 | 6);
    let picks: Vec<(u32, u32)> = (1..=9_u32)
        .flat_map(|kind| [1, 2].map(|n| (kind, 10_051_000 + kind * 100_000 + n)))
        .collect();
    let mut items = vec![json!({"i_d": 101, "quality": 2, "new_bag_item_tag": 9})];
    items.extend(
        picks
            .iter()
            .filter(|(kind, _)| is_document(*kind))
            .map(|(_, id)| json!({"i_d": id, "text_i_d": id, "quality": 2, "new_bag_item_tag": 6})),
    );
    let collectibles: Vec<_> = picks
        .iter()
        .map(|(kind, id)| json!({"i_d": id, "relate_i_d": id, "new_collection_type": kind}))
        .collect();
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Init_Scene", "values": ["1001"]},
                {"key": "Init_Gold", "values": ["0"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({
                "scene": {"datas": [
                    {"i_d": 1001, "scene_name": "Xmas", "new_scene_type": 1, "scene_config": 1001}
                ]},
                "scene_progress": {"datas": []}
            }),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": items},
                "item_tag": {"datas": [
                    {"i_d": 6, "new_tag": 6, "in_battle_bag": false},
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/CollectionItem.json",
            json!({
                "collection_item": {"datas": collectibles},
                "collection_item_book": {"datas": []},
                "collection_item_file": {"datas": []},
                "collection_item_data": {"datas": []},
                "collect_item_photo_item": {"datas": []},
                "collection_photo_data": {"datas": []}
            }),
        ),
        (
            "data/ScenesConfigAsset.json",
            json!({
                "Scenes": [
                    {"ID": 1001, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}, "Rotation": {"y": 0.0}}]}
                ],
                "Dungeons": []
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "col_types", entries);
    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let enter: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 1001,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(enter.status, OK);
    for expected in [cmd::SCENE_DATA_NOTICE, cmd::SERVER_SCENE_SYNC_DATA_NOTICE] {
        assert_eq!(client.next().await.msg_id(), expected);
    }

    // The client opens a panel for every entry and stays on the last one, so an
    // item picked up earlier would show its content in place of this one.
    for (kind, item_id) in picks {
        let rsp: pb::CollectingRsp = client
            .rpc(
                cmd::COLLECTING_REQ,
                cmd::COLLECTING_RSP,
                pb::CollectingReq { item_id },
            )
            .await;
        assert_eq!(rsp.status, OK, "type {kind}");
        if is_document(kind) {
            let _ = client.pack_notice().await;
        }
        assert!(!rsp.collections.is_empty(), "type {kind}");
        for entry in &rsp.collections {
            let listed: Vec<_> = entry.item_map.keys().copied().collect();
            assert_eq!((entry.r#type, listed), (kind, vec![item_id]));
        }
    }

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn sign_in_allows_same_day_catch_up_and_syncs_notice() {
    use lh_application::handlers::events_and_activities::{ActivitiesRepository, ActivityStateRow};
    use lh_application::handlers::progression::ProgressionRepository;
    use lh_application::ports::{Repository, UnitOfWork};

    let (dir, store) = setup_batch4_5().await;
    let activity_id = 260_730_106_u32;
    let entries = vec![
        (
            "data/GlobalConfig.json",
            json!({"config": {"datas": [
                {"key": "Init_Character_IDs", "values": ["101"]},
                {"key": "Init_Scene", "values": ["1001"]},
                {"key": "Init_Gold", "values": ["0"]}
            ]}}),
        ),
        (
            "data/Scene.json",
            json!({
                "scene": {"datas": [
                    {"i_d": 1001, "scene_name": "Xmas", "new_scene_type": 1, "scene_config": 1001}
                ]},
                "scene_progress": {"datas": []}
            }),
        ),
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 101, "quality": 2, "new_bag_item_tag": 9}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/Activity.json",
            json!({
                "activity": {"datas": [{
                    "i_d": activity_id,
                    "new_activity_type": 1,
                    "activity_i_d": 701,
                    "opening_time": "2020-01-01 00:00:00",
                    "closing_time": "2030-12-31 23:59:59"
                }]}
            }),
        ),
        (
            "data/ActivitySign.json",
            json!({
                "activity_sign": {"datas": [{
                    "i_d": 701,
                    "activity_sign_item": [
                        {"days": 1, "activity_sign_reward_item": [{"item_i_d": 101, "item_num": 10}]},
                        {"days": 2, "activity_sign_reward_item": [{"item_i_d": 101, "item_num": 20}]},
                        {"days": 3, "activity_sign_reward_item": [{"item_i_d": 101, "item_num": 30}]},
                        {"days": 4, "activity_sign_reward_item": [{"item_i_d": 101, "item_num": 40}]},
                        {"days": 5, "activity_sign_reward_item": [{"item_i_d": 101, "item_num": 50}]}
                    ]
                }]}
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "sign_catch_up", entries);
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let today = lh_domain::economy::cn_day_number(now_secs);

    // Seed 4 distinct login days (and verify duplicate record_login_day does not double-count).
    for d in [today - 3, today - 2, today - 1, today, today] {
        store.record_login_day(PlayerId(42), d).await.unwrap();
    }
    {
        let mut tx = store.begin().await.unwrap();
        assert_eq!(
            tx.login_days(PlayerId(42), today - 10, today)
                .await
                .unwrap(),
            4
        );
        for day in [1_u32, 2] {
            tx.save_activity_tx(
                PlayerId(42),
                &ActivityStateRow {
                    activity_id,
                    sub_key: format!("sign:{day}"),
                    progress: 1,
                    claimed: true,
                    data_json: "{}".into(),
                    updated_at: now_secs - 86_400,
                },
            )
            .await
            .unwrap();
        }
        tx.commit().await.unwrap();
    }

    let (addr, shutdown, task) = spawn_server(&store, catalog, credential()).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // Drain initial ActivitySignInDataNotice emitted after boot.
    let before_gold = store
        .read_test_stackable_balance(PlayerId(42), 101)
        .await
        .unwrap();

    async fn sign_rpc(
        client: &mut Client,
        activity_id: u32,
        day: u32,
    ) -> (pb::ActivitySignInRsp, Option<pb::ActivitySignInDataNotice>) {
        let (packet, cs_seq_id) = client.counters.next(cmd::ACTIVITY_SIGN_IN_REQ);
        client
            .socket
            .send(Frame::message(
                cmd::ACTIVITY_SIGN_IN_REQ,
                packet,
                cs_seq_id,
                &pb::ActivitySignInReq { activity_id, day },
            ))
            .await
            .unwrap();
        let mut rsp = None;
        let mut notice = None;
        while rsp.is_none() {
            let frame = client.next().await;
            if frame.msg_id() == cmd::ACTIVITY_SIGN_IN_RSP {
                rsp = Some(frame.decode_message::<pb::ActivitySignInRsp>().unwrap());
            } else if frame.msg_id() == cmd::ACTIVITY_SIGN_IN_DATA_NOTICE {
                notice = Some(
                    frame
                        .decode_message::<pb::ActivitySignInDataNotice>()
                        .unwrap(),
                );
            }
        }
        let rsp = rsp.unwrap();
        if rsp.status == OK {
            loop {
                let frame = client.next().await;
                if frame.msg_id() == cmd::ACTIVITY_SIGN_IN_DATA_NOTICE {
                    notice = Some(
                        frame
                            .decode_message::<pb::ActivitySignInDataNotice>()
                            .unwrap(),
                    );
                    break;
                }
            }
        }
        (rsp, notice)
    }

    // Claim Day 3 and Day 4 consecutively on the same day.
    let (d3, n3) = sign_rpc(&mut client, activity_id, 3).await;
    assert_eq!(d3.status, OK);
    assert_eq!(d3.reward_id, (1 << 1) | (1 << 2) | (1 << 3));
    assert_eq!(
        n3.unwrap()
            .info
            .iter()
            .find(|i| i.activity_id == activity_id)
            .unwrap()
            .reward_id,
        d3.reward_id
    );

    let (d4, n4) = sign_rpc(&mut client, activity_id, 4).await;
    assert_eq!(d4.status, OK);
    assert_eq!(d4.reward_id, (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4));
    assert_eq!(
        n4.unwrap()
            .info
            .iter()
            .find(|i| i.activity_id == activity_id)
            .unwrap()
            .reward_id,
        d4.reward_id
    );
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 101)
            .await
            .unwrap(),
        before_gold + 70
    );

    // Re-claiming Day 4 returns AlreadyGotReward (661).
    let (d4_dup, _) = sign_rpc(&mut client, activity_id, 4).await;
    assert_eq!(d4_dup.status, pb::StatusCode::AlreadyGotReward as i32);

    // Day 5 exceeds login_day (4) and returns Fail.
    let (d5, _) = sign_rpc(&mut client, activity_id, 5).await;
    assert_eq!(d5.status, pb::StatusCode::Fail as i32);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn weapon_bag_projects_inscriptions_and_filters_invalid_weapons() {
    use lh_application::handlers::item_ops::grant_items;
    use lh_application::ports::{Repository, UnitOfWork};
    use lh_application::state::{Gear, Inventory, MainDataExtras, Stackable, WeaponInscription};

    let (dir, store) = setup_batch4_5().await;
    let entries = vec![
        (
            "data/Item.json",
            json!({
                "item": {"datas": [
                    {"i_d": 1001, "quality": 4, "new_bag_item_tag": 2},
                    {"i_d": 20006, "relate_i_d": 20006, "quality": 3, "new_bag_item_tag": 17},
                    {"i_d": 20007, "relate_i_d": 20007, "quality": 3, "new_bag_item_tag": 17}
                ]},
                "item_tag": {"datas": [
                    {"i_d": 2, "new_tag": 2, "in_battle_bag": false},
                    {"i_d": 17, "new_tag": 17, "in_battle_bag": false}
                ]}
            }),
        ),
        (
            "data/Weapon.json",
            json!({
                "weapon": {"datas": [
                    {"i_d": 1001, "weapon_type": 1}
                ]}
            }),
        ),
        (
            "data/Inscription.json",
            json!({
                "inscription": {"datas": [
                    {"i_d": 20006},
                    {"i_d": 20007}
                ]}
            }),
        ),
    ];
    let catalog = build_exploration_test_catalog(dir.path(), "weapon_bag_nre", entries);

    // Granting a Tag::Inscription item stores it in player_weapon_inscriptions, not stackables.
    let mut tx = store.begin().await.unwrap();
    let grant = grant_items(&mut tx, &catalog.0, PlayerId(42), &[(20007, 1)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(grant.details.len(), 1);
    assert!(matches!(
        grant.details[0].main_item.as_ref().and_then(|i| i.item.as_ref()),
        Some(pb::item_info::Item::Inscription(ins)) if ins.inscription_id == 20007 && ins.level == 1
    ));
    assert_eq!(
        store
            .read_test_stackable_balance(PlayerId(42), 20007)
            .await
            .unwrap(),
        0
    );

    let inv = Inventory {
        stackables: vec![Stackable {
            item_id: 20006,
            bag_tab: 1,
            count: 1,
        }],
        gear: vec![
            Gear {
                instance_id: 1,
                gear_category: "weapon".into(),
                config_id: 1001,
                level: 0,
                rank: 1,
                locked: false,
                equipped_character_id: None,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
            Gear {
                instance_id: 2,
                gear_category: "weapon".into(),
                config_id: 999999,
                level: 1,
                rank: 1,
                locked: false,
                equipped_character_id: None,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
        ],
    };
    let extras = MainDataExtras {
        inscriptions: vec![
            WeaponInscription {
                inscription_id: 20006,
                level: 3,
                weapon_instance_id: None,
            },
            WeaponInscription {
                inscription_id: 20007,
                level: 1,
                weapon_instance_id: None,
            },
        ],
        ..Default::default()
    };
    let packs = crate::m1::pack_inventory(inv, &catalog.0, &extras)
        .unwrap()
        .packs;
    let infos: Vec<_> = packs
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|d| d.main_item.as_ref())
        .collect();

    assert!(infos.iter().all(|info| {
        if matches!(
            info.item_tag,
            x if x == pb::EBagItemTag::Inscription as i32 || x == pb::EBagItemTag::Weapon as i32
        ) {
            !matches!(info.item, Some(pb::item_info::Item::BaseItem(_)) | None)
        } else {
            true
        }
    }));
    let ins_20006: Vec<_> = infos.iter().filter(|i| i.item_id == 20006).collect();
    assert_eq!(ins_20006.len(), 1);
    assert!(matches!(
        ins_20006[0].item,
        Some(pb::item_info::Item::Inscription(ref ins)) if ins.inscription_id == 20006 && ins.level == 3
    ));
    let ins_20007: Vec<_> = infos.iter().filter(|i| i.item_id == 20007).collect();
    assert_eq!(ins_20007.len(), 1);
    assert!(infos.iter().all(|i| i.item_id != 999999));
    let w_1001 = infos.iter().find(|i| i.item_id == 1001).unwrap();
    assert!(matches!(
        w_1001.item,
        Some(pb::item_info::Item::Weapon(ref w)) if w.weapon_id == 1001 && w.level == 1
    ));
}
