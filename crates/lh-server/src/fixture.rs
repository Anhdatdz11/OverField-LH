use anyhow::Result;
use lh_catalog::{MANIFEST, sha256};
use lh_net::chunk_pack_items;
use lh_proto::{commands as cmd, pb};
use lh_types::MsgId;
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path};

pub const SEED: u64 = 0x4F46_4C48_0000_0001;
pub const CHARACTERS: u32 = 27;
pub const PRESETS: u32 = 81;
pub const STACKS: u32 = 4_396;
pub const GEAR: u32 = 4_096;
pub const FURNITURE: u32 = 29;
pub const FURNITURE_ITEM: u32 = 60_010;
pub const SESSION_TOKEN: &str = "m0-synthetic-only";
pub const OK: i32 = pb::StatusCode::Ok as i32;

/// Counter allocation for ordinary synthetic boot and benchmark traffic.
/// The native-sequence fixture uses explicit tuples instead.
#[derive(Default)]
pub struct RequestCounters {
    pub packet_id: u32,
    key_sequence: u32,
}

impl RequestCounters {
    pub fn next(&mut self, message: MsgId) -> (u32, u32) {
        match message {
            cmd::VERIFY_LOGIN_TOKEN_REQ => (0, 0),
            cmd::PLAYER_LOGIN_REQ | cmd::PLAYER_MAIN_DATA_REQ => {
                self.packet_id = 2;
                self.key_sequence = 1;
                (2, 0)
            }
            cmd::PLAYER_PING_REQ => (self.packet_id, 0),
            cmd::PLAYER_SCENE_RECORD_REQ | cmd::SET_ARCHIVE_INFO_REQ | cmd::PLAYER_OFFLINE_REQ => {
                self.packet_id += 1;
                (self.packet_id, 0)
            }
            _ => {
                self.packet_id += 1;
                self.key_sequence += 1;
                (self.packet_id, self.key_sequence)
            }
        }
    }
}

pub struct FixtureRandom(pub u64);

impl lh_types::UidRandom for FixtureRandom {
    fn next_u32(&mut self) -> Result<u32, lh_types::UidAllocationError> {
        Ok(self.next())
    }
}

impl FixtureRandom {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d049bb133111eb);
        (mixed ^ (mixed >> 31)) as u32
    }
}

pub fn write_catalog(root: &Path) -> Result<String> {
    write_catalog_impl(root, &[100_000_032], false)
}

#[cfg(test)]
pub fn write_catalog_with_unlocks(root: &Path, unlock_ids: &[u32]) -> Result<String> {
    write_catalog_impl(root, unlock_ids, true)
}

