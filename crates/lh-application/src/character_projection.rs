use crate::{
    equipment::{ArmorProjectionError, armor_slots},
    state::{Character, EquipmentItem, FashionDyeSchemes, Gear},
};
use lh_catalog::Catalog;
use lh_domain::{Appearance, DyeColor, Outfit};
use lh_proto::pb;
use serde_json::Value;
use std::collections::BTreeMap;

pub fn default_character_setup(
    catalog: &Catalog,
    character_id: u32,
) -> (u32, u32, u32, u32, u32, Vec<u32>) {
    let max_level = catalog.initial_character_max_level(character_id);
    let Some(row) = catalog.character_row(character_id) else {
        return (max_level, 0, 0, 0, 0, Vec::new());
    };
    let field = |k: &str| {
        row.get(k)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
    };
    let array_u32s = |k: &str| -> Vec<u32> {
        row.get(k)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
            .filter(|&n| n != 0)
            .collect()
    };
    let mut skills = Vec::new();
    for k in ["spell_i_ds", "ex_spell_i_ds"] {
        for s in array_u32s(k) {
            if !skills.contains(&s) {
                skills.push(s);
            }
        }
    }
    if skills.is_empty() {
        for k in [
            "normal_skill_i_d",
            "special_skill_i_d",
            "ultimate_skill_i_d",
        ] {
            if let Some(s) = field(k)
                && s != 0
                && !skills.contains(&s)
            {
                skills.push(s);
            }
        }
    }
    let hair = field("hair_i_d").or_else(|| field("hair")).unwrap_or(0);
    let clothes = field("cloth_i_d").or_else(|| field("clothes")).unwrap_or(0);
    let hat = field("hat_i_d").or_else(|| field("hat")).unwrap_or(0);
    let orn = array_u32s("orn_i_d")
        .into_iter()
        .next()
        .or_else(|| field("orn_i_d"))
        .or_else(|| field("ornament"))
        .unwrap_or(0);
    (max_level, hair, clothes, hat, orn, skills)
}

