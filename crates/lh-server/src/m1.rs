mod inventory;
#[cfg(test)]
pub(crate) mod pack_measurement;
pub use inventory::pack_inventory;

pub use lh_application::character_projection::{
    appearance_to_wire, dye_scheme_to_wire, outfit_to_wire,
};
use lh_application::character_projection::{
    project_character, project_scene_character, scene_outfit,
};
use lh_application::handlers::progression::quest_wire;
use lh_application::state::{
    Character, FashionDyeSchemes, Garden, Gear, Inventory, MainDataExtras, Player, Snapshot,
    Stackable,
};
use lh_catalog::Catalog;
use lh_domain::{Appearance, GardenChannel, Outfit, OutfitVisibility, Placement};
use lh_proto::pb;
use lh_types::WorldLevelWire;
use std::collections::{BTreeMap, BTreeSet};

use crate::fixture::OK;

pub const SERVER_TIME_ZONE: u32 = 28_800;

fn channel_with_limit(player: &Player, max_public: u32) -> anyhow::Result<(u32, u32)> {
    if player.scene == GardenChannel::SCENE.0 {
        if player.channel_id != 0 && player.channel_id <= max_public {
            let label = if player.channel_label != 0 {
                player.channel_label
            } else {
                player.channel_id
            };
            return Ok((player.channel_id, label));
        }
        let channel = GardenChannel::new(player.label)?.owner().0;
        Ok((channel, channel))
    } else if player.channel_id == 0 {
        Ok((player.scene, player.scene))
    } else {
        let label = if player.channel_label != 0 {
            player.channel_label
        } else {
            player.channel_id
        };
        Ok((player.channel_id, label))
    }
}

pub fn channel(player: &Player, catalog: &Catalog) -> anyhow::Result<(u32, u32)> {
    let max_public = catalog
        .global_config_u32("MaxPublicChannelId")
        .unwrap_or(GardenChannel::PUBLIC_MAX)
        .max(GardenChannel::PUBLIC_MAX);
    channel_with_limit(player, max_public)
}

