//! Rules for accounts created by this server, from the guide space to the end of the prologue.
//!
//! Everything the game data states is read from the catalog. What it leaves open is decided here,
//! and each such decision says so. Imported saves already own their progress and skip these rules.

use crate::{
    ServiceError,
    handlers::{
        item_ops::{GrantOutcome, grant_items},
        progression::{
            ProgressionRepository, QuestConditionRow, QuestRow, ensure_daily_tasks_tx, quest_wire,
        },
    },
    onboarding::{ORIGIN_NEW_DAY0, OnboardingRow},
    ports::StoreError,
};
use lh_catalog::Catalog;
use lh_domain::progression::QUEST_STATUS_IN_PROGRESS;
use lh_proto::pb;
use lh_types::PlayerId;
use serde_json::Value;

/// `瓶中小径`, the scene `Player_Initial_Scenario_ID` names.
pub const GUIDE_SCENE_ID: u32 = 100;
/// Seconds away after which a login no longer returns to the last scene.
pub const RETURN_LAST_SCENE: &str = "ReturnLastSceneDuration";

/// `日常事件`. The last prologue quest pays it.
const UNLOCK_EVENTS: u32 = 100_000_031;
const UNLOCK_GAME_HALL: u32 = 100_000_043;
const UNLOCK_PHOTO_WALL: u32 = 100_000_044;
const UNLOCK_WISH_TREE: u32 = 100_000_045;
const UNLOCK_DAILY_TASKS: u32 = 100_000_046;

/// The player wiki states that finishing the prologue opens daily tasks and the wish tree. No
/// source says when the photo wall opens; this server opens it at the same moment.
const PROLOGUE_UNLOCKS: &[u32] = &[UNLOCK_PHOTO_WALL, UNLOCK_WISH_TREE, UNLOCK_DAILY_TASKS];

/// The player wiki states that story 1-6 opens the mini games, which are played in the game hall.
const STORY_1_6_UNLOCKS: &[u32] = &[UNLOCK_GAME_HALL];

const ITEM_VITALITY: u32 = 10;
const TAG_HEAD_FRAME: i32 = 33;
const TAG_PHONE_BACKGROUND: i32 = 39;
const CONDITION_SCENE_ENTERED: u64 = 39;

pub fn is_new_account(onboarding: Option<&OnboardingRow>) -> bool {
    onboarding.is_some_and(|row| row.origin == ORIGIN_NEW_DAY0)
}

/// Profile decorations every account can use: the first of each kind that asks for nothing.
/// Zero stands for a kind the catalog does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefaultLooks {
    pub head: u32,
    pub head_frame: u32,
    pub phone_background: u32,
    pub phone_case: u32,
}

impl DefaultLooks {
    pub fn from_catalog(catalog: &Catalog) -> Self {
        let id = |row: &Value| u32::try_from(row.get("i_d")?.as_u64()?).ok();
        let usable = |id: &u32| catalog.item_exists(*id) && catalog.item_is_released(*id);
        let first_of_tag = |tag| {
            catalog
                .rows("Item", "item")
                .iter()
                .filter_map(id)
                .filter(|&id| catalog.item_tag(id) == Some(tag))
                .filter(usable)
                .min()
                .unwrap_or(0)
        };
        Self {
            head: catalog
                .rows("Head", "head")
                .iter()
                .filter(|row| row.get("achieve_condition_i_d").is_none())
                .filter_map(id)
                .find(usable)
                .unwrap_or(0),
            head_frame: first_of_tag(TAG_HEAD_FRAME),
            phone_background: first_of_tag(TAG_PHONE_BACKGROUND),
            phone_case: catalog
                .rows("Phone", "phone")
                .iter()
                .filter_map(id)
                .find(usable)
                .unwrap_or(0),
        }
    }

