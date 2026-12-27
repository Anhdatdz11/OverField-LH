use super::*;
use lh_application::{
    canonical::{CanonicalImport, ImportRepository, import_canonical},
    handlers::{
        character_and_equipment::CharacterEquipmentRepository,
        economy_and_inventory::{EconomyRepository, EnergyVitalityState, TempPackEntry},
        item_ops::{BatchInventoryRepository, NewGear},
        progression::{AchieveRow, ProgressionRepository, QuestRow},
    },
    ports::{Repository, UnitOfWork},
};
use lh_catalog::{MANIFEST, sha256};
use lh_domain::fashion::CLEAR_APPEARANCE_SLOT;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

fn now_unix() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
    )
    .unwrap()
}

#[tokio::test]
async fn explorer_anniversary_1480_distinguishes_milestone_indices_and_event_ids() {
    let (dir, store, _) = setup_batch2_3().await;
    let mut tx = store.begin().await.unwrap();
    let player = PlayerId(42);
    tx.upsert_achieve(
        player,
        &AchieveRow {
            achieve_id: 88,
            count: 20,
            finished: true,
            rewarded: true,
            finish_time: 0,
        },
    )
    .await
    .unwrap();
    tx.insert_character_achieve_claim(player, 101, "reward_index", 1)
        .await
        .unwrap();
    tx.insert_character_achieve_claim(player, 101, "badge", 88)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let (addr, stop, task) = spawn_server(&store, batch2_3_catalog(dir.path())).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let rsp: pb::GetCharacterAchievementListRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_RSP,
            pb::GetCharacterAchievementListReq { character_id: 101 },
        )
        .await;
    assert_eq!(
        rsp.character_achievement_lst,
        // 20 are stored, but the goal is 1, and the original server never sent more than the goal.
        [pb::Achieve {
            achieve_id: 88,
            count: 1
        }]
    );
    assert_eq!(rsp.has_rewarded_ids, [1]);
    assert_eq!(rsp.rewarded_id_lst, [88]);
    drop(client);
    stop.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn timeline_reopens_with_remainder_and_rejects_clock_rollback() {
    use super::super::timeline::{RequestTime, advance};
    use lh_application::handlers::economy_and_inventory::EconomyReader;
    let (dir, store, _) = setup_batch2_3().await;
    let player = PlayerId(42);
    let base = now_unix();
    let mode = Mode {
        catalog: Some(batch2_3_catalog(dir.path())),
        ..Default::default()
    };
    let mut tx = store.begin().await.unwrap();
    let mut state = tx.energy_vitality_for_update(player).await.unwrap();
    let count = state.energy;
    state.energy_updated_at = base;
    tx.save_energy_vitality(player, &state).await.unwrap();
    tx.commit().await.unwrap();
    advance(
        &store,
        &mode,
        player,
        &mut RequestTime::new((base + 1_250) * 1_000, false),
    )
    .await
    .unwrap();
    let state = store.energy_vitality_state(player).await.unwrap();
    assert_eq!(
        (state.energy, state.energy_updated_at),
        (count + 2, base + 1_200)
    );
    store.close().await;
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 1)
        .await
        .unwrap();
    let mut backward = RequestTime::new((base + 60) * 1_000, false);
    assert!(
        advance(&store, &mode, player, &mut backward)
            .await
            .unwrap()
            .items
            .is_empty()
    );
    assert_eq!(backward.unix_seconds(), base + 1_250);
    advance(
        &store,
        &mode,
        player,
        &mut RequestTime::new((base + 1_800) * 1_000, false),
    )
    .await
    .unwrap();
    assert_eq!(
        store.energy_vitality_state(player).await.unwrap().energy,
        count + 3
    );
    let mut tx = store.begin().await.unwrap();
    tx.adjust_stackable(player, 11, 9, 1000).await.unwrap();
    tx.commit().await.unwrap();
    let mut future = RequestTime::new((base + 63_072_000) * 1_000, true);
    advance(&store, &mode, player, &mut future).await.unwrap();
    let after = store.energy_vitality_state(player).await.unwrap();
    assert_eq!((after.energy, after.vitality), (count + 1003, 240));
    let anchored = RequestTime::new(base * 1_000, true);
    assert_eq!(future.client_millis(), future.unix_millis());
    assert_eq!(anchored.client_millis(), anchored.unix_millis());
    assert_eq!(
        future.client_deadline_ms(future.unix_millis() + 1_000),
        future.client_millis() + 1_000
    );
    store.close().await;
}