pub fn unlock_ids(
    catalog: &Catalog,
    saved: impl IntoIterator<Item = u32>,
    stackables: &[Stackable],
) -> Vec<u32> {
    saved
        .into_iter()
        .chain(
            stackables
                .iter()
                .filter(|item| item.count > 0 && catalog.is_unlock_token(item.item_id))
                .map(|item| item.item_id),
        )
        .filter(|&id| catalog.is_unlock_id(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

pub(crate) fn seeded_play_access(
    catalog: &Catalog,
    player: &mut pb::PlayerMainDataRsp,
) -> pb::QuestNotice {
    // The CN client's named Cooking unlock is the Life entry point in this catalog.
    player.unlock_functions.extend(
        catalog
            .player_unlocks()
            .iter()
            .filter(|entry| entry.new_unlock_function_type == 12 && catalog.is_unlock_id(entry.id))
            .map(|entry| entry.id),
    );
    player.unlock_functions.sort_unstable();
    player.unlock_functions.dedup();

    pb::QuestNotice {
        status: OK,
        quests: lh_application::starter::access_quests(catalog)
            .into_iter()
            .map(|quest| lh_application::handlers::progression::quest_wire(&quest))
            .collect(),
        ..Default::default()
    }
}

pub fn main_data(
    snapshot: Snapshot,
    catalog: &Catalog,
    inventory: &Inventory,
    extras: &MainDataExtras,
) -> anyhow::Result<pb::PlayerMainDataRsp> {
    let (channel_id, channel_label) = channel(&snapshot.player, catalog)?;
    let owned_gear = inventory
        .gear
        .iter()
        .map(|item| (item.instance_id, item))
        .collect();
    let p = snapshot.player;
    let team = snapshot
        .active_team
        .map(|team| {
            let mut ids = team.character_ids.into_iter();
            pb::Team {
                char1: ids.next().unwrap_or_default(),
                char2: ids.next().unwrap_or_default(),
                char3: ids.next().unwrap_or_default(),
            }
        })
        .unwrap_or_default();
    let rewarded: BTreeSet<_> = extras.rewarded_stories.iter().copied().collect();
    let chapters: Vec<_> = catalog
        .rows("Story", "story_chapter")
        .iter()
        .filter_map(|row| {
            let chapter_id = u32::try_from(row["i_d"].as_u64()?).ok()?;
            let rewarded_story_ids: Vec<_> = row["story_list"]
                .as_array()?
                .iter()
                .filter_map(|id| u32::try_from(id.as_u64()?).ok())
                .filter(|id| rewarded.contains(id))
                .collect();
            (!rewarded_story_ids.is_empty()).then_some(pb::Chapter {
                chapter_id,
                rewarded_story_ids,
            })
        })
        .collect();
    anyhow::ensure!(
        chapters
            .iter()
            .map(|chapter| chapter.rewarded_story_ids.len())
            .sum::<usize>()
            == rewarded.len(),
        "saved rewarded story missing from the catalog chapter mapping"
    );
    let quest_detail =
        (!extras.quests.is_empty() || !chapters.is_empty()).then(|| pb::QuestDetail {
            quests: extras.quests.iter().map(quest_wire).collect(),
            chapters,
            ..Default::default()
        });
    let mut placed_items = BTreeMap::new();
    for placement in snapshot.garden.iter().flat_map(|garden| &garden.furniture) {
        *placed_items.entry(placement.item().0).or_insert(0_i64) += 1;
    }
    let is_lh_primary =
        extras.onboarding_origin.as_deref() == Some(lh_application::onboarding::ORIGIN_NEW_DAY0);
    let unlock_functions = if is_lh_primary {
        unlock_ids(catalog, snapshot.unlock_function_ids, &[])
    } else {
        unlock_ids(catalog, snapshot.unlock_function_ids, &inventory.stackables)
    };
    Ok(pb::PlayerMainDataRsp {
        status: OK,
        player_id: p.id.0,
        player_name: p.name,
        level: p.level,
        exp: p.exp,
        head: p.head_id,
        sign: p.sign,
        phone_background: p.phone_background_id,
        phone_case: p.phone_case_id,
        world_level: u32::from(WorldLevelWire::from(p.world.current).get()),
        create_time: p.create_time_epoch,
        characters: snapshot
            .characters
            .into_iter()
            .map(|c| character(c, catalog, &owned_gear, extras))
            .collect::<Result<_, _>>()?,
        team: Some(team),
        questionnaire_info: Some(pb::PlayerQuestionnaireInfo::default()),
        scene_id: p.scene,
        channel_id,
        channel_label,
        quest_detail,
        furniture_item_info: placed_items
            .into_iter()
            .map(|(item_id, num)| pb::BaseItem { item_id, num })
            .collect(),
        sex: i32::from(p.sex),
        player_label: p.label.0,
        birthday: p.birthday,
        is_hide_birthday: p.is_hide_birthday,
        account_type: i32::from_ne_bytes(p.account_type.to_ne_bytes()),
        unlock_functions,
        hide_value: p.hide_value.bits(),
        player_time_offset: 0,
        garden_likes_num: snapshot.garden.as_ref().map_or(0, |garden| {
            u32::try_from(garden.like_num).unwrap_or(u32::MAX)
        }),
        reward_levels: extras.reward_levels.clone(),
        un_save_outfit_dye_scheme: extras
            .unsaved_dye
            .as_ref()
            .map(|u| pb::UnSaveOutfitDyeScheme {
                outfit_id: u.outfit_id,
                color: Some(pb::PosColor {
                    pos: u.color.pos,
                    red: u.color.red,
                    green: u.color.green,
                    blue: u.color.blue,
                }),
                scheme_index: u.scheme_index,
                pos: u.color.pos,
                dye_item_id: u.dye_item_id,
            }),
        month_card_over_due_time: extras.month_card_overdue_time,
        month_card_reward_days: extras.month_card_reward_days,
        total_guarantee_dye_num: extras.total_guarantee_dye_num,
        daily_task: extras.daily_task.as_ref().map(|dt| pb::PlayerDailyTask {
            tasks: dt.tasks.clone(),
            today_converted: dt.today_converted,
            exchange_times_left: dt.exchange_times_left,
        }),
        appearance: Some(pb::PlayerAppearance {
            avatar_frame: extras.avatar_frame,
            pendant: extras.pendant,
        }),
        placed_characters: extras.placed_characters.clone(),
        pet_instance_id: extras.active_pet_instance_id,
        ..Default::default()
    })
}

/// Construct the required scene subtree from the target owner's state.
pub fn enter_scene(
    snapshot: &Snapshot,
    schemes: &FashionDyeSchemes,
    active_pet: Option<&(u32, String)>,
) -> anyhow::Result<pb::SceneData> {
    let p = &snapshot.player;
    let (channel_id, channel_label) = channel_with_limit(p, GardenChannel::PUBLIC_MAX)?;
    let scene_garden_data =
        if p.scene == GardenChannel::SCENE.0 && channel_id >= GardenChannel::GARDEN_MIN {
            Some(
                snapshot
                    .garden
                    .as_ref()
                    .map(scene_garden)
                    .transpose()?
                    .unwrap_or_default(),
            )
        } else {
            None
        };
    Ok(pb::SceneData {
        scene_id: p.scene,
        channel_id,
        channel_label,
        scene_garden_data,
        players: scene_player(snapshot, schemes, active_pet)
            .into_iter()
            .collect(),
        ..Default::default()
    })
}

pub fn enrich_dungeon_team(
    team: &mut pb::SceneTeam,
    snapshot: &Snapshot,
    inventory: &Inventory,
    schemes: &FashionDyeSchemes,
) {
    let gear_by_id: BTreeMap<u32, &Gear> = inventory
        .gear
        .iter()
        .map(|item| (item.instance_id, item))
        .collect();
    for slot in [&mut team.char1, &mut team.char2, &mut team.char3] {
        let Some(sc) = slot.as_mut() else {
            continue;
        };
        let Some(c) = snapshot
            .characters
            .iter()
            .find(|entry| entry.character_id == sc.char_id)
        else {
            continue;
        };
        let pos = sc.pos;
        let rot = sc.rot;
        let mut hydrated = project_scene_character(c, &gear_by_id, schemes);
        hydrated.pos = pos;
        hydrated.rot = rot;
        hydrated.is_dead = sc.is_dead;
        *sc = hydrated;
    }
}

/// The inventory owns the colors. Only presets referencing the saved plan need
/// a character refresh. Preserve pose, team ordering and transient scene state.
pub fn refresh_dyed_outfit(
    snapshot: Snapshot,
    inventory: &Inventory,
    extras: &MainDataExtras,
    catalog: &Catalog,
    dyes: &FashionDyeSchemes,
    saved: &pb::OutFitDyeSaveReq,
    avatar: Option<&mut pb::ScenePlayer>,
) -> anyhow::Result<(Vec<pb::Character>, bool)> {
    let selected = |outfit: &Outfit| {
        [
            (outfit.hat, outfit.hat_dye),
            (outfit.hair, outfit.hair_dye),
            (outfit.clothes, outfit.clothes_dye),
            (outfit.ornament, outfit.ornament_dye),
            (outfit.pend_top, outfit.pend_top_dye),
            (outfit.pend_chest, outfit.pend_chest_dye),
            (outfit.pend_pelvis, outfit.pend_pelvis_dye),
            (outfit.pend_up_face, outfit.pend_up_face_dye),
            (outfit.pend_down_face, outfit.pend_down_face_dye),
            (outfit.pend_left_hand, outfit.pend_left_hand_dye),
            (outfit.pend_right_hand, outfit.pend_right_hand_dye),
            (outfit.pend_left_foot, outfit.pend_left_foot_dye),
            (outfit.pend_right_foot, outfit.pend_right_foot_dye),
        ]
        .contains(&(saved.outfit_id, saved.scheme_index))
    };
    let gear = inventory.gear.iter().map(|g| (g.instance_id, g)).collect();
    let mut chars = Vec::new();
    let mut changed = false;
    let mut team = avatar.and_then(|player| player.team.as_mut());
    for actor in snapshot.characters {
        if !actor.outfits.iter().any(selected) {
            continue;
        }
        if let Some(preset) = actor
            .outfits
            .iter()
            .find(|o| o.preset_index == actor.in_use_outfit_preset_idx)
            .or_else(|| actor.outfits.first())
            .filter(|o| selected(o))
            && let Some(t) = team.as_deref_mut()
        {
            for slot in [&mut t.char1, &mut t.char2, &mut t.char3]
                .into_iter()
                .flatten()
            {
                if slot.char_id == actor.character_id {
                    slot.outfit_preset = Some(scene_outfit(Some(preset), dyes));
                    changed = true;
                }
            }
        }
        chars.push(character(actor, catalog, &gear, extras)?);
    }
    Ok((chars, changed))
}

pub fn scene_player(
    snapshot: &Snapshot,
    schemes: &FashionDyeSchemes,
    active_pet: Option<&(u32, String)>,
) -> Option<pb::ScenePlayer> {
    let p = &snapshot.player;
    let gear_by_id = BTreeMap::new();
    let (pet_item_id, pet_name) = active_pet
        .map(|(item_id, name)| (*item_id, name.clone()))
        .unwrap_or_default();
    snapshot.active_team.as_ref().map(|team| {
        let mut entries = team.character_ids.iter().copied().take(3).map(|id| {
            snapshot
                .characters
                .iter()
                .find(|c| c.character_id == id)
                .map(|character| project_scene_character(character, &gear_by_id, schemes))
        });
        pb::ScenePlayer {
            player_id: p.id.0,
            player_name: p.name.clone(),
            phone_case: p.phone_case_id,
            pet_item_id,
            pet_name,
            team: Some(pb::SceneTeam {
                char1: entries.next().flatten(),
                char2: entries.next().flatten(),
                char3: entries.next().flatten(),
            }),
            ..Default::default()
        }
    })
}

pub fn initial_scene_sync(scene: &pb::SceneData) -> Option<pb::ServerSceneSyncDataNotice> {
    let player = scene.players.first()?;
    Some(scene_entity(player, pb::SceneActionType::Enter))
}

pub fn scene_entity(
    player: &pb::ScenePlayer,
    action: pb::SceneActionType,
) -> pb::ServerSceneSyncDataNotice {
    pb::ServerSceneSyncDataNotice {
        status: OK,
        data: vec![pb::ServerSceneSyncData {
            player_id: player.player_id,
            server_data: vec![pb::SceneServerData {
                action_type: action as i32,
                player: Some(player.clone()),
                ..Default::default()
            }],
        }],
    }
}

pub fn placed_character(
    character: &Character,
    seat: lh_domain::scene::SceneSeat,
    schemes: &FashionDyeSchemes,
) -> pb::ScenePlacedCharacter {
    let outfit = character
        .outfits
        .iter()
        .find(|o| o.preset_index == character.in_use_outfit_preset_idx)
        .or_else(|| character.outfits.first());
    pb::ScenePlacedCharacter {
        character_id: character.character_id,
        outfit_preset: Some(scene_outfit(outfit, schemes)),
        furniture_id: seat.furniture_id,
        seat_id: seat.seat_id,
    }
}

fn character(
    value: Character,
    catalog: &Catalog,
    gear: &BTreeMap<u32, &Gear>,
    extras: &MainDataExtras,
) -> anyhow::Result<pb::Character> {
    let claims = extras.character_achieve_claims.get(&value.character_id);
    Ok(project_character(catalog, value, gear, claims)?)
}

pub fn outfit_from_wire(value: pb::OutfitPreset) -> Outfit {
    let visible = value.outfit_hide_info.unwrap_or_default();
    Outfit {
        preset_index: value.preset_index,
        visibility: OutfitVisibility {
            hide_orn: visible.hide_orn,
            hide_braid: visible.hide_braid,
        },
        hat: value.hat,
        hat_dye: value.hat_dye_scheme_index,
        hair: value.hair,
        hair_dye: value.hair_dye_scheme_index,
        clothes: value.clothes,
        clothes_dye: value.clothes_dye_scheme_index,
        ornament: value.ornament,
        ornament_dye: value.ornament_dye_scheme_index,
        pend_top: value.pend_top,
        pend_top_dye: value.pend_top_dye_scheme_index,
        pend_chest: value.pend_chest,
        pend_chest_dye: value.pend_chest_dye_scheme_index,
        pend_pelvis: value.pend_pelvis,
        pend_pelvis_dye: value.pend_pelvis_dye_scheme_index,
        pend_up_face: value.pend_up_face,
        pend_up_face_dye: value.pend_up_face_dye_scheme_index,
        pend_down_face: value.pend_down_face,
        pend_down_face_dye: value.pend_down_face_dye_scheme_index,
        pend_left_hand: value.pend_left_hand,
        pend_left_hand_dye: value.pend_left_hand_dye_scheme_index,
        pend_right_hand: value.pend_right_hand,
        pend_right_hand_dye: value.pend_right_hand_dye_scheme_index,
        pend_left_foot: value.pend_left_foot,
        pend_left_foot_dye: value.pend_left_foot_dye_scheme_index,
        pend_right_foot: value.pend_right_foot,
        pend_right_foot_dye: value.pend_right_foot_dye_scheme_index,
    }
}

pub fn appearance_from_wire(value: pb::CharacterAppearance) -> Appearance {
    Appearance {
        badge: value.badge,
        umbrella_id: value.umbrella_id,
        insect_net_instance_id: value.insect_net_instance_id,
        logging_axe_instance_id: value.logging_axe_instance_id,
        water_bottle_instance_id: value.water_bottle_instance_id,
        mining_hammer_instance_id: value.mining_hammer_instance_id,
        collection_gloves_instance_id: value.collection_gloves_instance_id,
        fishing_rod_instance_id: value.fishing_rod_instance_id,
        vehicle_instance_id: value.vehicle_instance_id,
        shovel_instance_id: value.shovel_instance_id,
    }
}

pub fn scene_garden(garden: &Garden) -> anyhow::Result<pb::SceneGardenData> {
    let mut furniture = BTreeMap::new();
    for &placement in &garden.furniture {
        let details = lh_application::handlers::garden_and_housing::furniture_details(placement)?;
        furniture.insert(placement.id().0, details);
    }
    Ok(pb::SceneGardenData {
        garden_furniture_info_map: furniture,
        likes_num: garden.like_num,
        access_player_num: garden.access_num,
        garden_name: garden.name.clone(),
        furniture_current_point_num: garden.furniture_num,
        ..Default::default()
    })
}

pub fn placed(request: pb::PlaceFurnitureReq) -> pb::FurnitureDetailsInfo {
    pb::FurnitureDetailsInfo {
        furniture_id: request.furniture_id,
        furniture_item_id: request.furniture_item_id,
        pos: Some(request.pos.unwrap_or_default()),
        rotation: Some(request.rot.unwrap_or_default()),
        layer_num: request.layer_num,
    }
}

pub fn placement(request: &pb::PlaceFurnitureReq) -> Result<Placement, lh_domain::DomainError> {
    fn coordinates(point: Option<&pb::Vector3>) -> Result<[f64; 3], lh_domain::DomainError> {
        let Some(point) = point else {
            return Ok([0.; 3]);
        };
        if point.decimal_places > 9 {
            return Err(lh_domain::DomainError::Placement);
        }
        // Native furniture requests leave decimal_places unset and use hundredths.
        let divisor = if point.decimal_places == 0 {
            100.0
        } else {
            10_f64.powi(point.decimal_places as i32)
        };
        Ok([point.x, point.y, point.z].map(|value| f64::from(value) / divisor))
    }
    Placement::new(
        lh_types::FurnitureInstanceId(request.furniture_id),
        lh_types::ItemTemplateId(request.furniture_item_id),
        coordinates(request.pos.as_ref())?,
        coordinates(request.rot.as_ref())?,
        request.layer_num,
    )
}