    pub fn items(self) -> impl Iterator<Item = (u32, u32)> {
        [
            self.head,
            self.head_frame,
            self.phone_background,
            self.phone_case,
        ]
        .into_iter()
        .filter(|&id| id != 0)
        .map(|id| (id, 1))
    }
}

/// A full bar of vitality for level 1, as the level table defines it.
pub fn starting_vitality(catalog: &Catalog) -> Option<(u32, u32)> {
    let amount = catalog
        .player_level_row(1)?
        .get("player_vitality")?
        .as_u64()?;
    Some((ITEM_VITALITY, u32::try_from(amount).ok()?)).filter(|&(_, amount)| amount > 0)
}

/// Drop points for chests and battles, full for the day. The player wiki gives the full amounts as
/// 140% and 235%; saves from the original service hold the same two items.
const FULL_DROP_POINTS: [(u32, u32); 2] = [(115, 140), (116, 235)];

pub fn starting_drop_points(catalog: &Catalog) -> impl Iterator<Item = (u32, u32)> {
    FULL_DROP_POINTS
        .into_iter()
        .filter(|&(id, _)| catalog.item_exists(id))
}

/// The chest a guide space battle drops. The client numbers these battles from 1001 on, and
/// `game_treasure_box` lists one chest per battle in the same order.
pub fn guide_battle_chest(catalog: &Catalog, reward_id: u32) -> Option<u32> {
    let place = usize::try_from(reward_id.checked_sub(1_001)?).ok()?;
    let mut chests: Vec<_> = catalog
        .rows("TreasureBox", "game_treasure_box")
        .iter()
        .filter_map(|row| u32::try_from(row.get("i_d")?.as_u64()?).ok())
        .collect();
    chests.sort_unstable();
    chests.get(place).copied()
}

/// The reward table of each chest in the guide space: the two that stand there, then the two gift
/// boxes the battles drop. They give 10 gold, 10 star stones, 100 gold and 1,000 gold.
///
/// Source: `Reward.world_level_pool` holds these four tables and nothing in the game data says which
/// chest uses which. The project owner's screenshots of the original service (IMG_8814, 8816 and
/// 8818) show the first three amounts, and the owner confirmed the last one against the original
/// service on 2027-01-02.
pub fn guide_chest_pool(box_id: u32) -> Option<u32> {
    Some(match box_id {
        30_001 => 1_502_010,
        30_002 => 1_502_020,
        3_001 => 1_503_010,
        3_002 => 1_503_020,
        _ => return None,
    })
}

/// The last quest of one story of a chapter. Chapters count from zero, which is the prologue.
fn story_final_quest(
    catalog: &Catalog,
    chapter: usize,
    pick: impl FnOnce(&[Value]) -> Option<&Value>,
) -> Option<u32> {
    let stories = catalog
        .rows("Story", "story_chapter")
        .get(chapter)?
        .get("story_list")?
        .as_array()?;
    let story = u32::try_from(pick(stories)?.as_u64()?).ok()?;
    catalog.story_quest_chain(story).last().copied()
}

pub fn prologue_final_quest(catalog: &Catalog) -> Option<u32> {
    story_final_quest(catalog, 0, |stories| stories.last())
}

/// Functions no quest reward carries, with the quest that opens them.
fn story_unlocks(catalog: &Catalog) -> impl Iterator<Item = (u32, &'static [u32])> {
    [
        (prologue_final_quest(catalog), PROLOGUE_UNLOCKS),
        (
            story_final_quest(catalog, 1, |stories| stories.get(5)),
            STORY_1_6_UNLOCKS,
        ),
    ]
    .into_iter()
    .filter_map(|(quest, unlocks)| Some((quest?, unlocks)))
}

async fn quest_finished_tx(
    tx: &mut impl ProgressionRepository,
    player: PlayerId,
    quest: u32,
) -> Result<bool, StoreError> {
    Ok(tx
        .get_quest(player, quest)
        .await?
        .is_some_and(|row| row.complete_count > 0))
}