pub fn appearance_to_wire(value: Appearance) -> pb::CharacterAppearance {
    pb::CharacterAppearance {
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

pub fn outfit_to_wire(value: Outfit) -> pb::OutfitPreset {
    pb::OutfitPreset {
        preset_index: value.preset_index,
        outfit_hide_info: Some(pb::OutfitHideInfo {
            hide_orn: value.visibility.hide_orn,
            hide_braid: value.visibility.hide_braid,
        }),
        hat: value.hat,
        hat_dye_scheme_index: value.hat_dye,
        hair: value.hair,
        hair_dye_scheme_index: value.hair_dye,
        clothes: value.clothes,
        clothes_dye_scheme_index: value.clothes_dye,
        ornament: value.ornament,
        ornament_dye_scheme_index: value.ornament_dye,
        pend_top: value.pend_top,
        pend_top_dye_scheme_index: value.pend_top_dye,
        pend_chest: value.pend_chest,
        pend_chest_dye_scheme_index: value.pend_chest_dye,
        pend_pelvis: value.pend_pelvis,
        pend_pelvis_dye_scheme_index: value.pend_pelvis_dye,
        pend_up_face: value.pend_up_face,
        pend_up_face_dye_scheme_index: value.pend_up_face_dye,
        pend_down_face: value.pend_down_face,
        pend_down_face_dye_scheme_index: value.pend_down_face_dye,
        pend_left_hand: value.pend_left_hand,
        pend_left_hand_dye_scheme_index: value.pend_left_hand_dye,
        pend_right_hand: value.pend_right_hand,
        pend_right_hand_dye_scheme_index: value.pend_right_hand_dye,
        pend_left_foot: value.pend_left_foot,
        pend_left_foot_dye_scheme_index: value.pend_left_foot_dye,
        pend_right_foot: value.pend_right_foot,
        pend_right_foot_dye_scheme_index: value.pend_right_foot_dye,
    }
}

pub fn dye_scheme_to_wire(
    scheme: &crate::handlers::fashion_and_appearance::FashionDyeSchemeRow,
) -> pb::OutfitDyeScheme {
    let to_color = |c: &DyeColor| pb::PosColor {
        pos: c.pos,
        red: c.red,
        green: c.green,
        blue: c.blue,
    };
    pb::OutfitDyeScheme {
        scheme_index: scheme.scheme_index,
        colors: scheme.colors.iter().map(to_color).collect(),
        is_un_lock: scheme.is_unlocked,
    }
}

pub fn scene_outfit(
    outfit: Option<&Outfit>,
    schemes: &FashionDyeSchemes,
) -> pb::SceneCharacterOutfitPreset {
    let default = Outfit::default();
    let outfit = outfit.unwrap_or(&default);
    let dye = |item, index| {
        schemes
            .get(&item)?
            .iter()
            .find(|scheme| scheme.scheme_index == index && scheme.is_unlocked)
            .map(dye_scheme_to_wire)
    };
    pb::SceneCharacterOutfitPreset {
        hide_info: Some(pb::OutfitHideInfo {
            hide_orn: outfit.visibility.hide_orn,
            hide_braid: outfit.visibility.hide_braid,
        }),
        hat: outfit.hat,
        hat_dye_scheme: dye(outfit.hat, outfit.hat_dye),
        hair: outfit.hair,
        hair_dye_scheme: dye(outfit.hair, outfit.hair_dye),
        clothes: outfit.clothes,
        cloth_dye_scheme: dye(outfit.clothes, outfit.clothes_dye),
        ornament: outfit.ornament,
        orn_dye_scheme: dye(outfit.ornament, outfit.ornament_dye),
        pend_top: outfit.pend_top,
        pend_top_dye_scheme: dye(outfit.pend_top, outfit.pend_top_dye),
        pend_chest: outfit.pend_chest,
        pend_chest_dye_scheme: dye(outfit.pend_chest, outfit.pend_chest_dye),
        pend_pelvis: outfit.pend_pelvis,
        pend_pelvis_dye_scheme: dye(outfit.pend_pelvis, outfit.pend_pelvis_dye),
        pend_up_face: outfit.pend_up_face,
        pend_up_face_dye_scheme: dye(outfit.pend_up_face, outfit.pend_up_face_dye),
        pend_down_face: outfit.pend_down_face,
        pend_down_face_dye_scheme: dye(outfit.pend_down_face, outfit.pend_down_face_dye),
        pend_left_hand: outfit.pend_left_hand,
        pend_left_hand_dye_scheme: dye(outfit.pend_left_hand, outfit.pend_left_hand_dye),
        pend_right_hand: outfit.pend_right_hand,
        pend_right_hand_dye_scheme: dye(outfit.pend_right_hand, outfit.pend_right_hand_dye),
        pend_left_foot: outfit.pend_left_foot,
        pend_left_foot_dye_scheme: dye(outfit.pend_left_foot, outfit.pend_left_foot_dye),
        pend_right_foot: outfit.pend_right_foot,
        pend_right_foot_dye_scheme: dye(outfit.pend_right_foot, outfit.pend_right_foot_dye),
    }
}

/// A claimed final milestone proves the whole set only when every badge
/// contributes one of the same token. Partial sets do not identify individual badges.
pub fn restore_completed_badges(
    catalog: &Catalog,
    character: u32,
    indices: &[u32],
    badges: &mut Vec<u32>,
) {
    if indices.is_empty() {
        return;
    }
    let entries = catalog.character_achieves(character);
    if entries.is_empty() {
        return;
    }
    let complete = catalog
        .character_achieve_rewards(character)
        .iter()
        .any(|r| {
            indices.contains(&r.num)
                && r.unlock_item_id != 0
                && r.unlock_item_count as usize == entries.len()
                && entries
                    .iter()
                    .all(|e| e.item_id == r.unlock_item_id && e.item_count == 1)
        });
    if complete {
        badges.extend(entries.iter().map(|e| e.achieve_id));
        badges.sort_unstable();
        badges.dedup();
    }
}

pub fn project_character(
    catalog: &Catalog,
    value: Character,
    gear: &BTreeMap<u32, &Gear>,
    achieve_claims: Option<&(Vec<u32>, Vec<u32>)>,
) -> Result<pb::Character, ArmorProjectionError> {
    let (reward_index_lst, mut rewarded_achievement_id_lst) =
        achieve_claims.cloned().unwrap_or_default();
    restore_completed_badges(
        catalog,
        value.character_id,
        &reward_index_lst,
        &mut rewarded_achievement_id_lst,
    );
    Ok(pb::Character {
        character_id: value.character_id,
        level: value.level,
        max_level: value.max_level,
        exp: value.exp,
        star: value.star,
        in_use_equipment_preset_index: value.in_use_equipment_preset_idx,
        in_use_outfit_preset_index: value.in_use_outfit_preset_idx,
        gather_weapon: value.gather_weapon,
        is_unlock_payment: value.is_unlock_payment,
        m_p_game_weapon: value.mp_game_weapon,
        rewarded_achievement_id_lst,
        reward_index_lst,
        character_skill_list: value
            .skills
            .into_iter()
            .map(|skill| pb::CharacterSkill {
                skill_id: skill.skill_id,
                skill_level: skill.level,
            })
            .collect(),
        character_appearance: value.appearance.map(appearance_to_wire),
        outfit_presets: value.outfits.into_iter().map(outfit_to_wire).collect(),
        equipment_presets: value
            .equipment
            .into_iter()
            .map(|preset| {
                Ok::<_, ArmorProjectionError>(pb::EquipmentPreset {
                    preset_index: preset.preset_index,
                    weapon: preset.weapon_instance_id.unwrap_or_default(),
                    armors: armor_slots(catalog, gear, preset.armor_instance_ids)?
                        .into_iter()
                        .map(|(equip_type, armor_id)| pb::ArmorInfo {
                            equip_type,
                            armor_id,
                        })
                        .collect(),
                    posters: preset
                        .poster_instance_ids
                        .into_iter()
                        .enumerate()
                        .filter_map(|(index, item)| {
                            let (slot, instance_id) = match item {
                                EquipmentItem::Slotted { slot, instance_id } => (slot, instance_id),
                                EquipmentItem::Id(instance_id) => {
                                    (i32::try_from(index).ok()?, instance_id)
                                }
                            };
                            pb::poster_info::PosterIndex::try_from(slot).ok()?;
                            Some(pb::PosterInfo {
                                poster_index: slot,
                                poster_id: instance_id,
                            })
                        })
                        .collect(),
                })
            })
            .collect::<Result<_, _>>()?,
    })
}

pub fn project_scene_character(
    c: &Character,
    gear_by_id: &BTreeMap<u32, &Gear>,
    schemes: &FashionDyeSchemes,
) -> pb::SceneCharacter {
    let outfit = c
        .outfits
        .iter()
        .find(|outfit| outfit.preset_index == c.in_use_outfit_preset_idx)
        .or_else(|| c.outfits.first());
    let mut sc = pb::SceneCharacter {
        char_id: c.character_id,
        outfit_preset: Some(scene_outfit(outfit, schemes)),
        gather_weapon: c.gather_weapon,
        character_appearance: c.appearance.clone().map(appearance_to_wire),
        char_lv: c.level,
        char_star: c.star,
        // E1-verified (0x181935EA5): CharacterModel.UpdateCharacterBreakLv writes charBreakLv into CharacterMaxLevel.
        char_break_lv: c.max_level,
        m_p_game_weapon: c.mp_game_weapon,
        ..Default::default()
    };
    if let Some(preset) = c
        .equipment
        .iter()
        .find(|p| p.preset_index == c.in_use_equipment_preset_idx)
    {
        if let Some(wid) = preset.weapon_instance_id
            && let Some(wep) = gear_by_id.get(&wid)
        {
            sc.weapon_id = wep.config_id;
            sc.weapon_star = wep.rank;
            if let Some(ins_id) = wep
                .main_stats
                .get("inscription1")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                && ins_id != 0
                && let Some(ins) = gear_by_id.get(&ins_id)
            {
                sc.inscription_id = ins.config_id;
                sc.inscription_lv = ins.level;
            }
        }
        for item in &preset.armor_instance_ids {
            let iid = match item {
                EquipmentItem::Slotted { instance_id, .. } | EquipmentItem::Id(instance_id) => {
                    *instance_id
                }
            };
            if iid != 0
                && let Some(armor) = gear_by_id.get(&iid)
            {
                sc.armors.push(pb::BaseArmor {
                    armor_id: armor.config_id,
                    armor_star: armor.level,
                });
            }
        }
        for item in &preset.poster_instance_ids {
            let iid = match item {
                EquipmentItem::Slotted { instance_id, .. } | EquipmentItem::Id(instance_id) => {
                    *instance_id
                }
            };
            if iid != 0
                && let Some(poster) = gear_by_id.get(&iid)
            {
                sc.posters.push(pb::BasePoster {
                    poster_id: poster.config_id,
                    poster_star: poster.rank,
                });
            }
        }
    }
    sc
}

pub fn new_character_wire(
    character_id: u32,
    max_level: u32,
    hat: u32,
    hair: u32,
    clothes: u32,
    orn: u32,
    skills: &[u32],
) -> pb::Character {
    let outfit_presets = (0..3_u32)
        .map(|preset_index| pb::OutfitPreset {
            preset_index,
            outfit_hide_info: Some(pb::OutfitHideInfo::default()),
            hat,
            hair,
            clothes,
            ornament: orn,
            ..Default::default()
        })
        .collect();
    let equipment_presets = (0..3_u32)
        .map(|preset_index| pb::EquipmentPreset {
            preset_index,
            ..Default::default()
        })
        .collect();
    pb::Character {
        character_id,
        level: 1,
        max_level,
        exp: 0,
        star: 0,
        in_use_equipment_preset_index: 0,
        in_use_outfit_preset_index: 0,
        character_skill_list: skills
            .iter()
            .copied()
            .map(|skill_id| pb::CharacterSkill {
                skill_id,
                skill_level: 1,
            })
            .collect(),
        character_appearance: Some(pb::CharacterAppearance {
            badge: 0,
            umbrella_id: 0,
            ..Default::default()
        }),
        outfit_presets,
        equipment_presets,
        ..Default::default()
    }
}