pub(super) fn batch2_3_catalog(root: &Path) -> VerifiedCatalog {
    let cat_dir = root.join("batch2_3_catalog");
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
                    {"key": "Player_Energy_Buy_Times", "values": ["102:50:100", "102:100:100"]},
                    {"key": "Player_Vitality_Max_Count", "values": ["240"]},
                    {"key": "Player_Recover_Vitality_Second", "values": ["600"]},
                    {"key": "Player_Vitality_Buy_Times", "values": ["102:50:60"]},
                    {"key": "SupplyBox_Random_Time", "values": ["10", "30"]},
                    {"key": "MoonCard_Rveryday_Currency", "values": ["102:90"]},
                    {"key": "GameCoinMax", "values": ["6"]},
                    {"key": "GameCoinBuy", "values": ["102", "5", "1"]},
                    {"key": "CharacterLevelUpNeedItem", "values": ["190", "191", "192"]},
                    {"key": "InlayUnLockNeedStar", "values": ["3"]},
                    {"key": "InscriptionChangeItem", "values": ["101:500"]},
                    {"key": "Equip_Disassemble_MaxCount", "values": ["100"]},
                    {"key": "Fashion_ColoringPlan_Count", "values": ["5"]},
                    {"key": "Fashion_ColoringPlan_Price", "values": ["102:100"]},
                    {"key": "Fashion_DyeStuff_Num", "values": ["5"]},
                    {"key": "Fashion_dye_ProbabilityAdd", "values": ["10"]},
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
        json!({"i_d": 125, "new_bag_item_tag": 9}),
        json!({"i_d": 126, "new_bag_item_tag": 9}),
        json!({"i_d": 127, "new_bag_item_tag": 9}),
        json!({"i_d": 128, "new_bag_item_tag": 9}),
        json!({"i_d": 130, "new_bag_item_tag": 9}),
        json!({"i_d": 170, "new_bag_item_tag": 35, "relate_i_d": 50}),
        json!({"i_d": 180, "new_bag_item_tag": 32, "relate_i_d": 30}),
        json!({"i_d": 190, "new_bag_item_tag": 19, "relate_i_d": 1000}),
        json!({"i_d": 401, "new_bag_item_tag": 26}),
        json!({"i_d": 501, "new_bag_item_tag": 1, "relate_i_d": 501}),
        json!({"i_d": 601, "new_bag_item_tag": 2}),
        json!({"i_d": 602, "new_bag_item_tag": 2}),
        json!({"i_d": 678, "new_bag_item_tag": 2}),
        json!({"i_d": 679, "new_bag_item_tag": 3}),
        json!({"i_d": 681, "new_bag_item_tag": 3}),
        json!({"i_d": 7001, "new_bag_item_tag": 9}),
        json!({"i_d": 8001, "new_bag_item_tag": 21, "relate_i_d": 8001}),
        json!({"i_d": 8002, "new_bag_item_tag": 21, "relate_i_d": 8002}),
        json!({"i_d": 4050, "new_bag_item_tag": 31}),
        json!({"i_d": 9001, "new_bag_item_tag": 43}),
        json!({"i_d": 9002, "new_bag_item_tag": 44}),
        json!({"i_d": 31_000, "new_bag_item_tag": 34}),
        json!({"i_d": 100_000_022, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_032, "new_bag_item_tag": 22}),
        json!({"i_d": 100_000_033, "new_bag_item_tag": 22}),
        json!({"i_d": 101_000_004, "new_bag_item_tag": 9}),
        json!({"i_d": 54_000_001, "new_bag_item_tag": 5}),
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
                    {"i_d": 101, "reward_pool_group": [{"reward_pool_group_i_d": 101}]},
                    {"i_d": 201, "reward_pool_group": [{"reward_pool_group_i_d": 201}]},
                    {"i_d": 202, "reward_pool_group": [{"reward_pool_group_i_d": 202}]},
                    {"i_d": 203, "reward_pool_group": [{"reward_pool_group_i_d": 203}]},
                    {"i_d": 204, "reward_pool_group": [{"reward_pool_group_i_d": 204}]},
                    {"i_d": 205, "reward_pool_group": [{"reward_pool_group_i_d": 205}]},
                    {"i_d": 206, "reward_pool_group": [{"reward_pool_group_i_d": 206}]},
                    {"i_d": 207, "reward_pool_group": [{"reward_pool_group_i_d": 207}]}
                ]
            },
            "reward_item_pool": {
                "datas": [
                    {"i_d": 101, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 250}]},
                    {"i_d": 201, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 30}]},
                    {"i_d": 202, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 500}]},
                    {"i_d": 203, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 15}]},
                    {"i_d": 204, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 20}]},
                    {"i_d": 205, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 150}]},
                    {"i_d": 206, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 75}]},
                    {"i_d": 207, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 40}]}
                ]
            }
        }),
    );

    add(
        "data/GiftBag.json",
        json!({
            "gift_bag": {
                "datas": [
                    {"i_d": 501, "player_lv": 1, "new_special_gift_bag": 0, "gift_bag_group": [{"reward_pool_group_i_d": 206}]}
                ]
            }
        }),
    );

    add(
        "data/QuickObtaining.json",
        json!({
            "quick_obtaining": {
                "datas": [
                    {"i_d": 130, "quick_obtaining_item": [{"player_level": 1, "num": 3, "need_vitality": 20, "need_specialcurrency": 0}]}
                ]
            }
        }),
    );

    add(
        "data/Shop.json",
        json!({
            "info": {"datas": [{"i_d": 1, "grid_i_d": 1}, {"i_d": 2, "grid_i_d": 2}]},
            "grid": {
                "datas": [{
                    "i_d": 1,
                    "items": [
                        {"grid_i_d": 1, "shop_pool_i_d": 10, "buy_max_count": 2, "new_shop_refresh_type": 0, "goods_i_d": ""},
                        {"grid_i_d": 2, "shop_pool_i_d": 10, "buy_max_count": 1, "new_shop_refresh_type": 0, "goods_i_d": "iap.pack.1"}
                    ]
                }, {"i_d": 2, "items": [
                    {"grid_i_d": 1, "index": 15, "shop_pool_i_d": 11, "buy_max_count": 1,
                     "new_shop_refresh_type": 2, "refresh_time": [24, 0]}
                ]}]
            },
            "pool": {
                "datas": [{
                    "i_d": 10,
                    "items": [{
                        "index": 1, "min_level": 1, "max_level": 99,
                        "item_i_d": 101, "item_num": 100,
                        "shop_currency_item": [{"currency_i_d": 102, "price": 10, "increasing_i_d": 0}]
                    }]
                }, {"i_d": 11, "items": [{"index": 7, "item_i_d": 101, "item_num": 25}]}]
            },
            "increasing": {"datas": []}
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
    let player_levels: Vec<_> = (1..=10)
        .map(|lv| json!({"i_d": lv, "need_exp": 100, "reward_i_d": 201}))
        .collect();
    add(
        "data/Level.json",
        json!({"world_level": {"datas": world_levels}, "player_level": {"datas": player_levels}}),
    );

    let mut scenes = vec![json!({"i_d": 9999, "scene_name": "Synthetic garden"})];
    scenes.extend((1..=5).map(|id| json!({"i_d": id, "scene_name": "World", "new_scene_type": 1})));
    add("data/Scene.json", json!({"scene": {"datas": scenes}}));

    add(
        "data/Quest.json",
        json!({"quest": {"datas": [{"i_d": 3001, "reward": 202, "first_reward": 202}]}}),
    );
    add(
        "data/Achieve.json",
        json!({"achieve": {"datas": [{"i_d": 88}]}}),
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
            "manual": {
                "datas": [{
                    "manual_items": [
                        {"flag_i_d": 7, "un_lock_reward_i_d": 204},
                        {"flag_i_d": 77, "un_lock_reward_i_d": 0}
                    ]
                }]
            },
            "manual_dungeon": {"datas": []}
        }),
    );
    add(
        "data/DailyTask.json",
        json!({"daily_task_reward": {"datas": [{"i_d": 1, "cost_item_i_d": 124, "cost_item_num": 60}]}}),
    );
    add(
        "data/Character.json",
        json!({
            "character": {
                "datas": [
                    {
                        "i_d": 101,
                        "growth_level_i_d": 1,
                        "rule_i_d": 1,
                        "star_effect_i_d": 1,
                        "repeat_item_i_d": 127,
                        "new_weapon_system_type": 7,
                        "character_achieve_i_d": 101,
                        "achieve_reward_i_d": 101
                    },
                    {
                        "i_d": 102,
                        "growth_level_i_d": 1,
                        "rule_i_d": 1,
                        "star_effect_i_d": 1,
                        "repeat_item_i_d": 127,
                        "new_weapon_system_type": 7
                    }
                ]
            },
            "level": {
                "datas": [{
                    "i_d": 1,
                    "level_info": (1..=30).map(|lv| json!({"level": lv, "need_player_level": 1, "need_exp": 500, "exp_to_coin": 1.0})).collect::<Vec<_>>()
                }]
            },
            "level_rule": {
                "datas": [{
                    "i_d": 1,
                    "level_rule_info": [{"top_level": 20, "top_max_level": 40, "rule_need_item": [{"need_item_i_d": 128, "need_item_count": 2}]}]
                }]
            },
            "character_star": {
                "datas": [{
                    "i_d": 1,
                    "star_info": (2..=6).map(|s| json!({"star": s, "item_num": 1})).collect::<Vec<_>>()
                }]
            },
            "character_achieve": {
                "datas": [{
                    "i_d": 101,
                    "achieve_info": [{"achieve_i_d": 88, "item_i_d": 101, "item_count": 1}]
                }]
            },
            "character_achieve_reward": {
                "datas": [{
                    "i_d": 101,
                    "achieve_reward_info": [
                        {"num": 1, "unlock_item_i_d": 0, "unlock_item_count": 0, "reward_item_i_d": 101, "reward_item_count": 50, "new_reward_price_type": 0},
                        {"num": 2, "unlock_item_i_d": 0, "unlock_item_count": 0, "reward_item_i_d": 102, "reward_item_count": 20, "new_reward_price_type": 1}
                    ]
                }]
            }
        }),
    );
    add(
        "data/Spell.json",
        json!({
            "spell_info": {"datas": [{"i_d": 3, "spell_configure_items": [{"level": 2, "cost_i_d": 1}]}]},
            "spell_level_up_info": {"datas": [{"i_d": 1, "spell_level_up_info_item": [{"item_i_d": [126], "num": [1]}]}]}
        }),
    );
    add(
        "data/Weapon.json",
        json!({
            "weapon": {
                "datas": [
                    {"i_d": 601, "new_weapon_system_type": 7, "weapon_property_i_d": 1},
                    {"i_d": 602, "new_weapon_system_type": 5, "weapon_property_i_d": 1},
                    {"i_d": 678, "new_weapon_system_type": 7, "weapon_property_i_d": 1}
                ]
            },
            "weapon_property": {
                "datas": [{"i_d": 1, "weapon_property_group_info": [{"min_level": 1, "max_level": 99, "min_attack": 100.0, "min_damage_balance": 1.0, "min_critical_ratio": 0.05, "strengthen_i_d": 1, "disassemble_i_d": 1}]}]
            },
            "weapon_strengthen": {
                "datas": [{"i_d": 1, "weapon_strengthen_group_info": [{"level": 4, "add_attack": 25.0, "weapon_strength_need_item": [{"need_item_i_d": 130, "need_item_count": 2}]}]}]
            },
            "weapon_disassemble": {
                "datas": [{"i_d": 1, "weapon_disassemble_item": [{"item_i_d": 130, "item_min_count": 3}]}]
            }
        }),
    );
    add(
        "data/Armor.json",
        json!({
            "armor": {
                "datas": [
                    {"i_d": 679, "new_equip_type": 3, "armor_property_i_d": 1},
                    {"i_d": 681, "new_equip_type": 2, "armor_property_i_d": 1}
                ]
            },
            "armor_property": {
                "datas": [{"i_d": 1, "armor_property_group_info": [{"min_level": 1, "max_level": 99, "min_ext_hp": 200.0, "strengthen_i_d": 1, "disassemble_i_d": 1}]}]
            },
            "armor_strengthen": {
                "datas": [{"i_d": 1, "armor_strengthen_group_info": [{"level": 1, "add_ext_hp": 40.0, "armor_strength_need_item": [{"need_item_i_d": 130, "need_item_count": 1}]}]}]
            },
            "armor_disassemble": {
                "datas": [{"i_d": 1, "armor_disassemble_item": [{"item_i_d": 130, "item_min_count": 2}]}]
            }
        }),
    );
    add(
        "data/Poster.json",
        json!({
            "poster": {"datas": [{"i_d": 54_000_001, "item_i_d": 54_000_001, "illustration_i_d": 54_000_001, "property_i_d": 1}]},
            "poster_illustration": {"datas": [{"i_d": 54_000_001, "reward_i_d": 205}]},
            "poster_property": {"datas": [{"i_d": 1, "poster_property_group_info": [{"star": 1}, {"star": 5}]}]}
        }),
    );
    add(
        "data/Inscription.json",
        json!({"inscription": {"datas": [{"i_d": 7001}, {"i_d": 7002}]}}),
    );
    add(
        "data/Fashion.json",
        json!({"fashion_info": {"datas": [{"i_d": 8001}, {"i_d": 8002}]}}),
    );
    add(
        "data/DyeStuff.json",
        json!({"dye_data": {"datas": [{"i_d": 401}]}}),
    );
    add("data/Head.json", json!({"head": {"datas": [{"i_d": 777}]}}));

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

pub(super) struct SeedGearIds {
    pub(super) weapon_ok: u32,
    pub(super) weapon_wrong_sys: u32,
    poster_main: u32,
    poster_fodder: u32,
    armor_slot4: u32,
}

pub(super) async fn setup_batch2_3() -> (tempfile::TempDir, SqliteStore, SeedGearIds) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(2, 3, 2, 1, 1)).unwrap();
    save["profile"]["world_level"] = json!({"value": 1});
    save["profile"]["level"] = json!({"value": 1});
    save["profile"]["unlock_function_ids"] = json!([0, 5, 1001, 100_000_022]);
    for c in save["characters"]["roster"].as_array_mut().unwrap() {
        c["level"] = json!(1);
        c["max_level"] = json!(20);
        c["star_rank"] = json!(1);
        c["appearance"] = json!({});
    }
    save["appearances_and_outfits"]["owned_fashion_ids"] = json!([8001, 12]);
    save["appearances_and_outfits"]["unlocked_head_ids"] = json!([777, 11]);
    save["equipment_and_loadouts"]["instanced_gear"] = json!([]);
    save["equipment_and_loadouts"]["character_equipment_presets"] = json!([
        {"character_id": 101, "preset_index": 0, "weapon_instance_id": null, "armor_instance_ids": [], "poster_instance_ids": []},
        {"character_id": 101, "preset_index": 1, "weapon_instance_id": null, "armor_instance_ids": [], "poster_instance_ids": []},
        {"character_id": 102, "preset_index": 0, "weapon_instance_id": null, "armor_instance_ids": [], "poster_instance_ids": []},
        {"character_id": 102, "preset_index": 1, "weapon_instance_id": null, "armor_instance_ids": [], "poster_instance_ids": []}
    ]);
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    for (item_id, count) in [
        (1_u32, 150_i64),
        (10, 100),
        (11, 200),
        (12, 1),
        (101, 5_000),
        (102, 500),
        (124, 150),
        (126, 5),
        (127, 3),
        (128, 4),
        (130, 10),
        (170, 2),
        (180, 2),
        (190, 2),
        (401, 60),
        (501, 2),
        (7001, 2),
        (9001, 1),
        (9002, 1),
        (100_000_032, 1),
        (101_000_004, 5),
    ] {
        stackables.push(json!({"item_id": item_id, "bag_tab": 1, "count": count}));
    }
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-08T00:00:00Z",
    )
    .await
    .unwrap();

    let player = PlayerId(42);
    let now = now_unix();
    let mut tx = store.begin().await.unwrap();
    let weapon_ok = tx
        .insert_instanced_gear(
            player,
            &NewGear {
                gear_category: "weapon".into(),
                config_id: 601,
                level: 1,
                rank: 0,
                main_stats: json!({"attack":100,"damage_balance":100,"critical_ratio":500,"strength_level":3,"strength_exp":0,"property_index":0,"inscription1":0,"durability":100}),
                sub_stats: json!([]),
            },
        )
        .await
        .unwrap();
    let weapon_wrong_sys = tx
        .insert_instanced_gear(
            player,
            &NewGear {
                gear_category: "weapon".into(),
                config_id: 602,
                level: 1,
                rank: 1,
                main_stats: json!({"attack":100,"damage_balance":100,"critical_ratio":500,"strength_level":0,"strength_exp":0,"property_index":0,"inscription1":0,"durability":100}),
                sub_stats: json!([]),
            },
        )
        .await
        .unwrap();
    let poster_main = tx
        .insert_instanced_gear(
            player,
            &NewGear {
                gear_category: "poster".into(),
                config_id: 54_000_001,
                level: 1,
                rank: 1,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
        )
        .await
        .unwrap();
    let poster_fodder = tx
        .insert_instanced_gear(
            player,
            &NewGear {
                gear_category: "poster".into(),
                config_id: 54_000_001,
                level: 1,
                rank: 1,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
        )
        .await
        .unwrap();
    let armor_slot4 = tx
        .insert_instanced_gear(
            player,
            &NewGear {
                gear_category: "armor".into(),
                config_id: 681,
                level: 1,
                rank: 0,
                main_stats: json!({"main_property_type":1,"main_property_val":200,"strength_level":0,"strength_exp":0,"property_index":0}),
                sub_stats: json!([]),
            },
        )
        .await
        .unwrap();

    tx.save_energy_vitality(
        player,
        &EnergyVitalityState {
            energy: 100,
            energy_buy_num: 0,
            energy_buy_day: 0,
            energy_updated_at: now,
            vitality: 100,
            vitality_buy_num: 0,
            vitality_buy_day: 0,
            vitality_updated_at: now,
            month_card_overdue_time: now + 86_400,
            month_card_reward_days: 0,
            month_card_last_claim_day: 0,
        },
    )
    .await
    .unwrap();
    tx.save_supply_box(player, "scheduled", now - 60, "")
        .await
        .unwrap();
    tx.replace_temp_pack(
        player,
        &[
            TempPackEntry {
                slot_index: 0,
                item_id: 101,
                item_tag: 9,
                count: 55,
                gear_category: None,
                level: 1,
                rank: 0,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
            TempPackEntry {
                slot_index: 1,
                item_id: 102,
                item_tag: 9,
                count: 5,
                gear_category: None,
                level: 1,
                rank: 0,
                main_stats: json!({}),
                sub_stats: json!([]),
            },
            TempPackEntry {
                slot_index: 2,
                item_id: 681,
                item_tag: 3,
                count: 1,
                gear_category: Some("armor".into()),
                level: 1,
                rank: 0,
                main_stats: json!({"main_property_type":1,"main_property_val":200,"strength_level":0,"strength_exp":0,"property_index":0}),
                sub_stats: json!([]),
            },
        ],
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    (
        dir,
        store,
        SeedGearIds {
            weapon_ok,
            weapon_wrong_sys,
            poster_main,
            poster_fodder,
            armor_slot4,
        },
    )
}

async fn spawn_server(
    store: &SqliteStore,
    catalog: VerifiedCatalog,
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
                    credential: Some(credential()),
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
#[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
async fn post_cp4c_pinned_achievement_completion_survives_reopen() {
    use lh_application::{ProvisionPlayer, boot, canonical::seed_profile, ports::OsUidRandom};

    let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = lh_catalog::Catalog::load_cn_nov25(&root).unwrap();
    let group = 60_010_000;
    let id = catalog.achieve_group_entries(group).unwrap()[0]["achieve_condition_i_d"]
        .as_u64()
        .unwrap() as u32;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("achievement.sqlite3");
    let store = SqliteStore::open(&path, 1).await.unwrap();
    let utc = store.utc_now().await.unwrap();
    store
        .set_metadata(catalog.manifest_sha256(), "none", &utc)
        .await
        .unwrap();
    let player = PlayerId(11);
    seed_profile(
        &store,
        &catalog,
        &mut OsUidRandom,
        ProvisionPlayer {
            account_type: 30114,
            sdk_uid: "post-cp4c-achieve-fixture".into(),
            player,
            name: "AchievementFixture".into(),
            tier: lh_types::UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: lh_domain::GardenChannel::SCENE,
            utc,
        },
    )
    .await
    .unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.upsert_achieve(
        player,
        &AchieveRow {
            achieve_id: id,
            count: 5,
            finished: true,
            finish_time: 1_760_000_000,
            rewarded: false,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&path, 1).await.unwrap();
    let boot::Reply::GetAchieveOneGroupRsp(reply) = boot::read(
        &reopened,
        &catalog,
        player,
        boot::Query::Achievements(group),
    )
    .await
    .unwrap() else {
        panic!("unexpected achievement response");
    };
    let group = reply.current_group_achieve_info.unwrap();
    assert_eq!(
        group
            .achieve_lst
            .iter()
            .find(|row| row.achieve_id == id)
            .unwrap()
            .count,
        5
    );
    assert_eq!(
        group.finish_achieve_lst,
        [pb::FinishAchieveInfo {
            achieve_id: id,
            finish_time: 1_760_000_000
        }]
    );
    reopened.check_integrity().await.unwrap();
    reopened.close().await;
}

#[tokio::test]
async fn batch2_economy_and_progression_loopback_and_reopen() {
    let (dir, store, _) = setup_batch2_3().await;
    let catalog = batch2_3_catalog(dir.path());
    let (addr, shutdown, task) = spawn_server(&store, catalog).await;
    let (mut client, _, main0, _, _) = boot_client(addr).await;
    assert!(main0.month_card_over_due_time > 0);
    assert!(main0.reward_levels.is_empty());

    // 1. ItemUseReq: D7 non-tag-22 token 101000004 rejected; tag-22 100000032 unlocks + notice; gift bag 501 + potions 170/180
    let bad_unlock: pb::ItemUseRsp = client
        .rpc(
            cmd::ITEM_USE_REQ,
            cmd::ITEM_USE_RSP,
            pb::ItemUseReq {
                item_id: 101_000_004,
                num: 1,
                choose_item_id: 0,
            },
        )
        .await;
    assert_eq!(bad_unlock.status, pb::StatusCode::BadReq as i32);

    let ok_unlock: pb::ItemUseRsp = client
        .rpc(
            cmd::ITEM_USE_REQ,
            cmd::ITEM_USE_RSP,
            pb::ItemUseReq {
                item_id: 100_000_032,
                num: 1,
                choose_item_id: 0,
            },
        )
        .await;
    assert_eq!(ok_unlock.status, OK);
    assert_pack_balance(&client.pack_notice().await, 100_000_032, 0);
    let unlock_notice: pb::PlayerUnlockFunctionNotice =
        client.next().await.decode_message().unwrap();
    assert_eq!(unlock_notice.unlock_functions, vec![100_000_032]);

    let p_exp: pb::ItemUseRsp = client
        .rpc(
            cmd::ITEM_USE_REQ,
            cmd::ITEM_USE_RSP,
            pb::ItemUseReq {
                item_id: 1,
                num: 150,
                choose_item_id: 0,
            },
        )
        .await;
    assert_eq!(p_exp.status, OK);
    assert_pack_balance(&client.pack_notice().await, 1, 0);
    let exp_notice: pb::PlayerLevelExpNotice = client.next().await.decode_message().unwrap();
    assert!(exp_notice.level >= 2);

    let gift: pb::ItemUseRsp = client
        .rpc(
            cmd::ITEM_USE_REQ,
            cmd::ITEM_USE_RSP,
            pb::ItemUseReq {
                item_id: 501,
                num: 1,
                choose_item_id: 0,
            },
        )
        .await;
    assert_eq!(gift.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // 2. ShopInfo & ShopBuy (IAP rejection + limit enforcement)
    let shop: pb::ShopInfoRsp = client
        .rpc(
            cmd::SHOP_INFO_REQ,
            cmd::SHOP_INFO_RSP,
            pb::ShopInfoReq { shop_id: 1 },
        )
        .await;
    assert_eq!((shop.status, shop.grids.len()), (OK, 2));

    let iap: pb::ShopBuyRsp = client
        .rpc(
            cmd::SHOP_BUY_REQ,
            cmd::SHOP_BUY_RSP,
            pb::ShopBuyReq {
                shop_id: 1,
                grid_id: 2,
                item_id: 0,
                buy_times: 1,
            },
        )
        .await;
    assert_eq!(iap.status, pb::StatusCode::Fail as i32);

    let buy_ok: pb::ShopBuyRsp = client
        .rpc(
            cmd::SHOP_BUY_REQ,
            cmd::SHOP_BUY_RSP,
            pb::ShopBuyReq {
                shop_id: 1,
                grid_id: 1,
                item_id: 101,
                buy_times: 2,
            },
        )
        .await;
    assert_eq!((buy_ok.status, buy_ok.grids.unwrap().buy_times), (OK, 2));
    assert_pack_balance(&client.pack_notice().await, 102, 480);

    let buy_limit: pb::ShopBuyRsp = client
        .rpc(
            cmd::SHOP_BUY_REQ,
            cmd::SHOP_BUY_RSP,
            pb::ShopBuyReq {
                shop_id: 1,
                grid_id: 1,
                item_id: 101,
                buy_times: 1,
            },
        )
        .await;
    assert_eq!(buy_limit.status, pb::StatusCode::ShopGridBuyNumLimit as i32);

    // 3. EnergyInfo/Buy, VitalityInfo/Buy, ItemSweep, CollectCoin, GamePlayReward, MonthCardReward, BuyGameCoin, TempPack (Sort/Drop/Wear/Store)
    let eng_info: pb::PlayerEnergyInfoRsp = client
        .rpc(
            cmd::PLAYER_ENERGY_INFO_REQ,
            cmd::PLAYER_ENERGY_INFO_RSP,
            pb::PlayerEnergyInfoReq {},
        )
        .await;
    assert_eq!(eng_info.status, OK);
    let ene_buy: pb::PlayerEnergyBuyRsp = client
        .rpc(
            cmd::PLAYER_ENERGY_BUY_REQ,
            cmd::PLAYER_ENERGY_BUY_RSP,
            pb::PlayerEnergyBuyReq {},
        )
        .await;
    assert_eq!((ene_buy.status, ene_buy.energy_buy_num), (OK, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let vit: pb::PlayerVitalityRsp = client
        .rpc(
            cmd::PLAYER_VITALITY_REQ,
            cmd::PLAYER_VITALITY_RSP,
            pb::PlayerVitalityReq {},
        )
        .await;
    assert_eq!(vit.status, OK);
    let vit_buy: pb::PlayerVitalityBuyRsp = client
        .rpc(
            cmd::PLAYER_VITALITY_BUY_REQ,
            cmd::PLAYER_VITALITY_BUY_RSP,
            pb::PlayerVitalityBuyReq {},
        )
        .await;
    assert_eq!((vit_buy.status, vit_buy.vitality_buy_num), (OK, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let sweep: pb::ItemSweepRsp = client
        .rpc(
            cmd::ITEM_SWEEP_REQ,
            cmd::ITEM_SWEEP_RSP,
            pb::ItemSweepReq {
                item_id: 130,
                count: 6,
                is_sweep: true,
            },
        )
        .await;
    assert_eq!(sweep.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let coin: pb::CollectCoinRsp = client
        .rpc(
            cmd::COLLECT_COIN_REQ,
            cmd::COLLECT_COIN_RSP,
            pb::CollectCoinReq { coin_index: 207 },
        )
        .await;
    assert_ne!(coin.status, OK);

    let gp: pb::GamePlayRewardRsp = client
        .rpc(
            cmd::GAME_PLAY_REWARD_REQ,
            cmd::GAME_PLAY_REWARD_RSP,
            pb::GamePlayRewardReq {
                reward_id: 207,
                num: 1,
            },
        )
        .await;
    assert_ne!(gp.status, OK);

    let mc: pb::MonthCardRewardRsp = client
        .rpc(
            cmd::MONTH_CARD_REWARD_REQ,
            cmd::MONTH_CARD_REWARD_RSP,
            pb::MonthCardRewardReq {},
        )
        .await;
    assert_eq!((mc.status, mc.month_card_reward_days), (OK, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let gc: pb::BuyGameCoinRsp = client
        .rpc(
            cmd::BUY_GAME_COIN_REQ,
            cmd::BUY_GAME_COIN_RSP,
            pb::BuyGameCoinReq { buy_count: 2 },
        )
        .await;
    assert_eq!(gc.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let tp_sort: pb::TempPackSortRsp = client
        .rpc(
            cmd::TEMP_PACK_SORT_REQ,
            cmd::TEMP_PACK_SORT_RSP,
            pb::TempPackSortReq::default(),
        )
        .await;
    assert_eq!(tp_sort.status, OK);
    let tp_drop: pb::TempPackItemDropRsp = client
        .rpc(
            cmd::TEMP_PACK_ITEM_DROP_REQ,
            cmd::TEMP_PACK_ITEM_DROP_RSP,
            pb::TempPackItemDropReq { index: 1 },
        )
        .await;
    assert_eq!(tp_drop.status, OK);
    let tp_wear: pb::TempPackWearEquipRsp = client
        .rpc(
            cmd::TEMP_PACK_WEAR_EQUIP_REQ,
            cmd::TEMP_PACK_WEAR_EQUIP_RSP,
            pb::TempPackWearEquipReq {
                index: 2,
                char_id: 102,
            },
        )
        .await;
    assert_eq!(tp_wear.status, OK);
    assert!(
        client
            .pack_notice()
            .await
            .items
            .iter()
            .any(|detail| matches!(
                detail.main_item.as_ref().and_then(|item| item.item.as_ref()),
            Some(pb::item_info::Item::Armor(a)) if a.wearer_id == 102
            ))
    );
    let tp_store: pb::TempPackItemStoreRsp = client
        .rpc(
            cmd::TEMP_PACK_ITEM_STORE_REQ,
            cmd::TEMP_PACK_ITEM_STORE_RSP,
            pb::TempPackItemStoreReq {},
        )
        .await;
    assert_eq!(tp_store.status, OK);
    let moved = client.pack_notice().await;
    assert!(!moved.items.is_empty() && !moved.is_clear_temp_pack);
    let cleared = client.pack_notice().await;
    assert!(cleared.items.is_empty() && cleared.is_clear_temp_pack);

    // 4. D8 SupplyBox claim -> premature reject
    let sb_ok: pb::SupplyBoxRewardRsp = client
        .rpc(
            cmd::SUPPLY_BOX_REWARD_REQ,
            cmd::SUPPLY_BOX_REWARD_RSP,
            pb::SupplyBoxRewardReq {},
        )
        .await;
    assert_eq!(sb_ok.status, OK);
    assert!(sb_ok.next_reward_time > 0);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let sb_early: pb::SupplyBoxRewardRsp = client
        .rpc(
            cmd::SUPPLY_BOX_REWARD_REQ,
            cmd::SUPPLY_BOX_REWARD_RSP,
            pb::SupplyBoxRewardReq {},
        )
        .await;
    assert_eq!(sb_early.status, pb::StatusCode::Fail as i32);

    // 5. Online-only rejections. The player's own wish list is kept locally.
    assert_eq!(
        client
            .rpc::<pb::CreatePayOrderRsp>(
                cmd::CREATE_PAY_ORDER_REQ,
                cmd::CREATE_PAY_ORDER_RSP,
                pb::CreatePayOrderReq::default()
            )
            .await
            .status,
        pb::StatusCode::NotPayment as i32
    );
    assert_eq!(
        client
            .rpc::<pb::WishListOperateRsp>(
                cmd::WISH_LIST_OPERATE_REQ,
                cmd::WISH_LIST_OPERATE_RSP,
                pb::WishListOperateReq::default()
            )
            .await
            .status,
        pb::StatusCode::BadReq as i32
    );
    assert_eq!(
        client
            .rpc::<pb::WishListByShopIdRsp>(
                cmd::WISH_LIST_BY_SHOP_ID_REQ,
                cmd::WISH_LIST_BY_SHOP_ID_RSP,
                pb::WishListByShopIdReq::default()
            )
            .await
            .status,
        OK
    );
    assert_eq!(
        client
            .rpc::<pb::WishListBuyRsp>(
                cmd::WISH_LIST_BUY_REQ,
                cmd::WISH_LIST_BUY_RSP,
                pb::WishListBuyReq::default()
            )
            .await
            .status,
        pb::StatusCode::Fail as i32
    );
    assert_eq!(
        client
            .rpc::<pb::SpOperateRsp>(
                cmd::SP_OPERATE_REQ,
                cmd::SP_OPERATE_RSP,
                pb::SpOperateReq::default()
            )
            .await
            .status,
        pb::StatusCode::Fail as i32
    );

    // 6. Progression: World level 1 (wire 1, DB 2) unlock fails until achieve 88 finished AND manual flag 77 unlocked
    let wl_locked: pb::UnlockWorldLevelRsp = client
        .rpc(
            cmd::UNLOCK_WORLD_LEVEL_REQ,
            cmd::UNLOCK_WORLD_LEVEL_RSP,
            pb::UnlockWorldLevelReq { world_level: 1 },
        )
        .await;
    assert_eq!(wl_locked.status, pb::StatusCode::Fail as i32);

    let mf77: pb::ManualFlagUnlockRsp = client
        .rpc(
            cmd::MANUAL_FLAG_UNLOCK_REQ,
            cmd::MANUAL_FLAG_UNLOCK_RSP,
            pb::ManualFlagUnlockReq { flag_id: 77 },
        )
        .await;
    assert_eq!(mf77.status, OK);
    let mf77_notice: pb::FlagUnlockAddNotice = client.next().await.decode_message().unwrap();
    assert_eq!(mf77_notice.flag_ids, vec![77]);

    {
        let mut tx = store.begin().await.unwrap();
        tx.insert_retained(PlayerId(42), &BTreeMap::from([("m1_boot_v1_2.achievement_groups", json!({
            "state": "known", "groups": {"7001": {"isReward": false, "currentGroupAchieveInfo": {
                "groupId": 7001, "achieveLst": [{"achieveId": 88, "count": 0}],
                "finishAchieveLst": [], "rewardedAchieveIdLst": []
            }}}
        }))])).await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 88,
                count: 1,
                finished: true,
                finish_time: 1000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    let wl_ok: pb::UnlockWorldLevelRsp = client
        .rpc(
            cmd::UNLOCK_WORLD_LEVEL_REQ,
            cmd::UNLOCK_WORLD_LEVEL_RSP,
            pb::UnlockWorldLevelReq { world_level: 1 },
        )
        .await;
    assert_eq!((wl_ok.status, wl_ok.world_level), (OK, 1));

    // Quest accept -> mark finished via repository -> claim reward
    let qa: pb::AcceptQuestRsp = client
        .rpc(
            cmd::ACCEPT_QUEST_REQ,
            cmd::ACCEPT_QUEST_RSP,
            pb::AcceptQuestReq {
                quest_id: 3001,
                quest_type: 1,
            },
        )
        .await;
    assert_eq!(qa.status, OK);
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_quest(
            PlayerId(42),
            &QuestRow {
                quest_id: 3001,
                quest_type: 1,
                status: 2,
                complete_count: 0,
                bonus_times: 0,
                activity_id: 0,
                conditions: Vec::new(),
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let qc: pb::ClaimQuestRewardRsp = client
        .rpc(
            cmd::CLAIM_QUEST_REWARD_REQ,
            cmd::CLAIM_QUEST_REWARD_RSP,
            pb::ClaimQuestRewardReq {
                quest_id: 3001,
                quest_type: 1,
            },
        )
        .await;
    assert_eq!(qc.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::QUEST_NOTICE);

    // Achieve award + group list + group award
    let a_one: pb::GetOneAchieveAwardRsp = client
        .rpc(
            cmd::GET_ONE_ACHIEVE_AWARD_REQ,
            cmd::GET_ONE_ACHIEVE_AWARD_RSP,
            pb::GetOneAchieveAwardReq { achieve_id: 88 },
        )
        .await;
    assert_eq!(a_one.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let a_grp: pb::GetAchieveGroupAwardRsp = client
        .rpc(
            cmd::GET_ACHIEVE_GROUP_AWARD_REQ,
            cmd::GET_ACHIEVE_GROUP_AWARD_RSP,
            pb::GetAchieveGroupAwardReq { group_id: 7001 },
        )
        .await;
    assert_eq!(a_grp.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let a_list: pb::GetAchieveGroupListRsp = client
        .rpc(
            cmd::GET_ACHIEVE_GROUP_LIST_REQ,
            cmd::GET_ACHIEVE_GROUP_LIST_RSP,
            pb::GetAchieveGroupListReq {},
        )
        .await;
    assert_eq!(a_list.status, OK);
    assert!(a_list.rewarded_group_id_lst.contains(&7001));

    // Manual flag 7 unlock + reward + query via 1861 boot query
    let mf7: pb::ManualFlagUnlockRsp = client
        .rpc(
            cmd::MANUAL_FLAG_UNLOCK_REQ,
            cmd::MANUAL_FLAG_UNLOCK_RSP,
            pb::ManualFlagUnlockReq { flag_id: 7 },
        )
        .await;
    assert_eq!(mf7.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::FLAG_UNLOCK_ADD_NOTICE);
    let mf7_rew: pb::ManualFlagRewardRsp = client
        .rpc(
            cmd::MANUAL_FLAG_REWARD_REQ,
            cmd::MANUAL_FLAG_REWARD_RSP,
            pb::ManualFlagRewardReq { flag_id: 7 },
        )
        .await;
    assert_eq!(mf7_rew.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let manuals: pb::ManualListRsp = client
        .rpc(
            cmd::MANUAL_LIST_REQ,
            cmd::MANUAL_LIST_RSP,
            pb::ManualListReq {},
        )
        .await;
    assert!(
        manuals
            .flags
            .iter()
            .any(|f| f.flag_id == 7 && f.status == 1)
    );

    // Player level reward 1 (persists in 1006.reward_levels) + Tutorial + DailyTaskExchange (2602 -> 2601 notice + deduct 60 of item 124)
    let lv_rew: pb::PlayerLevelRewardRsp = client
        .rpc(
            cmd::PLAYER_LEVEL_REWARD_REQ,
            cmd::PLAYER_LEVEL_REWARD_RSP,
            pb::PlayerLevelRewardReq { level: 1 },
        )
        .await;
    assert_eq!(lv_rew.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let tut: pb::TutorialRsp = client
        .rpc(
            cmd::TUTORIAL_REQ,
            cmd::TUTORIAL_RSP,
            pb::TutorialReq {
                tutorial_id: 1,
                tutorial_name: "intro".into(),
            },
        )
        .await;
    assert_eq!(tut.status, OK);

    let dte: pb::DailyTaskExchangeRsp = client
        .rpc(
            cmd::DAILY_TASK_EXCHANGE_REQ,
            cmd::DAILY_TASK_EXCHANGE_RSP,
            pb::DailyTaskExchangeReq {
                exchange_all: false,
            },
        )
        .await;
    assert_eq!((dte.status, dte.today_converted), (OK, 1));
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    assert_eq!(client.next().await.msg_id(), cmd::DAILY_TASK_UPDATE_NOTICE);

    // Reopen check: 1006 hydrates reward_levels & daily_task
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let catalog2 = batch2_3_catalog(dir.path());
    let (addr2, shutdown2, task2) = spawn_server(&reopened, catalog2).await;
    let (mut client2, _, main1, _, _) = boot_client(addr2).await;
    assert_eq!(main1.reward_levels, vec![1]);
    assert_eq!(main1.month_card_reward_days, 1);
    assert_eq!(main1.daily_task.unwrap().today_converted, 1);
    let group: pb::GetAchieveOneGroupRsp = client2
        .rpc(
            cmd::GET_ACHIEVE_ONE_GROUP_REQ,
            cmd::GET_ACHIEVE_ONE_GROUP_RSP,
            pb::GetAchieveOneGroupReq { group_id: 7001 },
        )
        .await;
    assert!(group.is_reward);
    let row = group.current_group_achieve_info.unwrap();
    assert_eq!(row.rewarded_achieve_id_lst, [88]);
    assert_eq!(row.achieve_lst[0].count, 1);
    assert_eq!(
        row.finish_achieve_lst,
        [pb::FinishAchieveInfo {
            achieve_id: 88,
            finish_time: 1000
        }]
    );

    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    reopened.close().await;
}

#[tokio::test]
async fn batch6_3_inlaid_inscription_replays_on_next_login() {
    let (dir, store, ids) = setup_batch2_3().await;
    let (addr, shutdown, task) = spawn_server(&store, batch2_3_catalog(dir.path())).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let inlaid: pb::WeaponInscriptionInlaidRsp = client
        .rpc(
            cmd::WEAPON_INSCRIPTION_INLAID_REQ,
            cmd::WEAPON_INSCRIPTION_INLAID_RSP,
            pb::WeaponInscriptionInlaidReq {
                weapon_instance_id: ids.weapon_ok,
                inscription_id: 7001,
            },
        )
        .await;
    assert_eq!(inlaid.status, OK);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 1)
        .await
        .unwrap();
    let (addr, shutdown, task) = spawn_server(&reopened, batch2_3_catalog(dir.path())).await;
    let (client, _, _, packs, _) = boot_client(addr).await;
    let mut inscriptions = packs
        .iter()
        .flat_map(|pack| &pack.items)
        .filter_map(|detail| {
            let info = detail.main_item.as_ref()?;
            match info.item.as_ref()? {
                pb::item_info::Item::Inscription(row) => {
                    assert_eq!(info.item_tag, pb::EBagItemTag::Inscription as i32);
                    Some(row)
                }
                _ => None,
            }
        });
    assert_eq!(
        inscriptions.next(),
        Some(&pb::Inscription {
            inscription_id: 7001,
            level: 1,
            weapon_instance_id: ids.weapon_ok,
        })
    );
    assert!(inscriptions.next().is_none());
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn full_restore_login_replays_saved_quest_conditions() {
    let (dir, store, _) = setup_batch2_3().await;
    let mut tx = store.begin().await.unwrap();
    tx.upsert_quest(
        PlayerId(42),
        &QuestRow {
            quest_id: 100_011,
            quest_type: 1,
            status: 3,
            complete_count: 7,
            bonus_times: 2,
            activity_id: 0,
            conditions: vec![lh_application::handlers::progression::QuestConditionRow {
                condition_id: 88,
                progress: 19,
                status: 3,
            }],
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (addr, shutdown, task) = spawn_server(&store, batch2_3_catalog(dir.path())).await;
    let (client, _, main, _, _) = boot_client(addr).await;
    let quest = main
        .quest_detail
        .unwrap()
        .quests
        .into_iter()
        .find(|q| q.quest_id == 100_011)
        .unwrap();
    assert_eq!(
        (quest.status, quest.complete_count, quest.bonus_times),
        (3, 7, 2)
    );
    assert_eq!(
        quest.conditions,
        vec![pb::Condition {
            condition_id: 88,
            progress: 19,
            status: 3
        }]
    );
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn full_restore_shop_info_and_free_claim_use_pool_and_refresh_period() {
    let (dir, store, _) = setup_batch2_3().await;
    let mut tx = store.begin().await.unwrap();
    tx.record_shop_purchase(
        PlayerId(42),
        2,
        &lh_application::handlers::economy_and_inventory::ShopPurchaseRow {
            grid_id: 1,
            buy_times: 1,
            update_time: now_unix() - 86_400,
            ..Default::default()
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (addr, shutdown, task) = spawn_server(&store, batch2_3_catalog(dir.path())).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;
    let info: pb::ShopInfoRsp = client
        .rpc(
            cmd::SHOP_INFO_REQ,
            cmd::SHOP_INFO_RSP,
            pb::ShopInfoReq { shop_id: 2 },
        )
        .await;
    assert_eq!(info.status, OK);
    let grid = &info.grids[0];
    assert_eq!((grid.pool_id, grid.pool_index, grid.buy_times), (11, 7, 0));
    let request = pb::ShopBuyReq {
        shop_id: 2,
        grid_id: 1,
        item_id: 101,
        buy_times: 1,
    };
    let bought: pb::ShopBuyRsp = client
        .rpc(cmd::SHOP_BUY_REQ, cmd::SHOP_BUY_RSP, request)
        .await;
    assert_eq!(bought.status, OK);
    assert_eq!(bought.grids.unwrap().buy_times, 1);
    assert_pack_balance(&client.pack_notice().await, 101, 5025);
    let duplicate: pb::ShopBuyRsp = client
        .rpc(cmd::SHOP_BUY_REQ, cmd::SHOP_BUY_RSP, request)
        .await;
    assert_eq!(duplicate.status, pb::StatusCode::ShopGridBuyNumLimit as i32);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn batch3_character_equipment_fashion_dye_and_appearance_lf02() {
    let (dir, store, ids) = setup_batch2_3().await;
    let catalog = batch2_3_catalog(dir.path());
    let (addr, shutdown, task) = spawn_server(&store, catalog).await;
    let (mut client, _, _, _, _) = boot_client(addr).await;

    // --- 03_character_and_equipment ---
    let player = PlayerId(42);
    let xp_book_balance = store
        .read_test_stackable_balance(player, 190)
        .await
        .unwrap();
    let gold_balance = store
        .read_test_stackable_balance(player, 101)
        .await
        .unwrap();
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.adjust_stackable(player, 101, 1, -gold_balance)
            .await
            .unwrap(),
        Some(0)
    );
    tx.commit().await.unwrap();
    let denied: pb::CharacterLevelUpRsp = client
        .rpc(
            cmd::CHARACTER_LEVEL_UP_REQ,
            cmd::CHARACTER_LEVEL_UP_RSP,
            pb::CharacterLevelUpReq {
                char_id: 101,
                nums: vec![1],
            },
        )
        .await;
    assert_eq!(denied.status, pb::StatusCode::ItemNotEnough as i32);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 190)
            .await
            .unwrap(),
        xp_book_balance
    );
    assert_eq!(
        store
            .read_test_stackable_balance(player, 101)
            .await
            .unwrap(),
        0
    );
    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.adjust_stackable(player, 101, 1, gold_balance)
            .await
            .unwrap(),
        Some(gold_balance)
    );
    tx.commit().await.unwrap();
    // LevelUp -> LevelBreak check (level up to max 20 first or adjust char to 20 to test break), StarUp, SkillUp, TeamUpdate
    let lv_up: pb::CharacterLevelUpRsp = client
        .rpc(
            cmd::CHARACTER_LEVEL_UP_REQ,
            cmd::CHARACTER_LEVEL_UP_RSP,
            pb::CharacterLevelUpReq {
                char_id: 101,
                nums: vec![1],
            },
        )
        .await;
    assert_eq!((lv_up.status, lv_up.char_id), (OK, 101));
    assert!(lv_up.level >= 2);
    assert_eq!(
        store
            .read_test_stackable_balance(player, 190)
            .await
            .unwrap(),
        xp_book_balance - 1
    );
    let gold = store
        .read_test_stackable_balance(PlayerId(42), 101)
        .await
        .unwrap();
    assert!(gold < 5_000);
    assert_pack_balance(&client.pack_notice().await, 101, gold);

    {
        let mut tx = store.begin().await.unwrap();
        tx.update_character_level(PlayerId(42), 101, 20, 0, 20, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let lv_brk: pb::CharacterLevelBreakRsp = client
        .rpc(
            cmd::CHARACTER_LEVEL_BREAK_REQ,
            cmd::CHARACTER_LEVEL_BREAK_RSP,
            pb::CharacterLevelBreakReq { char_id: 101 },
        )
        .await;
    assert_eq!((lv_brk.status, lv_brk.max_level), (OK, 40));
    client.pack_notice().await;

    let star_up: pb::CharacterStarUpRsp = client
        .rpc(
            cmd::CHARACTER_STAR_UP_REQ,
            cmd::CHARACTER_STAR_UP_RSP,
            pb::CharacterStarUpReq { char_id: 101 },
        )
        .await;
    assert_eq!((star_up.status, star_up.star), (OK, 2));
    assert!(star_up.items.is_empty());
    assert!(!client.pack_notice().await.items.is_empty());

    let skill_up: pb::CharacterSkillLevelUpRsp = client
        .rpc(
            cmd::CHARACTER_SKILL_LEVEL_UP_REQ,
            cmd::CHARACTER_SKILL_LEVEL_UP_RSP,
            pb::CharacterSkillLevelUpReq {
                char_id: 101,
                skill_id: 3,
            },
        )
        .await;
    assert_eq!(
        (skill_up.status, skill_up.skill.unwrap().skill_level),
        (OK, 3)
    );
    assert!(skill_up.items.is_empty());
    assert!(!client.pack_notice().await.items.is_empty());

    let team: pb::UpdateTeamRsp = client
        .rpc(
            cmd::UPDATE_TEAM_REQ,
            cmd::UPDATE_TEAM_RSP,
            pb::UpdateTeamReq {
                char1: 101,
                char2: 102,
                char3: 0,
            },
        )
        .await;
    assert_eq!(team.status, OK);

    // D6 Armor wrong-slot rejection vs valid equip + Weapon wrong-system rejection vs valid equip + GET_* queries + GatherWeapon
    let bad_armor: pb::CharacterEquipUpdateRsp = client
        .rpc(
            cmd::CHARACTER_EQUIP_UPDATE_REQ,
            cmd::CHARACTER_EQUIP_UPDATE_RSP,
            pb::CharacterEquipUpdateReq {
                char_id: 101,
                equipment_preset: Some(pb::EquipmentPreset {
                    preset_index: 0,
                    weapon: ids.weapon_ok,
                    armors: vec![pb::ArmorInfo {
                        equip_type: 3,
                        armor_id: ids.armor_slot4,
                    }],
                    posters: Vec::new(),
                }),
            },
        )
        .await;
    assert_eq!(bad_armor.status, pb::StatusCode::BadReq as i32);

    let bad_wep: pb::CharacterEquipUpdateRsp = client
        .rpc(
            cmd::CHARACTER_EQUIP_UPDATE_REQ,
            cmd::CHARACTER_EQUIP_UPDATE_RSP,
            pb::CharacterEquipUpdateReq {
                char_id: 101,
                equipment_preset: Some(pb::EquipmentPreset {
                    preset_index: 0,
                    weapon: ids.weapon_wrong_sys,
                    armors: Vec::new(),
                    posters: Vec::new(),
                }),
            },
        )
        .await;
    assert_eq!(bad_wep.status, pb::StatusCode::Fail as i32);

    let eq_ok: pb::CharacterEquipUpdateRsp = client
        .rpc(
            cmd::CHARACTER_EQUIP_UPDATE_REQ,
            cmd::CHARACTER_EQUIP_UPDATE_RSP,
            pb::CharacterEquipUpdateReq {
                char_id: 101,
                equipment_preset: Some(pb::EquipmentPreset {
                    preset_index: 0,
                    weapon: ids.weapon_ok,
                    armors: vec![pb::ArmorInfo {
                        equip_type: 2,
                        armor_id: ids.armor_slot4,
                    }],
                    posters: vec![pb::PosterInfo {
                        poster_index: 0,
                        poster_id: ids.poster_main,
                    }],
                }),
            },
        )
        .await;
    assert_eq!(eq_ok.status, OK);

    assert_eq!(
        client
            .rpc::<pb::GetWeaponRsp>(
                cmd::GET_WEAPON_REQ,
                cmd::GET_WEAPON_RSP,
                pb::GetWeaponReq {
                    ..Default::default()
                }
            )
            .await
            .status,
        OK
    );
    assert_eq!(
        client
            .rpc::<pb::GetArmorRsp>(
                cmd::GET_ARMOR_REQ,
                cmd::GET_ARMOR_RSP,
                pb::GetArmorReq {
                    ..Default::default()
                }
            )
            .await
            .status,
        OK
    );
    assert_eq!(
        client
            .rpc::<pb::GetPosterRsp>(
                cmd::GET_POSTER_REQ,
                cmd::GET_POSTER_RSP,
                pb::GetPosterReq {
                    ..Default::default()
                }
            )
            .await
            .status,
        OK
    );
    assert_eq!(
        client
            .rpc::<pb::GetAllCharacterEquipRsp>(
                cmd::GET_ALL_CHARACTER_EQUIP_REQ,
                cmd::GET_ALL_CHARACTER_EQUIP_RSP,
                pb::GetAllCharacterEquipReq {}
            )
            .await
            .status,
        OK
    );

    let gw: pb::CharacterGatherWeaponUpdateRsp = client
        .rpc(
            cmd::CHARACTER_GATHER_WEAPON_UPDATE_REQ,
            cmd::CHARACTER_GATHER_WEAPON_UPDATE_RSP,
            pb::CharacterGatherWeaponUpdateReq {
                character_id: 101,
                weapon_id: ids.weapon_ok,
            },
        )
        .await;
    assert_eq!(gw.status, OK);

    // Weapon/Armor strength, Inscription inlaid/remove, Poster star-up & illustration reward
    let w_str: pb::WeaponStrengthRsp = client
        .rpc(
            cmd::WEAPON_STRENGTH_REQ,
            cmd::WEAPON_STRENGTH_RSP,
            pb::WeaponStrengthReq {
                weapon_instance_id: ids.weapon_ok,
            },
        )
        .await;
    assert_eq!((w_str.status, w_str.strength_level), (OK, 4));
    client.pack_notice().await;

    let a_str: pb::ArmorStrengthRsp = client
        .rpc(
            cmd::ARMOR_STRENGTH_REQ,
            cmd::ARMOR_STRENGTH_RSP,
            pb::ArmorStrengthReq {
                armor_instance_id: ids.armor_slot4,
            },
        )
        .await;
    assert_eq!((a_str.status, a_str.strength_level), (OK, 1));
    client.pack_notice().await;

    let insc_in: pb::WeaponInscriptionInlaidRsp = client
        .rpc(
            cmd::WEAPON_INSCRIPTION_INLAID_REQ,
            cmd::WEAPON_INSCRIPTION_INLAID_RSP,
            pb::WeaponInscriptionInlaidReq {
                weapon_instance_id: ids.weapon_ok,
                inscription_id: 7001,
            },
        )
        .await;
    assert_eq!(insc_in.status, OK);
    assert!(insc_in.items.is_empty());
    let insc_rm: pb::WeaponInscriptionRemoveRsp = client
        .rpc(
            cmd::WEAPON_INSCRIPTION_REMOVE_REQ,
            cmd::WEAPON_INSCRIPTION_REMOVE_RSP,
            pb::WeaponInscriptionRemoveReq {
                weapon_instance_id: ids.weapon_ok,
            },
        )
        .await;
    assert_eq!(insc_rm.status, OK);
    client.pack_notice().await;

    let p_star: pb::PosterStarUpRsp = client
        .rpc(
            cmd::POSTER_STAR_UP_REQ,
            cmd::POSTER_STAR_UP_RSP,
            pb::PosterStarUpReq {
                poster_instance_id: ids.poster_main,
                cost_poster_instance_id: vec![ids.poster_fodder],
            },
        )
        .await;
    assert_eq!((p_star.status, p_star.star), (OK, 2));

    let p_illus: pb::PosterIllustrationRewardRsp = client
        .rpc(
            cmd::POSTER_ILLUSTRATION_REWARD_REQ,
            cmd::POSTER_ILLUSTRATION_REWARD_RSP,
            pb::PosterIllustrationRewardReq {
                poster_illustration_id: 54_000_001,
            },
        )
        .await;
    assert_eq!(p_illus.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Character achievement list + free reward + payment unlock + payment reward + badge reward
    {
        let mut tx = store.begin().await.unwrap();
        tx.upsert_achieve(
            PlayerId(42),
            &AchieveRow {
                achieve_id: 88,
                count: 1,
                finished: true,
                finish_time: 1000,
                rewarded: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    let c_ach_l: pb::GetCharacterAchievementListRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_RSP,
            pb::GetCharacterAchievementListReq { character_id: 101 },
        )
        .await;
    assert_eq!(c_ach_l.status, OK);
    let c_ach_free: pb::GetCharacterAchievementAwardRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_RSP,
            pb::GetCharacterAchievementAwardReq {
                character_id: 101,
                reward_index: 1,
            },
        )
        .await;
    assert_eq!(c_ach_free.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);
    let before_payment = store
        .read_test_stackable_balance(player, 102)
        .await
        .unwrap();
    let c_ach_pay: pb::GetCharacterAchievementUnlockPaymentRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_UNLOCK_PAYMENT_RSP,
            pb::GetCharacterAchievementUnlockPaymentReq { character_id: 101 },
        )
        .await;
    assert_ne!(c_ach_pay.status, OK);
    assert!(!c_ach_pay.is_unlock && c_ach_pay.update_item.is_empty());
    assert_eq!(
        store
            .read_test_stackable_balance(player, 102)
            .await
            .unwrap(),
        before_payment
    );
    let c_ach_paid: pb::GetCharacterAchievementAwardRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_AWARD_RSP,
            pb::GetCharacterAchievementAwardReq {
                character_id: 101,
                reward_index: 2,
            },
        )
        .await;
    assert_ne!(c_ach_paid.status, OK);
    let c_ach_badge: pb::GetCharacterAchievementBadgeAwardRsp = client
        .rpc(
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_REQ,
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_RSP,
            pb::GetCharacterAchievementBadgeAwardReq {
                character_id: 101,
                achievement_id: 88,
            },
        )
        .await;
    assert_eq!(c_ach_badge.status, OK);
    assert_eq!(c_ach_badge.achieves[0].achieve_id, 88);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // Switch char 101 to preset 1 so armor_slot4 becomes unequipped; lock weapon_wrong_sys then verify disassemble rejects locked & succeeds on unlocked
    let sw: pb::CharacterEquipPresetSwitchRsp = client
        .rpc(
            cmd::CHARACTER_EQUIP_PRESET_SWITCH_REQ,
            cmd::CHARACTER_EQUIP_PRESET_SWITCH_RSP,
            pb::CharacterEquipPresetSwitchReq {
                char_id: 101,
                preset_index: 1,
            },
        )
        .await;
    assert_eq!(sw.status, OK);
    let lk: pb::LockEquipRsp = client
        .rpc(
            cmd::LOCK_EQUIP_REQ,
            cmd::LOCK_EQUIP_RSP,
            pb::LockEquipReq {
                equip_type: 0,
                instance_id: ids.weapon_wrong_sys,
            },
        )
        .await;
    assert_eq!(lk.status, OK);
    client.pack_notice().await;
    let dis_locked: pb::EquipDisassembleRsp = client
        .rpc(
            cmd::EQUIP_DISASSEMBLE_REQ,
            cmd::EQUIP_DISASSEMBLE_RSP,
            pb::EquipDisassembleReq {
                weapon_ids: vec![ids.weapon_wrong_sys],
                armor_ids: Vec::new(),
            },
        )
        .await;
    assert_eq!(dis_locked.status, pb::StatusCode::Fail as i32);
    let dis_ok: pb::EquipDisassembleRsp = client
        .rpc(
            cmd::EQUIP_DISASSEMBLE_REQ,
            cmd::EQUIP_DISASSEMBLE_RSP,
            pb::EquipDisassembleReq {
                weapon_ids: Vec::new(),
                armor_ids: vec![ids.armor_slot4],
            },
        )
        .await;
    assert_eq!(dis_ok.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    // --- 06_fashion_and_appearance ---
    let sex: pb::ChangePlayerSexRsp = client
        .rpc(
            cmd::CHANGE_PLAYER_SEX_REQ,
            cmd::CHANGE_PLAYER_SEX_RSP,
            pb::ChangePlayerSexReq {
                sex: pb::ESexType::Female as i32,
            },
        )
        .await;
    assert_eq!((sex.status, sex.sex), (OK, pb::ESexType::Female as i32));

    let heads: pb::UnlockHeadListRsp = client
        .rpc(
            cmd::UNLOCK_HEAD_LIST_REQ,
            cmd::UNLOCK_HEAD_LIST_RSP,
            pb::UnlockHeadListReq {},
        )
        .await;
    assert!(heads.heads.contains(&777));

    // Umbrella 4050 zero default on char 102 + unowned umbrella 4050 rejection
    let bad_umb: pb::UpdateCharacterAppearanceRsp = client
        .rpc(
            cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
            cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
            pb::UpdateCharacterAppearanceReq {
                char_id: 102,
                appearance: Some(pb::CharacterAppearance {
                    umbrella_id: 4050,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(bad_umb.status, pb::StatusCode::BadReq as i32);

    // Owned umbrella 12 + badge 11 -> single-field delta echo + LF-02 CLEAR_APPEARANCE_SLOT clear
    let set_umb: pb::UpdateCharacterAppearanceRsp = client
        .rpc(
            cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
            cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
            pb::UpdateCharacterAppearanceReq {
                char_id: 102,
                appearance: Some(pb::CharacterAppearance {
                    umbrella_id: 12,
                    badge: 11,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(set_umb.status, OK);
    let clr_umb: pb::UpdateCharacterAppearanceRsp = client
        .rpc(
            cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
            cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
            pb::UpdateCharacterAppearanceReq {
                char_id: 102,
                appearance: Some(pb::CharacterAppearance {
                    umbrella_id: CLEAR_APPEARANCE_SLOT,
                    ..Default::default()
                }),
            },
        )
        .await;
    assert_eq!(
        (clr_umb.status, clr_umb.appearance.unwrap().umbrella_id),
        (OK, 0)
    );

    // Player appearance (pendant 9001, avatar_frame 9002)
    let p_app: pb::UpdatePlayerAppearanceRsp = client
        .rpc(
            cmd::UPDATE_PLAYER_APPEARANCE_REQ,
            cmd::UPDATE_PLAYER_APPEARANCE_RSP,
            pb::UpdatePlayerAppearanceReq {
                appearance: Some(pb::PlayerAppearance {
                    avatar_frame: 9002,
                    pendant: 9001,
                }),
            },
        )
        .await;
    assert_eq!(p_app.status, OK);
    assert_eq!(p_app.appearance.unwrap().pendant, 9001);
    assert!(
        client.pack_notice().await.items.iter().any(|item| item
            .main_item
            .as_ref()
            .unwrap()
            .item_id
            == 9001)
    );

    // Random color + Dye pipeline: unowned reject -> unlock index 1 -> select colorant 401 -> 10 rolls (pity reset at 10, 5x DyeStuff each)
    let rand_col: pb::OutfitRandomColorRsp = client
        .rpc(
            cmd::OUTFIT_RANDOM_COLOR_REQ,
            cmd::OUTFIT_RANDOM_COLOR_RSP,
            pb::OutfitRandomColorReq {
                outfit_id: 8001,
                uvy: 0.5,
            },
        )
        .await;
    assert!(rand_col.status == OK && rand_col.pos_color.is_some());

    let unowned_dye: pb::OutfitDyeUnlockIndexRsp = client
        .rpc(
            cmd::OUTFIT_DYE_UNLOCK_INDEX_REQ,
            cmd::OUTFIT_DYE_UNLOCK_INDEX_RSP,
            pb::OutfitDyeUnlockIndexReq {
                outfit_id: 8002,
                index: 1,
            },
        )
        .await;
    assert_eq!(unowned_dye.status, pb::StatusCode::Fail as i32);

    let unlock_idx: pb::OutfitDyeUnlockIndexRsp = client
        .rpc(
            cmd::OUTFIT_DYE_UNLOCK_INDEX_REQ,
            cmd::OUTFIT_DYE_UNLOCK_INDEX_RSP,
            pb::OutfitDyeUnlockIndexReq {
                outfit_id: 8001,
                index: 1,
            },
        )
        .await;
    assert_eq!(unlock_idx.status, OK);
    assert_eq!(client.next().await.msg_id(), cmd::PACK_NOTICE);

    let sel_col: pb::OutfitColorantSelectRsp = client
        .rpc(
            cmd::OUTFIT_COLORANT_SELECT_REQ,
            cmd::OUTFIT_COLORANT_SELECT_RSP,
            pb::OutfitColorantSelectReq {
                outfit_id: 8001,
                colorant_item_id: 401,
            },
        )
        .await;
    assert_eq!(sel_col.status, OK);
    let swirl = sel_col.param.unwrap();
    assert_eq!(swirl.params.len(), 64);
    assert!((1..=4).contains(&swirl.picture_id));

    for step in 1..=10_u32 {
        let dye_rsp: pb::OutfitDyeRsp = client
            .rpc(
                cmd::OUTFIT_DYE_REQ,
                cmd::OUTFIT_DYE_RSP,
                pb::OutfitDyeReq {
                    outfit_id: 8001,
                    pos: 1,
                    uvy: step as f32 * 0.1,
                    scheme_index: 1,
                    specify_color: None,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(dye_rsp.status, OK);
        assert_pack_balance(&client.pack_notice().await, 401, 60 - 5 * i64::from(step));
        let expected_pity = if step == 10 { 0 } else { step };
        assert_eq!(dye_rsp.total_guarantee_dye_num, expected_pity);
    }

    // Relogin before saving -> MainData hydrates progress, equipment and unsaved dye.
    let snapshot = store.snapshot(player).await.unwrap();
    let saved_character = snapshot
        .characters
        .iter()
        .find(|c| c.character_id == 101)
        .unwrap();
    let saved_level = (
        saved_character.level,
        saved_character.exp,
        saved_character.max_level,
    );
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;

    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let catalog2 = batch2_3_catalog(dir.path());
    let (addr2, shutdown2, task2) = spawn_server(&reopened, catalog2).await;
    let (mut client2, _, main1, _, _) = boot_client(addr2).await;
    let c101 = main1
        .characters
        .iter()
        .find(|c| c.character_id == 101)
        .unwrap();
    assert_eq!((c101.level, c101.exp, c101.max_level), saved_level);
    assert_eq!(c101.in_use_equipment_preset_index, 1);
    let active = c101
        .equipment_presets
        .iter()
        .find(|preset| preset.preset_index == 1)
        .unwrap();
    assert_eq!(active.weapon, 0);
    assert!(active.armors.is_empty() && active.posters.is_empty());
    assert_eq!(
        reopened
            .read_test_stackable_balance(player, 190)
            .await
            .unwrap(),
        xp_book_balance - 1
    );
    let unsaved = main1
        .un_save_outfit_dye_scheme
        .expect("unsaved dye must survive relogin");
    assert_eq!(
        (unsaved.outfit_id, unsaved.scheme_index, unsaved.pos),
        (8001, 1, 1)
    );
    assert_eq!(
        main1.appearance,
        Some(pb::PlayerAppearance {
            avatar_frame: 9002,
            pendant: 9001
        })
    );
    let c102 = main1
        .characters
        .iter()
        .find(|c| c.character_id == 102)
        .unwrap();
    let c102_app = c102.character_appearance.as_ref().unwrap();
    assert_eq!((c102_app.badge, c102_app.umbrella_id), (11, 0));

    // Save dye scheme -> clears unsaved & returns saved Outfit item detail
    let saved: pb::OutFitDyeSaveRsp = client2
        .rpc(
            cmd::OUT_FIT_DYE_SAVE_REQ,
            cmd::OUT_FIT_DYE_SAVE_RSP,
            pb::OutFitDyeSaveReq {
                outfit_id: 8001,
                scheme_index: 1,
                pos: 1,
                is_save_dye_result: true,
            },
        )
        .await;
    assert_eq!(saved.status, OK);
    assert!(!saved.items.is_empty());
    assert_eq!(client2.next().await.msg_id(), cmd::PACK_NOTICE);

    // Confirm DyeStuff balance is 10; 2 more rolls take it to 0, then 3rd fails cleanly!
    let rem_dye = reopened
        .inventory(PlayerId(42))
        .await
        .unwrap()
        .stackables
        .into_iter()
        .find(|s| s.item_id == 401)
        .map_or(0, |s| s.count);
    assert_eq!(rem_dye, 10);

    // Save again is rejected until a new roll creates an unsaved result; first relogin after save to verify un_save cleared & PackNotice holds saved Outfit
    drop(client2);
    shutdown2.cancel();
    task2.await.unwrap();
    reopened.close().await;

    let reopened3 = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let catalog3 = batch2_3_catalog(dir.path());
    let (addr3, shutdown3, task3) = spawn_server(&reopened3, catalog3).await;
    let (mut client3, _, main2, packs2, _) = boot_client(addr3).await;
    assert!(main2.un_save_outfit_dye_scheme.is_none());
    let has_saved_outfit = packs2.iter().flat_map(|p| &p.items).any(|item| {
        matches!(
            item.main_item.as_ref().and_then(|m| m.item.as_ref()),
            Some(pb::item_info::Item::Outfit(o)) if o.outfit_id == 8001 && !o.dye_schemes.is_empty()
        )
    });
    assert!(has_saved_outfit);

    for balance in [5, 0] {
        let r: pb::OutfitDyeRsp = client3
            .rpc(
                cmd::OUTFIT_DYE_REQ,
                cmd::OUTFIT_DYE_RSP,
                pb::OutfitDyeReq {
                    outfit_id: 8001,
                    pos: 2,
                    uvy: 0.25,
                    scheme_index: 1,
                    specify_color: None,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(r.status, OK);
        assert_pack_balance(&client3.pack_notice().await, 401, balance);
    }
    let no_dye: pb::OutfitDyeRsp = client3
        .rpc(
            cmd::OUTFIT_DYE_REQ,
            cmd::OUTFIT_DYE_RSP,
            pb::OutfitDyeReq {
                outfit_id: 8001,
                pos: 2,
                uvy: 0.75,
                scheme_index: 1,
                specify_color: None,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(no_dye.status, pb::StatusCode::ItemNotEnough as i32);

    drop(client3);
    shutdown3.cancel();
    task3.await.unwrap();
    reopened3.close().await;
}