/// Whether a login starts at the default point of the Rota plaza instead of the last place.
///
/// Source: `GlobalConfig.ReturnLastSceneDuration` = 600 seconds, and the project owner, who saw it
/// on the original server (2026-12-28): after about ten minutes away, every login began at the
/// plaza's "leave stuck" point, whichever world the player had left from.
/// A new account needs `GlobalConfig.ChannelQuestUnlock` first, because without it the player could
/// not switch from the plaza back to their own channel, where the prologue goes on.
pub async fn starts_at_plaza_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    away_ms: i64,
    is_new_account: bool,
) -> Result<bool, StoreError> {
    let Some(limit) = catalog.global_config_u32(RETURN_LAST_SCENE) else {
        return Ok(false);
    };
    if away_ms <= i64::from(limit) * 1_000
        || catalog
            .public_scene_spawn(lh_domain::GardenChannel::SCENE.0)
            .is_none()
    {
        return Ok(false);
    }
    if !is_new_account {
        return Ok(true);
    }
    match catalog.global_config_u32("ChannelQuestUnlock") {
        Some(quest) => quest_finished_tx(tx, player, quest).await,
        None => Ok(false),
    }
}

/// Imported saves always have daily tasks. New accounts get them with the prologue, and accounts
/// that already own the unlock keep it.
pub async fn daily_tasks_open_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    is_new_account: bool,
) -> Result<bool, StoreError> {
    if !is_new_account || tx.has_unlock_function(player, UNLOCK_DAILY_TASKS).await? {
        return Ok(true);
    }
    match prologue_final_quest(catalog) {
        Some(quest) => quest_finished_tx(tx, player, quest).await,
        None => Ok(false),
    }
}

/// Hands out the story unlocks an account has earned but does not own yet.
pub async fn settle_story_unlocks_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<GrantOutcome, ServiceError> {
    let mut earned = Vec::new();
    for (quest, unlocks) in story_unlocks(catalog) {
        if quest_finished_tx(tx, player, quest).await? {
            earned.extend_from_slice(unlocks);
        }
    }
    grant_missing_unlocks(tx, catalog, player, &earned).await
}

async fn grant_missing_unlocks(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    unlocks: &[u32],
) -> Result<GrantOutcome, ServiceError> {
    let mut missing = Vec::new();
    for &id in unlocks {
        if catalog.is_unlock_token(id) && !tx.has_unlock_function(player, id).await? {
            missing.push((id, 1));
        }
    }
    if missing.is_empty() {
        return Ok(GrantOutcome::default());
    }
    grant_items(tx, catalog, player, &missing).await
}

#[derive(Default)]
pub struct QuestFollowUp {
    pub grant: GrantOutcome,
    pub quests: Vec<pb::Quest>,
    pub flags: Vec<u32>,
}

/// What a new account gets on top of the catalog reward when it finishes a quest the first time.
pub async fn after_first_completion_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    quest_id: u32,
    today: i64,
) -> Result<QuestFollowUp, ServiceError> {
    let mut out = QuestFollowUp::default();
    // The caller may store the finished quest only after this, so do not look it up here.
    if let Some((_, unlocks)) = story_unlocks(catalog).find(|&(quest, _)| quest == quest_id) {
        out.grant = grant_missing_unlocks(tx, catalog, player, unlocks).await?;
    }
    if prologue_final_quest(catalog) == Some(quest_id) {
        let (_, daily, _) = ensure_daily_tasks_tx(tx, catalog, player, today).await?;
        out.quests.extend(daily);
    }
    if let Some(scene) = story_scene_entry(catalog, quest_id)
        && tx.has_unlock_function(player, UNLOCK_EVENTS).await?
        && let Some(event) = first_scene_event_tx(tx, catalog, player, scene).await?
    {
        let conditions = catalog.quest_condition_ids(event);
        out.flags = catalog
            .flag_ids_for_achieve_conditions(&conditions)
            .into_iter()
            .filter(|&flag| !catalog.is_default_scene_flag(flag))
            .collect();
        let row = QuestRow {
            quest_id: event,
            quest_type: pb::EQuestType::SideQuest as i32,
            status: QUEST_STATUS_IN_PROGRESS,
            complete_count: 0,
            bonus_times: 0,
            activity_id: 0,
            conditions: conditions
                .into_iter()
                .map(|condition_id| QuestConditionRow {
                    condition_id,
                    progress: 0,
                    status: QUEST_STATUS_IN_PROGRESS,
                })
                .collect(),
        };
        tx.upsert_quest(player, &row).await?;
        out.quests.push(quest_wire(&row));
    }
    Ok(out)
}

