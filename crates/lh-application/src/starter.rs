use crate::{
    ServiceError,
    handlers::{
        item_ops::{ITEM_ENERGY, grant_items},
        progression::{ProgressionRepository, QuestRow},
    },
};
use lh_catalog::Catalog;
use lh_domain::GardenChannel;
use lh_proto::pb::{ESceneType, ESceneUnlockType, QuestStatus};
use lh_types::PlayerId;
use serde_json::Value;
use std::collections::BTreeMap;

// PlayerUnlock IDs cross-checked against the pinned catalog's item names.
const FEATURE_TOKENS: &[u32] = &[
    100_000_007, // Recruitment
    100_000_009, // Quests
    100_000_011, // Cooking
    100_000_012, // Fishing
    100_000_013, // Logging
    100_000_014, // Gathering
    100_000_015, // Mining
    100_000_021, // Main quests
    100_000_023, // Exploration
    100_000_026, // Manual
    100_000_027, // Fashion
    100_000_028, // Handicraft
    100_000_029, // Spinning
    100_000_034, // Making
    100_000_035, // Mail
    100_000_040, // Furniture
];

const GATHERING_TOOLS: [u32; 3] = [1_001_001, 1_002_001, 1_003_001];
const STARTER_MAKE_RECIPE: u32 = 5_041_003;
const STARTER_COOK_RECIPE: u32 = 5_012_002;

pub(crate) async fn seed_access(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    fashion: &[u32],
) -> Result<(), ServiceError> {
    for &id in fashion {
        if catalog.fashion_row(id).is_some() {
            tx.grant_fashion(player, id).await?;
        }
    }
    let mut items: Vec<_> = FEATURE_TOKENS
        .iter()
        .copied()
        .filter(|&id| catalog.is_unlock_token(id))
        .map(|id| (id, 1))
        .collect();
    items.extend(
        GATHERING_TOOLS
            .into_iter()
            .filter(|&id| catalog.weapon_row(id).is_some() && catalog.item_tag(id) == Some(2))
            .map(|id| (id, 1)),
    );
    if let Some(capacity) = catalog.global_config_u32("Player_Energy_Max_Count") {
        items.push((ITEM_ENERGY, capacity));
    }
    // The catalog requires the furniture item itself to expose this Make formula.
    if let Some(item) = catalog
        .row("Make", "make_item", STARTER_MAKE_RECIPE)
        .and_then(|row| row.get("need_formula_item_i_d"))
        .and_then(Value::as_u64)
        .and_then(|id| u32::try_from(id).ok())
    {
        items.push((item, 1));
    }
    // This level-one cooking recipe has no formula. Supply one batch of its ingredients.
    if let Some(recipe) = catalog.life_recipe(1, STARTER_COOK_RECIPE) {
        items.extend(recipe.ingredients);
    }
    grant_items(tx, catalog, player, &items).await?;
    for quest in access_quests(catalog) {
        tx.upsert_quest(player, &quest).await?;
    }
    Ok(())
}

/// Seed only the milestones used by the supported scenes and starter feature gates.
pub fn access_quests(catalog: &Catalog) -> Vec<QuestRow> {
    let mut quests = BTreeMap::new();
    for scene in catalog.rows("Scene", "scene") {
        let Some(id) = scene["i_d"].as_u64().and_then(|id| u32::try_from(id).ok()) else {
            continue;
        };
        if id != GardenChannel::SCENE.0
            && (scene["new_scene_type"].as_i64() != Some(ESceneType::WorldScene as i64)
                || !catalog.is_public_scene(id))
        {
            continue;
        }
        let Some(quest) = scene["para1"]
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
        else {
            continue;
        };
        let status = match scene["new_scene_unlock_type"]
            .as_i64()
            .and_then(|kind| i32::try_from(kind).ok())
            .and_then(|kind| ESceneUnlockType::try_from(kind).ok())
        {
            Some(ESceneUnlockType::FinishQuest) => QuestStatus::Finish,
            Some(ESceneUnlockType::UnlockQuest) => QuestStatus::InProgress,
            _ => continue,
        };
        quests
            .entry(quest)
            .and_modify(|old: &mut i32| *old = (*old).max(status as i32))
            .or_insert(status as i32);
    }
    for key in ["Gacha_QuestUnlock", "ChannelQuestUnlock"] {
        if let Some(id) = catalog.global_config_u32(key) {
            quests.insert(id, QuestStatus::Finish as i32);
        }
    }
    quests
        .into_iter()
        .filter_map(|(quest_id, status)| {
            let row = catalog.quest_row(quest_id)?;
            Some(QuestRow {
                quest_id,
                quest_type: row["new_type"]
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .unwrap_or_default(),
                status,
                complete_count: u32::from(status == QuestStatus::Finish as i32),
                bonus_times: 0,
                activity_id: 0,
                conditions: Vec::new(),
            })
        })
        .collect()
}