fn write_catalog_impl(root: &Path, unlock_ids: &[u32], enriched: bool) -> Result<String> {
    fs::create_dir_all(root.join("data"))?;
    let mut files = BTreeMap::new();
    let mut add = |name: &str, value: serde_json::Value| -> Result<()> {
        let bytes = serde_json::to_vec(&value)?;
        fs::write(root.join(name), &bytes)?;
        files.insert(
            name.to_owned(),
            json!({ "bytes": bytes.len(), "sha256": sha256(&bytes) }),
        );
        Ok(())
    };
    let levels: Vec<_> = (1..=6)
        .map(|id| {
            let mut row = json!({"i_d":id,"level":id-1,"monster_level":id*10});
            if enriched && id == 2 {
                row["world_level_info"] = json!([{"achieve_i_d":88}]);
            }
            row
        })
        .collect();
    add("data/Level.json", json!({"world_level":{"datas":levels}}))?;
    let mut scenes = vec![json!({"i_d":9999,"scene_name":"Synthetic garden"})];
    if enriched {
        scenes
            .extend((1..=5).map(
                |id| json!({"i_d":id,"scene_name":"Synthetic open world","new_scene_type":1}),
            ));
        add(
            "data/ScenesConfigAsset.json",
            json!({"Scenes": (1..=5).map(|id| json!({"ID": id})).collect::<Vec<_>>() }),
        )?;
        add(
            "data/HomeItem.json",
            json!({"home_item":{"datas":[{"i_d":31000,"item_i_d":31000,"home_item_point_num":1,"new_home_item_type":1}]}}),
        )?;
        add(
            "data/TeleportKey.json",
            json!({"teleport_key":{"datas":[{"i_d":700,"teleport_key_item":[{"need_unlock_scene_i_d":1}]}]}}),
        )?;
    }
    add("data/Scene.json", json!({"scene":{"datas":scenes}}))?;
    add(
        "data/GlobalConfig.json",
        json!({"config":{"datas":[{"key":"Init_Character_IDs","values":["101001"]}]}}),
    )?;
    add(
        "data/Character.json",
        json!({"character":{"datas":[{"i_d":101001,"hair_i_d":4011012,
            "cloth_i_d":4011013,"spell_i_ds":[1010700,1010715],"default_weapon_i_d":if enriched {813} else {0}}]}}),
    )?;
    let mut ids = unlock_ids.to_vec();
    if enriched && !ids.contains(&100_000_022) {
        ids.push(100_000_022);
    }
    let unlocks: Vec<_> = ids
        .iter()
        .map(|&id| json!({"i_d":id,"item_i_d":id,"new_unlock_function_type":if id == 100_000_022 {23} else {0}}))
        .collect();
    add(
        "data/PlayerUnlock.json",
        json!({"player_unlock":{"datas":unlocks}}),
    )?;
    if enriched {
        let posters: Vec<_> = (54_000_000..54_000_192)
            .map(|id| json!({"i_d":id,"item_i_d":id,"illustration_i_d":id}))
            .collect();
        add(
            "data/Poster.json",
            json!({"poster":{"datas":posters},"poster_illustration":{"datas":posters}}),
        )?;
        add(
            "data/Armor.json",
            json!({"armor":{"datas":[{"i_d":679,"new_equip_type":3},{"i_d":680},{"i_d":681,"new_equip_type":4}]}}),
        )?;
        let mut weapons: Vec<_> = [7, 5, 8, 6, 4, 18, 21, 22]
            .into_iter()
            .zip(813..)
            .map(|(kind, id)| json!({"i_d":id,"new_weapon_type":kind,"weapon_property_i_d":1}))
            .collect();
        weapons.push(json!({"i_d":678,"new_weapon_type":7,"weapon_property_i_d":1}));
        add(
            "data/Weapon.json",
            json!({"weapon":{"datas":weapons},"weapon_property":{"datas":[
                {"i_d":1,"weapon_property_group_info":[{"min_attack":10}]}
            ]}}),
        )?;
        let tags: Vec<_> = [(11, 25), (12, 31), (201, 25), (124, 9), (31_000, 34)]
            .into_iter()
            .chain(
                ids.iter()
                    .copied()
                    .map(|id| (id, if id == 101_000_004 { 9 } else { 22 })),
            )
            .map(|(id, tag)| json!({"i_d":id,"new_bag_item_tag":tag}))
            .collect();
        add("data/Item.json", json!({"item":{"datas":tags}}))?;
        add(
            "data/Ability.json",
            json!({"ability":{"datas":[{"i_d":1,"level_info":[{"level":2}]}]}}),
        )?;
        add(
            "data/AchieveQuest.json",
            json!({"achieve_quest":{"datas":[{"i_d":11,"achieve_group_i_d":7001}]},
            "achieve_quest_group":{"datas":[{"i_d":7001,"achieve_quest_group_info":[{"achieve_condition_i_d":88}]}]}}),
        )?;
        add(
            "data/Achieve.json",
            json!({"achieve":{"datas":[{"i_d":88}]}}),
        )?;
        add(
            "data/MoonStone.json",
            json!({"stone_area_data":{"datas":[{"scene_i_d":1,"unlock_i_d":2,"reward_quest_i_d":3}]},
            "stone_unlock_data":{"datas":[{"i_d":2,"stone_unlock_data_group_info":[{"box_i_d":11}]}]},
            "stone_reward_quest_data":{"datas":[{"i_d":3,"stone_reward_quest_data_group_info":[{"achieve_condition_i_d":22}]}]}}),
        )?;
        add(
            "data/ArchaeologyAchieve.json",
            json!({"archaeology_achieve":{"datas":[{"items":[{"achieve_i_d":55}]}]}}),
        )?;
        for (file, table, id) in [
            ("Book", "book", 1),
            ("Treasure", "treasure", 2),
            ("Utensil", "utensil", 3),
            ("Shovel", "shovel", 4),
            ("Cooking", "cook_spell", 1),
            ("Fishing", "fishing_spell", 2),
            ("Make", "make_spell", 3),
            ("Handicraft", "handicraft_spell", 4),
            ("Spin", "spin_spell", 5),
            ("LifeGather", "life_gather_spell", 6),
        ] {
            add(
                &format!("data/{file}.json"),
                json!({(table):{"datas":[{"i_d":id}]}}),
            )?;
        }
        add(
            "data/Manual.json",
            json!({"manual":{"datas":[{"manual_items":[{"flag_i_d":7},{"flag_i_d":8},{"flag_i_d":9}]}]}}),
        )?;
        add(
            "data/Explore.json",
            json!({"explore_area":{"datas":[{"i_d":61}]},"explore_activity":{"datas":[{"i_d":62}]}}),
        )?;
    }
    if !enriched {
        add(
            "data/HomeItem.json",
            json!({"home_item":{"datas":[{"i_d":FURNITURE_ITEM,"home_item_point_num":1}]}}),
        )?;
        add(
            "data/Item.json",
            json!({"item":{"datas":[{"i_d":FURNITURE_ITEM,"new_bag_item_tag":34}]}}),
        )?;
    }
    let mut rng = FixtureRandom(SEED);
    for file in 0..115 {
        let rows: Vec<_> = (0..96).map(|row| json!({
            "i_d": 200_000 + file * 1000 + row, "value":rng.next(),
            "text":"Synthetic benchmark catalog row", "refs":[rng.next()%1000,rng.next()%1000]
        })).collect();
        add(
            &format!("data/Synthetic{file:03}.json"),
            json!({"catalog":{"datas":rows}}),
        )?;
    }
    let manifest = serde_json::to_vec(&json!({"format":"overfield-derived-gamedata/v3",
        "profile":"m0_synthetic","file_count":files.len(),"files":files}))?;
    fs::write(root.join(MANIFEST), &manifest)?;
    Ok(sha256(&manifest))
}