/// The world a story quest sends the player to, if that is all the quest asks.
fn story_scene_entry(catalog: &Catalog, quest_id: u32) -> Option<u32> {
    let quest = catalog.quest_row(quest_id)?;
    if quest["new_type"].as_i64() != Some(i64::from(pb::EQuestType::MainQuest as i32)) {
        return None;
    }
    let &[condition] = catalog.quest_condition_ids(quest_id).as_slice() else {
        return None;
    };
    let achieve = catalog.achieve_row(condition)?;
    if achieve["new_achieve_condition"].as_u64() != Some(CONDITION_SCENE_ENTERED) {
        return None;
    }
    u32::try_from(achieve["param"][0].as_u64()?).ok()
}

/// Local rule: the event list replaces a finished event with another of the same world, so each
/// world needs one to begin with. Once events are unlocked, the next story visit to a world starts
/// its lowest numbered one.
async fn first_scene_event_tx(
    tx: &mut impl ProgressionRepository,
    catalog: &Catalog,
    player: PlayerId,
    scene: u32,
) -> Result<Option<u32>, StoreError> {
    let in_scene = |quest| {
        catalog
            .event_mission(quest)
            .is_some_and(|(event_scene, _, _)| event_scene == scene)
    };
    let started = tx.event_history(player).await?;
    if started.iter().any(|&(quest, ..)| in_scene(quest)) {
        return Ok(None);
    }
    Ok(catalog
        .rows("Quest", "quest")
        .iter()
        .filter_map(|row| u32::try_from(row.get("i_d")?.as_u64()?).ok())
        .filter(|&quest| in_scene(quest))
        .min())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
    fn game_catalog_answers_for_new_accounts() {
        let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&root).unwrap();
        assert_eq!(
            DefaultLooks::from_catalog(&catalog),
            DefaultLooks {
                head: 41_101,
                head_frame: 5_000,
                phone_background: 8_000,
                phone_case: 7_000,
            }
        );
        assert_eq!(starting_vitality(&catalog), Some((ITEM_VITALITY, 120)));
        assert_eq!(
            [1_000, 1_001, 1_002].map(|id| guide_battle_chest(&catalog, id)),
            [None, Some(3_001), Some(3_002)]
        );
        assert_eq!(
            [30_001, 30_002, 3_001, 3_002].map(|id| {
                let pool = catalog.reward_reference(guide_chest_pool(id).unwrap());
                let specs = catalog.reward_specs(pool, 1).unwrap();
                assert_eq!(specs.len(), 1);
                (specs[0].item_id, specs[0].amount(0))
            }),
            [(101, 10), (102, 10), (101, 100), (101, 1_000)]
        );
        assert_eq!(
            catalog.scene_treasure_boxes(GUIDE_SCENE_ID),
            Some(vec![(0, 30_001), (1, 30_002)])
        );
        assert_eq!(
            story_unlocks(&catalog)
                .map(|(quest, _)| quest)
                .collect::<Vec<_>>(),
            [100_094, 101_066]
        );
        assert_eq!(story_scene_entry(&catalog, 100_033), Some(1));
        assert_eq!(story_scene_entry(&catalog, 100_011), None);
    }
}