pub fn main_data(player: u32, name: String, label: u32, sign: String) -> pb::PlayerMainDataRsp {
    let mut random = FixtureRandom(SEED ^ u64::from(player));
    pb::PlayerMainDataRsp {
        status: OK,
        player_id: player,
        player_name: name,
        sign,
        level: 60,
        world_level: 5,
        scene_id: 9999,
        channel_id: label,
        channel_label: label,
        team: Some(pb::Team::default()),
        questionnaire_info: Some(pb::PlayerQuestionnaireInfo::default()),
        characters: (1..=CHARACTERS)
            .map(|id| pb::Character {
                character_id: 40_000 + id,
                level: 1 + random.next() % 89,
                max_level: 90,
                exp: random.next() % 9000,
                star: 4,
                outfit_presets: (0..PRESETS / CHARACTERS)
                    .map(|preset_index| {
                        let visibility = lh_domain::OutfitVisibility::default();
                        pb::OutfitPreset {
                            preset_index,
                            hat: 10_000 + random.next() % 30_000,
                            hair: 10_000 + random.next() % 30_000,
                            clothes: 10_000 + random.next() % 30_000,
                            ornament: 10_000 + random.next() % 30_000,
                            outfit_hide_info: Some(pb::OutfitHideInfo {
                                hide_orn: visibility.hide_orn,
                                hide_braid: visibility.hide_braid,
                            }),
                            pend_left_hand: random.next() % 200,
                            ..Default::default()
                        }
                    })
                    .collect(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

pub fn inventory() -> Result<Vec<pb::PackNotice>> {
    use pb::item_info::Item;
    let mut rng = FixtureRandom(SEED);
    let gear = (1..=GEAR)
        .map(|id| {
            let item_id = 40_000 + rng.next() % 700;
            pb::ItemInfo {
                item_id,
                item: Some(Item::Weapon(pb::WeaponInstance {
                    weapon_id: item_id,
                    instance_id: id,
                    level: 1 + rng.next() % 90,
                    attack: rng.next() % 900,
                    is_lock: id % 10 == 0,
                    ..Default::default()
                })),
                ..Default::default()
            }
        })
        .collect::<Vec<_>>();
    let stacks = (1..=STACKS).map(|id| {
        let item_id = 80_000 + id;
        pb::ItemInfo {
            item_id,
            item: Some(Item::BaseItem(pb::BaseItem {
                item_id,
                num: i64::from(rng.next() % 100_000),
            })),
            ..Default::default()
        }
    });
    let items = gear.into_iter().chain(stacks).map(|item| pb::ItemDetail {
        main_item: Some(item),
        ..Default::default()
    });
    Ok(chunk_pack_items(items, OK)?)
}
#[cfg(test)]
pub fn synthetic_canonical(
    characters: u32,
    presets: u32,
    gear: u32,
    stacks: u32,
    furniture: u32,
) -> Vec<u8> {
    use serde_json::json;
    let roster = (101..101 + characters)
        .map(|id| {
            json!({
                "character_id": id, "level": 5, "max_level": 8, "star_rank": 2,
                "skills": [{"skill_id": 3, "level": 2}],
                "appearance": {"badge": 201, "shovel_instance_id": 900}
            })
        })
        .collect::<Vec<_>>();
    let outfits = (101..101 + characters)
        .flat_map(|id| {
            (0..presets).map(move |index| json!({
        "character_id": id, "preset_index": index, "hat": 200 + index, "pend_top": 600,
        "pend_top_dye": 2, "hide_flags": {"hide_orn": index == 1, "hide_braid": index == 2}
    }))
        })
        .collect::<Vec<_>>();
    let equipment = (101..101 + characters)
        .flat_map(|id| {
            (0..presets).map(move |index| {
                json!({
                    "character_id": id, "preset_index": index, "weapon_instance_id": 1001,
                    "armor_instance_ids": [1002], "poster_instance_ids": []
                })
            })
        })
        .collect::<Vec<_>>();
    let gear = (1001..1001 + gear)
        .map(|id| {
            json!({
                "instance_id": id, "gear_category": if id == 1002 {"armor"} else {"weapon"},
                "config_id": if id == 1002 {679} else {678},
                "level": 15, "rank": 2, "locked": true, "equipped_character_id": 101,
                "main_stats": {"attack": 111}, "sub_stats": [{"stat": "synthetic", "value": 22}]
            })
        })
        .collect::<Vec<_>>();
    let stacks = (31000..31000 + stacks)
        .map(|id| json!({ "item_id": id, "bag_tab": 1, "count": 100 }))
        .collect::<Vec<_>>();
    let furniture = (1..=furniture).map(|id| json!({
        "furniture_instance_id": id, "furniture_item_id": 31000,
        "pos_x": 0.5, "pos_y": 2, "pos_z": 3, "rot_x": 0, "rot_y": 1.5, "rot_z": 0, "layer_num": 2
    })).collect::<Vec<_>>();
    serde_json::to_vec(&json!({
        "schema_version": "overfield-personal-state/v1",
        "profile": {
            "player_id": {"value": 42}, "player_label": {"value": "8150155"},
            "player_name": {"value": "AnhDat"}, "world_level": {"value": 5},
            "birthday_redacted": true, "level": {"value": 20}, "unlock_function_ids": [0, 5, 1001, 100000032]
        },
        "characters": {"roster": roster},
        "appearances_and_outfits": {"character_presets": outfits, "owned_fashion_ids": [12], "unlocked_head_ids": [11]},
        "equipment_and_loadouts": {"character_equipment_presets": equipment, "instanced_gear": gear},
        "inventory_and_currencies": {"currencies": [], "stackable_items": stacks},
        "teams_and_abilities": {"teams": [{"team_index": 0, "is_active": true, "character_ids": [101]}],
            "ability_nodes": [{"node_id": 1, "level": 2}], "bless_nodes": [{"def_id": 3, "level": 0, "unlocked": true}]},
        "pets": {"owned_pets": [], "active_pet_instance_id": null},
        "garden": {"owner_scope": "operator_own_garden_only", "garden_name": "Synthetic Garden",
            "like_num": 3, "access_num": 8, "furniture_num": furniture.len(), "furniture_limit_num": 50000,
            "placed_furniture": furniture },
        "quests_and_story": {"synthetic": [false, "preserved", 15]}
    })).unwrap()
}
