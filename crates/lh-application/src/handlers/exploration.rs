use crate::handlers::item_ops::{resolve_reward, resolve_reward_seeded};
use crate::handlers::progression::ProgressionRepository;
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        economy_and_inventory::TempPackEntry,
        item_ops::{
            BAD_REQ, BatchInventoryRepository, GrantOutcome, ITEM_GAME_COIN, OK, gear_to_item_info,
            grant_items, map_status, push_grant_notices, spend_stackable, stack_tag,
        },
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, OutboundCommand, Repository,
        StoreError, SubsystemHandler, UnitOfWork,
    },
    settlement::{
        SettlementReceiptRepository, record, recorded, replay, settle_in_tx, settle_progress_reward,
    },
    state::Gear,
};
use lh_catalog::Catalog;
use lh_domain::{
    DomainError,
    combat::{
        BATTLE_STATE_CLOSE, BATTLE_STATE_FAIL, BATTLE_STATE_FINISH, BATTLE_STATE_RESET,
        BATTLE_STATE_START, validate_battle_transition, validate_challenge_transition,
    },
    economy::cn_day_number,
    exploration::{
        check_gomoku_win, compute_challenge_stars, validate_gather_limit, validate_moon_spot_pos,
    },
    life::evaluate_treasure_dig_v1,
    progress_fact::ProgressEvent,
    scene::SceneRoom,
    settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{ChallengeDurationMs, MsgId, PlayerId};
use prost::Message;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

pub struct Exploration;

pub fn is_document(catalog: &Catalog, item_id: u32) -> bool {
    catalog.item_tag(item_id) == Some(6) && catalog.collection_photo_reward(item_id).is_none()
}

// Documents without a reading reward have nothing to claim.
pub fn rewarded_on_pickup(catalog: &Catalog, item_id: u32) -> bool {
    is_document(catalog, item_id) && catalog.collection_read_reward(item_id).is_none()
}

#[derive(Clone, Debug, Default)]
pub struct ChallengeRiddleRow {
    pub entry_id: u32,
    pub state: i32,
    pub last_time: ChallengeDurationMs,
    pub best_time: Option<ChallengeDurationMs>,
    pub last_star: Option<u32>,
    pub star: u32,
    pub is_win: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AreaRow {
    pub area_id: u32,
    pub state: i32,
    pub level: u32,
}

#[derive(Clone, Debug, Default)]
pub struct CollectionItemRow {
    pub collection_type: u32,
    pub item_id: u32,
    pub rewarded: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PendingChestGear {
    pub gear_category: String,
    pub level: u32,
    pub rank: u32,
    pub main_stats: Value,
    pub sub_stats: Value,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct PendingChestItem {
    pub item_id: u32,
    pub count: u32,
    #[serde(default)]
    pub gear: Option<PendingChestGear>,
}

pub fn pending_item_to_detail(catalog: &Catalog, item: &PendingChestItem) -> pb::ItemDetail {
    let extra_quality = catalog.item_quality(item.item_id).unwrap_or(0);
    let main_item = if let Some(gear) = &item.gear {
        let g = Gear {
            instance_id: 0,
            gear_category: gear.gear_category.clone(),
            config_id: item.item_id,
            level: gear.level,
            rank: gear.rank,
            locked: false,
            equipped_character_id: None,
            main_stats: gear.main_stats.clone(),
            sub_stats: gear.sub_stats.clone(),
        };
        gear_to_item_info(&g, 0)
    } else if catalog.item_tag(item.item_id) == Some(17) {
        pb::ItemInfo {
            item_id: item.item_id,
            item_tag: pb::EBagItemTag::Inscription as i32,
            item: Some(pb::item_info::Item::Inscription(pb::Inscription {
                inscription_id: catalog.item_relate_id(item.item_id).unwrap_or(item.item_id),
                level: 1,
                weapon_instance_id: 0,
            })),
            ..Default::default()
        }
    } else if catalog.item_tag(item.item_id) == Some(21) {
        pb::ItemInfo {
            item_id: item.item_id,
            item_tag: pb::EBagItemTag::Fashion as i32,
            item: Some(pb::item_info::Item::Outfit(pb::Outfit {
                outfit_id: catalog.item_relate_id(item.item_id).unwrap_or(item.item_id),
                dye_schemes: vec![pb::OutfitDyeScheme {
                    is_un_lock: true,
                    ..Default::default()
                }],
            })),
            ..Default::default()
        }
    } else {
        pb::ItemInfo {
            item_id: item.item_id,
            item_tag: stack_tag(catalog, item.item_id) as i32,
            is_new: false,
            temp_pack_index: 0,
            item: Some(pb::item_info::Item::BaseItem(pb::BaseItem {
                item_id: item.item_id,
                num: i64::from(item.count),
            })),
        }
    };
    pb::ItemDetail {
        main_item: Some(main_item),
        pack_type: pb::item_detail::PackType::TempStorageArea as i32,
        extra_quality,
        ..Default::default()
    }
}

#[derive(Clone, Debug, Default)]
pub struct TreasureBoxRow {
    pub run_id: Option<String>,
    pub dynamic: Option<WorldChestRoll>,
    pub scope_id: u32,
    pub loc_type: i32,
    pub box_type: i32,
    pub box_index: u32,
    pub opened: bool,
    pub picked_mask: u64,
    pub next_refresh_time: i64,
    pub pending_items: Vec<PendingChestItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldRewardKind {
    Challenge,
    Riddle,
    Flag,
    Encounter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldLootRule {
    CatalogPoolV1,
    RedGiftV1,
    EncounterGiftV1,
    WorldFallbackV1,
    RiddleQuotaFallbackV1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorldChestPhase {
    Staged,
    Opened,
    PartiallyCollected,
    Collected,
    Expired,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorldChestRoll {
    pub kind: WorldRewardKind,
    pub source_id: u32,
    pub box_id: u32,
    pub pool: Option<u32>,
    pub rule: WorldLootRule,
    pub seed: u64,
    pub channel_id: u32,
    pub reward_day: i64,
    pub phase: WorldChestPhase,
    pub disappear_seconds: i64,
    pub disappear_at: Option<i64>,
}

impl WorldChestRoll {
    fn phase_at(&self, now: i64, deadline: i64) -> WorldChestPhase {
        // Battle/riddle gift boxes staged on the ground must never expire before
        // the player opens them; expiry only applies after opening or collection.
        if !matches!(
            self.phase,
            WorldChestPhase::Collected | WorldChestPhase::Staged
        ) && now >= deadline
        {
            WorldChestPhase::Expired
        } else {
            self.phase
        }
    }
}

#[derive(Clone, Debug)]
pub struct GameplayRewardAttempt {
    pub attempt_id: String,
    pub pool_id: u32,
    pub quantity: u32,
    pub consumed: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GatherLimitRow {
    pub scene_id: u32,
    pub gather_type: u32,
    pub reset_day: i64,
    pub used_count: u32,
    pub lucky_count: u32,
    pub last_recover_at: i64,
}

pub fn gather_usage_wire(kind: u32, (used, lucky): (u32, u32)) -> pb::GatherLimit {
    pb::GatherLimit {
        gather_type: kind,
        gather_num: used,
        // The client subtracts these counters from its catalog limits.
        gather_limit_num: used,
        lucky_gather_limit_num: lucky,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct MoonEntryRow {
    pub entry_id: u32,
    pub scene_id: u32,
    pub interacted: bool,
    pub data: Value,
}

#[derive(Clone, Debug, Default)]
pub struct MoonSpotRow {
    pub player_id: u32,
    pub scene_id: u32,
    pub channel_id: u32,
    pub spot_id: u32,
    pub instance_id: u32,
    pub pos_x: i32,
    pub pos_y: i32,
    pub pos_z: i32,
    pub pos_dp: i32,
    pub rot_x: i32,
    pub rot_y: i32,
    pub rot_z: i32,
    pub rot_dp: i32,
    pub create_time: i64,
    pub expire_time: i64,
}

pub fn moon_spot_to_wire(r: &MoonSpotRow) -> pb::MoonSpotData {
    pb::MoonSpotData {
        id: r.spot_id,
        instance_id: r.instance_id,
        pos: Some(pb::Vector3 {
            x: r.pos_x,
            y: r.pos_y,
            z: r.pos_z,
            decimal_places: u32::try_from(r.pos_dp.max(0)).unwrap_or(0),
        }),
        rot: Some(pb::Vector3 {
            x: r.rot_x,
            y: r.rot_y,
            z: r.rot_z,
            decimal_places: u32::try_from(r.rot_dp.max(0)).unwrap_or(0),
        }),
        create_time: r.create_time,
    }
}

pub trait ExplorationReader: Sync {
    fn completed_challenge_times(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, u32)>, StoreError>> + Send;

    fn list_area_achieves(
        &self,
        player: PlayerId,
        achieve_ids: &[u32],
    ) -> impl Future<Output = Result<Vec<(u32, u64)>, StoreError>> + Send;

    fn load_moon_info(
        &self,
        player: PlayerId,
        scene_id: u32,
    ) -> impl Future<Output = Result<(Vec<u32>, Vec<MoonEntryRow>), StoreError>> + Send;
}

pub trait ExplorationRepository:
    crate::handlers::progression::ProgressionRepository + crate::settlement::SettlementReceiptRepository
{
    fn recorded_collection_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn load_unlocked_item_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;

    fn record_collected_item(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn player_scene_id(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn player_world_level(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn load_challenge_or_riddle(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> impl Future<Output = Result<Option<ChallengeRiddleRow>, StoreError>> + Send;

    fn upsert_challenge_or_riddle(
        &mut self,
        player: PlayerId,
        kind: &str,
        row: &ChallengeRiddleRow,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_collection(
        &mut self,
        player: PlayerId,
        item_id: u32,
    ) -> impl Future<Output = Result<Option<CollectionItemRow>, StoreError>> + Send;

    fn collected_items(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<(u32, bool)>, StoreError>> + Send;

    fn upsert_collection(
        &mut self,
        player: PlayerId,
        row: &CollectionItemRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn next_dynamic_treasure_box_index(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn riddle_boxes_today(
        &mut self,
        player: PlayerId,
        day: i64,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn insert_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        monster_index: u32,
        monster_id: u32,
        slots: &[Option<PendingChestItem>],
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn insert_overworld_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        monster_index: u32,
        monster_id: u32,
        slots: &[Option<PendingChestItem>],
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        index: u32,
    ) -> impl Future<Output = Result<Option<Vec<Option<PendingChestItem>>>, StoreError>> + Send;

    fn save_floor_drop(
        &mut self,
        player: PlayerId,
        run: &str,
        index: u32,
        slots: &[Option<PendingChestItem>],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn record_dungeon_coin(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
        index: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn gameplay_reward_attempt(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        reward_id: u32,
    ) -> impl Future<Output = Result<Option<GameplayRewardAttempt>, StoreError>> + Send;

    fn consume_gameplay_reward(
        &mut self,
        player: PlayerId,
        attempt_id: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn active_chest_run(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<crate::dungeon_chest::ChestRun>, StoreError>> + Send;
    fn mark_chest_fee_paid(
        &mut self,
        player: PlayerId,
        run_id: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn mark_dungeon_secret_box_opened(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn remember_chest_view(
        &mut self,
        player: PlayerId,
        session: &str,
        run_id: &str,
        box_index: u32,
        remaining: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
    fn chest_view_count(
        &mut self,
        player: PlayerId,
        session: &str,
        run_id: &str,
        box_index: u32,
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn load_treasure_box(
        &mut self,
        player: PlayerId,
        scope_id: u32,
        loc_type: i32,
        box_type: i32,
        box_index: u32,
    ) -> impl Future<Output = Result<Option<TreasureBoxRow>, StoreError>> + Send;

    fn upsert_treasure_box(
        &mut self,
        player: PlayerId,
        row: &TreasureBoxRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_gather_limit(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        gather_type: u32,
        today: i64,
    ) -> impl Future<Output = Result<GatherLimitRow, StoreError>> + Send;

    fn save_gather_limit(
        &mut self,
        player: PlayerId,
        row: &GatherLimitRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_area(
        &mut self,
        player: PlayerId,
        area_id: u32,
    ) -> impl Future<Output = Result<Option<AreaRow>, StoreError>> + Send;

    fn upsert_area(
        &mut self,
        player: PlayerId,
        row: &AreaRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> impl Future<Output = Result<Option<MoonEntryRow>, StoreError>> + Send;

    fn upsert_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        row: &MoonEntryRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn delete_moon_entry(
        &mut self,
        player: PlayerId,
        kind: &str,
        entry_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn prune_expired_moon_spots_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn list_player_moon_spots_in_room_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> impl Future<Output = Result<Vec<MoonSpotRow>, StoreError>> + Send;

    fn upsert_moon_spot_tx(
        &mut self,
        row: &MoonSpotRow,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    #[expect(clippy::too_many_arguments)]
    fn move_moon_spot_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        instance_id: u32,
        pos: [i32; 3],
        pos_dp: i32,
        rot: [i32; 3],
        rot_dp: i32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn delete_moon_spot_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        instance_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn archaeology_evidence(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<crate::archaeology::Evidence, StoreError>> + Send;

    fn insert_treasure_illustration(
        &mut self,
        player: PlayerId,
        archaeology_type: i32,
        kind: &str,
        entry_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn list_rewarded_treasure_achieves(
        &mut self,
        player: PlayerId,
        archaeology_type: i32,
    ) -> impl Future<Output = Result<Vec<u32>, StoreError>> + Send;

    fn list_temp_pack(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<TempPackEntry>, StoreError>> + Send;

    fn upsert_temp_pack_slot(
        &mut self,
        player: PlayerId,
        entry: &TempPackEntry,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    #[expect(clippy::type_complexity)]
    fn battle_bag_capacity_inputs(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(Vec<(u32, u32)>, Vec<(u32, Vec<u32>)>), StoreError>> + Send;

    fn treasure_dig_last_time(
        &mut self,
        player: PlayerId,
        shovel_id: u32,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;

    fn save_treasure_dig_time(
        &mut self,
        player: PlayerId,
        shovel_id: u32,
        now: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Returns how many the player has gathered so far, these included.
    fn increment_gather_life_achieve(
        &mut self,
        player: PlayerId,
        item_id: u32,
        delta: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn load_normal_chest_daily_opens(
        &mut self,
        player: PlayerId,
        today: i64,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn increment_normal_chest_daily_opens(
        &mut self,
        player: PlayerId,
        today: i64,
        now_ms: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for Exploration
where
    S: UnitOfWork + ExplorationReader,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::CHALLENGE_FRIEND_RANK_REQ,
        cmd::CHALLENGE_STATE_UPDATE_REQ,
        cmd::RIDDLE_STATE_UPDATE_REQ,
        cmd::COLLECTING_REQ,
        cmd::COLLECTION_REWARD_REQ,
        cmd::TREASURE_BOX_OPEN_REQ,
        cmd::TREASURE_BOX_PICKUP_REQ,
        cmd::PICKUP_REQ,
        cmd::GATHER_REQ,
        cmd::AREA_CLOSE_REQ,
        cmd::AREA_UNLOCK_REQ,
        cmd::AREA_LEVEL_UP_REQ,
        cmd::AREA_ACHIEVE_LIST_REQ,
        cmd::COLLECT_VOICE_REGION_REQ,
        cmd::COLLECT_MOON_REQ,
        cmd::GET_COLLECT_MOON_INFO_REQ,
        cmd::EMOTION_MOON_INTERACT_REQ,
        cmd::PLACE_MOON_SPOT_REQ,
        cmd::TREASURE_DIG_REQ,
        cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
        cmd::GET_TREASURE_ACHIEVE_REWARD_REQ,
        cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        let now_secs = ctx.clock.unix_seconds();
        let today = cn_day_number(now_secs);
        match frame.msg_id {
            cmd::CHALLENGE_FRIEND_RANK_REQ => {
                let _: pb::ChallengeFriendRankReq = decode(frame.payload)?;
                let challenge_infos = ctx
                    .store
                    .completed_challenge_times(ctx.player)
                    .await?
                    .into_iter()
                    .map(|(challenge_id, use_time)| pb::PlayerChallengeInfo {
                        challenge_id,
                        use_time,
                    })
                    .collect();
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::CHALLENGE_FRIEND_RANK_RSP,
                    OK,
                    &pb::ChallengeFriendRankRsp {
                        status: OK,
                        rank_info: Vec::new(),
                        self_challenge: Some(pb::PlayerChallengeCache {
                            player_id: ctx.player.0,
                            challenge_infos,
                        }),
                    },
                )))
            }
            cmd::CHALLENGE_STATE_UPDATE_REQ => {
                handle_challenge_update(ctx, frame.payload, now_secs).await
            }
            cmd::RIDDLE_STATE_UPDATE_REQ => {
                handle_riddle_update(ctx, frame.payload, now_secs).await
            }
            cmd::COLLECTING_REQ => handle_collecting(ctx, frame.payload).await,
            cmd::COLLECTION_REWARD_REQ => handle_collection_reward(ctx, frame.payload).await,
            cmd::TREASURE_BOX_OPEN_REQ => {
                handle_treasure_box_open(ctx, frame.payload, now_secs).await
            }
            cmd::TREASURE_BOX_PICKUP_REQ => handle_treasure_box_pickup(ctx, frame.payload).await,
            cmd::PICKUP_REQ => handle_pickup(ctx, frame.payload).await,
            cmd::GATHER_REQ => handle_gather(ctx, frame.payload, today, now_secs).await,
            cmd::AREA_CLOSE_REQ => handle_area_state(ctx, frame.payload, 0).await,
            cmd::AREA_UNLOCK_REQ => handle_area_state(ctx, frame.payload, 1).await,
            cmd::AREA_LEVEL_UP_REQ => handle_area_level_up(ctx, frame.payload).await,
            cmd::AREA_ACHIEVE_LIST_REQ => handle_area_achieves(ctx, frame.payload).await,
            cmd::COLLECT_VOICE_REGION_REQ => handle_voice_region(ctx, frame.payload).await,
            cmd::COLLECT_MOON_REQ => handle_collect_moon(ctx, frame.payload).await,
            cmd::GET_COLLECT_MOON_INFO_REQ => {
                handle_get_collect_moon_info(ctx, frame.payload, today).await
            }
            cmd::EMOTION_MOON_INTERACT_REQ => handle_emotion_moon(ctx, frame.payload, today).await,
            cmd::PLACE_MOON_SPOT_REQ => handle_place_moon_spot(ctx, frame.payload, now_secs).await,
            cmd::TREASURE_DIG_REQ => handle_treasure_dig(ctx, frame.payload).await,
            cmd::TREASURE_ILLUSTRATION_REWARD_REQ => {
                handle_treasure_illus_reward(ctx, frame.payload).await
            }
            cmd::GET_TREASURE_ACHIEVE_REWARD_REQ => {
                handle_treasure_achieve_reward(ctx, frame.payload).await
            }
            cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ => handle_gomoku(ctx, frame.payload).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

/// The completion reply carries only the spawn descriptor. Freeze the actual
/// loot in the same transaction and let Open/Pickup consume that exact roll.
#[derive(Clone, Copy)]
pub(super) struct WorldChestSource {
    pub kind: WorldRewardKind,
    pub id: u32,
    pub pool: Option<u32>,
    pub box_id: u32,
}

pub(super) async fn stage_world_box(
    tx: &mut impl ExplorationRepository,
    catalog: &Catalog,
    player: PlayerId,
    room: SceneRoom,
    now: i64,
    source: WorldChestSource,
) -> Result<pb::DynamicTreasureBoxBaseData, ServiceError> {
    let index = tx.next_dynamic_treasure_box_index(player).await?;
    let level = tx.player_world_level(player).await?;
    let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
    let day = cn_day_number(now);
    let (pool, rule, loot) = if source.kind == WorldRewardKind::Encounter {
        (
            None,
            WorldLootRule::EncounterGiftV1,
            crate::settlement::LocalRules::encounter_gift_v1(level),
        )
    } else {
        let over_riddle_quota = if source.kind == WorldRewardKind::Riddle
            && let Some(cap) = catalog.global_config_u32("RiddleTreasureLimitCountEveryDay")
        {
            tx.riddle_boxes_today(player, day).await? >= cap
        } else {
            false
        };
        let (pool, rule) = if over_riddle_quota {
            let limit_pool = catalog
                .global_config_u32("RiddleTreasureLimitRewardPoolID")
                .filter(|id| {
                    catalog
                        .reward_specs(catalog.reward_reference(*id), 1)
                        .is_some_and(|specs| !specs.is_empty())
                });
            if let Some(id) = limit_pool {
                (Some(id), WorldLootRule::CatalogPoolV1)
            } else {
                (None, WorldLootRule::RiddleQuotaFallbackV1)
            }
        } else if source.pool.is_some() {
            (source.pool, WorldLootRule::CatalogPoolV1)
        } else {
            (None, WorldLootRule::WorldFallbackV1)
        };
        let (pool, rule, loot) = if let Some(id) = pool {
            let (lv, _) = tx.player_level_and_exp(player).await?;
            if let Some(items) = resolve_reward_seeded(tx, catalog, player, id, lv, seed).await? {
                (pool, rule, items)
            } else if source.kind == WorldRewardKind::Riddle {
                let unlocked = tx.load_unlocked_item_ids(player).await?;
                let items = catalog.world_chest_loot(
                    room.scene_id,
                    index,
                    source.box_id,
                    lv,
                    level,
                    seed,
                    &unlocked,
                    lh_catalog::ChestLootModifiers::default(),
                );
                (None, WorldLootRule::RiddleQuotaFallbackV1, items)
            } else {
                return Err(StoreError::MissingConfig.into());
            }
        } else {
            let unlocked = tx.load_unlocked_item_ids(player).await?;
            let (lv, _) = tx.player_level_and_exp(player).await?;
            // Dynamic world boxes (Challenge/Flag/Riddle quota fallback) use neutral modifiers
            // and never read NormalChest (L-01) daily open counters.
            let items = catalog.world_chest_loot(
                room.scene_id,
                index,
                source.box_id,
                lv,
                level,
                seed,
                &unlocked,
                lh_catalog::ChestLootModifiers::default(),
            );
            (None, rule, items)
        };
        (pool, rule, loot)
    };
    let (min, max) = catalog.world_level_gear_range(level);
    let (pending_items, max_quality) = build_pending_chest_items_with_profile(
        catalog,
        &loot,
        min,
        max,
        seed,
        lh_catalog::GearRollProfile::NormalChest,
    )?;
    if pending_items.is_empty() {
        return Err(StoreError::MissingConfig.into());
    }
    let (lifetime, disappear_seconds) =
        if let Some(riddle) = catalog.row("TreasureBox", "riddle_treasure_box", source.box_id) {
            (
                i64::from(
                    catalog
                        .global_config_u32("SceneTreasureExistTime")
                        .unwrap_or(60),
                ),
                i64::from(u32_field(riddle, "disappear").unwrap_or(5)),
            )
        } else {
            catalog.encounter_treasure_box_disappear(source.box_id)
        };
    tx.upsert_treasure_box(
        player,
        &TreasureBoxRow {
            dynamic: Some(WorldChestRoll {
                kind: source.kind,
                source_id: source.id,
                box_id: source.box_id,
                pool,
                rule,
                seed,
                channel_id: room.channel_id,
                reward_day: day,
                phase: WorldChestPhase::Staged,
                disappear_seconds,
                disappear_at: None,
            }),
            scope_id: room.scene_id,
            loc_type: pb::TreasureBoxLocType::Scene as i32,
            box_type: pb::TreasureBoxType::Dynamic as i32,
            box_index: index,
            next_refresh_time: now.saturating_add(lifetime),
            pending_items,
            ..Default::default()
        },
    )
    .await?;
    Ok(pb::DynamicTreasureBoxBaseData {
        index,
        box_id: source.box_id,
        max_quality,
    })
}

async fn minigame_reward<S: UnitOfWork>(
    tx: &mut S::Transaction<'_>,
    ctx: &CommandContext<'_, S>,
    cfg: &Value,
    kind: WorldRewardKind,
    first: bool,
    now: i64,
) -> Result<(Option<pb::DynamicTreasureBoxBaseData>, GrantOutcome), ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mode = u32_field(
        cfg,
        if first {
            "new_gain_reward_type"
        } else {
            "new_repeat_gain_reward_type"
        },
    )
    .unwrap_or(0);
    let pool = u32_field(
        cfg,
        if first {
            "reward_pool_i_d"
        } else {
            "repeat_reward_pool_i_d"
        },
    )
    .or_else(|| first.then(|| u32_field(cfg, "first_reward_i_d")).flatten())
    .or_else(|| u32_field(cfg, "reward_i_d"))
    .filter(|id| *id != 0);
    if mode == pb::EGainRewardType::TreasureBox as u32 {
        let box_id = pool
            .filter(|id| {
                ctx.catalog
                    .row("TreasureBox", "riddle_treasure_box", *id)
                    .is_some()
            })
            .or_else(|| ctx.catalog.default_encounter_box_id())
            .ok_or(StoreError::MissingConfig)?;
        let chest = stage_world_box(
            tx,
            ctx.catalog,
            ctx.player,
            ctx.room,
            now,
            WorldChestSource {
                kind,
                id: u32_field(cfg, "i_d").ok_or(StoreError::MissingConfig)?,
                pool,
                box_id,
            },
        )
        .await?;
        return Ok((Some(chest), GrantOutcome::default()));
    }
    let mut grant = GrantOutcome::default();
    if let Some(id) = pool {
        let (level, _) = tx.player_level_and_exp(ctx.player).await?;
        let items = resolve_reward(tx, ctx.catalog, ctx.player, id, level)
            .await?
            .ok_or(StoreError::MissingConfig)?;
        grant = grant_items(tx, ctx.catalog, ctx.player, &items).await?;
    }
    Ok((None, grant))
}

type ChallengeStartKey = (u64, u32, u32, u32);
type ChallengeStartMap = BTreeMap<ChallengeStartKey, u64>;

fn challenge_starts() -> &'static std::sync::Mutex<ChallengeStartMap> {
    static CHALLENGE_STARTS: std::sync::OnceLock<std::sync::Mutex<ChallengeStartMap>> =
        std::sync::OnceLock::new();
    CHALLENGE_STARTS.get_or_init(|| std::sync::Mutex::new(BTreeMap::new()))
}

fn effective_challenge_duration(
    client_use_time: u32,
    start_tick_ms: Option<u64>,
    now_tick_ms: u64,
) -> ChallengeDurationMs {
    let mut time = ChallengeDurationMs::from_wire(client_use_time);
    if let Some(start_tick) = start_tick_ms
        && let Ok(server_elapsed_u32) = u32::try_from(now_tick_ms.saturating_sub(start_tick))
        && server_elapsed_u32 > time.wire()
    {
        time = ChallengeDurationMs::from_wire(server_elapsed_u32);
    }
    time
}

async fn handle_challenge_update<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::ChallengeStateUpdateReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "challenge_update", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default(), false, None));
        }
        let existing = tx
            .load_challenge_or_riddle(ctx.player, "challenge", req.challenge_id)
            .await?;
        let cfg = ctx
            .catalog
            .challenge_row(req.challenge_id)
            .ok_or(StoreError::MissingConfig)?;
        validate_challenge_transition(existing.as_ref().map(|r| r.state), req.battle_state)?;
        if u32_field(cfg, "scene_i_d").is_some_and(|id| id != 0 && id != ctx.room.scene_id) {
            return Err(DomainError::NotEligible.into());
        }
        let timers = [
            u32_field(cfg, "star_timer1").unwrap_or(0),
            u32_field(cfg, "star_timer2").unwrap_or(0),
            u32_field(cfg, "star_timer3").unwrap_or(0),
        ];
        let first_clear = existing
            .as_ref()
            .is_none_or(|r| r.best_time.is_none() && r.star == 0);
        let mut row = existing.unwrap_or(ChallengeRiddleRow {
            entry_id: req.challenge_id,
            ..Default::default()
        });
        row.state = req.battle_state;
        let mut dyn_box: Option<pb::DynamicTreasureBoxBaseData> = None;
        let mut grant = GrantOutcome::default();
        let combat_tick = ctx.clock.combat_tick();
        let challenge_key: ChallengeStartKey = (
            combat_tick.clock_id,
            ctx.player.0,
            ctx.room.scene_id,
            req.challenge_id,
        );
        let start_tick_ms = challenge_starts()
            .lock()
            .ok()
            .and_then(|starts| starts.get(&challenge_key).copied());
        if req.battle_state == BATTLE_STATE_FINISH {
            if req.use_time == 0 {
                return Err(DomainError::InvalidInput.into());
            }
            let time =
                effective_challenge_duration(req.use_time, start_tick_ms, combat_tick.millis);
            if row.last_star.is_none()
                && let Some(best) = row.best_time
            {
                row.star = row.star.max(compute_challenge_stars(best, timers));
            }
            let stars = compute_challenge_stars(time, timers);
            row.last_time = time;
            row.best_time = Some(row.best_time.map_or(time, |best| best.min(time)));
            row.last_star = Some(stars);
            row.star = row.star.max(stars);
            (dyn_box, grant) = minigame_reward(
                &mut tx,
                ctx,
                cfg,
                WorldRewardKind::Challenge,
                first_clear,
                now_secs,
            )
            .await?;
        }
        tx.upsert_challenge_or_riddle(ctx.player, "challenge", &row, now_secs)
            .await?;
        let rsp = pb::ChallengeStateUpdateRsp {
            status: OK,
            challenge_data: Some(pb::ChallengeData {
                challenge_id: row.entry_id,
                use_time: row.last_time.wire(),
                state: row.state,
                star: row.last_star.unwrap_or(row.star),
            }),
            dynamic_treasure_box_base_info: dyn_box,
        };
        let progress = if req.battle_state == BATTLE_STATE_FINISH {
            let mut events = vec![ProgressEvent::ChallengeFinished {
                scene_id: ctx.room.scene_id,
                challenge_id: req.challenge_id,
                duration: row.last_time,
                stars: row.last_star.unwrap_or(row.star),
                first_clear,
            }];
            events.extend(crate::handlers::item_ops::item_received_events(&grant));
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
        } else {
            Default::default()
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((
            rsp,
            Some(grant),
            progress,
            first_clear,
            Some((challenge_key, combat_tick.millis, row.last_time)),
        ))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, first_clear, committed_timer)) => {
            // Mutate in-memory challenge start tracker ONLY AFTER DB transaction commits,
            // so rollback -> retry preserves the original START tick (C04).
            if let Some((challenge_key, combat_ms, _)) = committed_timer {
                if req.battle_state == BATTLE_STATE_START
                    && let Ok(mut starts) = challenge_starts().lock()
                {
                    starts.insert(challenge_key, combat_ms);
                } else if matches!(
                    req.battle_state,
                    BATTLE_STATE_FINISH
                        | BATTLE_STATE_RESET
                        | BATTLE_STATE_FAIL
                        | BATTLE_STATE_CLOSE
                ) && let Ok(mut starts) = challenge_starts().lock()
                {
                    starts.remove(&challenge_key);
                }
            }
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::CHALLENGE_STATE_UPDATE_RSP,
                OK,
                &rsp,
            ));
            if let Some(grant) = grant {
                push_grant_notices(&mut out, &grant);
                if req.battle_state == BATTLE_STATE_FINISH {
                    let effective_duration = committed_timer.map_or_else(
                        || ChallengeDurationMs::from_wire(req.use_time),
                        |(_, _, d)| d,
                    );
                    out.record_progress(
                        ctx,
                        ProgressEvent::ChallengeFinished {
                            scene_id: ctx.room.scene_id,
                            challenge_id: req.challenge_id,
                            duration: effective_duration,
                            stars: rsp.challenge_data.as_ref().map_or(0, |d| d.star),
                            first_clear,
                        },
                    );
                }
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::CHALLENGE_STATE_UPDATE_RSP,
                code,
                // With the id the client ends the challenge on its side and opens the others again
                // (`ChallengeSystem.OnChallengeUpdate`). It reads nothing else after an error.
                &pb::ChallengeStateUpdateRsp {
                    status: code,
                    challenge_data: Some(pb::ChallengeData {
                        challenge_id: req.challenge_id,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_riddle_update<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::RiddleStateUpdateReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "riddle_update", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default(), false));
        }
        let existing = tx
            .load_challenge_or_riddle(ctx.player, "riddle", req.riddle_id)
            .await?;
        let cfg = ctx
            .catalog
            .riddle_row(req.riddle_id)
            .ok_or(StoreError::MissingConfig)?;
        validate_battle_transition(existing.as_ref().map(|r| r.state), req.battle_state)?;
        let mut row = existing.unwrap_or(ChallengeRiddleRow {
            entry_id: req.riddle_id,
            ..Default::default()
        });
        row.state = req.battle_state;
        let won = req.battle_state == BATTLE_STATE_FINISH && req.is_win;
        let first_win = won && !row.is_win;
        let reward = if won {
            minigame_reward(
                &mut tx,
                ctx,
                cfg,
                WorldRewardKind::Riddle,
                !row.is_win,
                now_secs,
            )
            .await?
        } else {
            (None, GrantOutcome::default())
        };
        row.is_win |= won;
        tx.upsert_challenge_or_riddle(ctx.player, "riddle", &row, now_secs)
            .await?;
        let rsp = pb::RiddleStateUpdateRsp {
            status: OK,
            riddle_data: Some(pb::RiddleData {
                riddle_id: row.entry_id,
                is_win: row.is_win,
                state: row.state,
            }),
            dynamic_treasure_box_base_info: reward.0,
        };
        let grant = reward.1;
        let progress = if req.battle_state == BATTLE_STATE_FINISH {
            let mut events = vec![ProgressEvent::RiddleFinished {
                scene_id: ctx.room.scene_id,
                riddle_id: req.riddle_id,
                won,
                first_win,
            }];
            events.extend(crate::handlers::item_ops::item_received_events(&grant));
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
        } else {
            Default::default()
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), progress, first_win))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, first_win)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::RIDDLE_STATE_UPDATE_RSP,
                OK,
                &rsp,
            ));
            if let Some(grant) = grant {
                push_grant_notices(&mut out, &grant);
                if req.battle_state == BATTLE_STATE_FINISH {
                    out.record_progress(
                        ctx,
                        ProgressEvent::RiddleFinished {
                            scene_id: ctx.room.scene_id,
                            riddle_id: req.riddle_id,
                            won: req.is_win,
                            first_win,
                        },
                    );
                }
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::RIDDLE_STATE_UPDATE_RSP,
                code,
                &pb::RiddleStateUpdateRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn collection_reward_items<S: UnitOfWork>(
    tx: &mut impl ExplorationRepository,
    ctx: &CommandContext<'_, S>,
    item_id: u32,
) -> Result<Vec<(u32, u32)>, ServiceError> {
    let Some(reward_id) = ctx
        .catalog
        .collection_photo_reward(item_id)
        .or_else(|| ctx.catalog.collection_read_reward(item_id))
    else {
        return Ok(Vec::new());
    };
    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
    Ok(
        resolve_reward(tx, ctx.catalog, ctx.player, reward_id, player_lv)
            .await?
            .ok_or(StoreError::MissingConfig)?,
    )
}

/// Pays the reading rewards the player picked up but did not claim. When the
/// client builds a scene it shows every unclaimed document again, so this runs
/// before a scene is sent. Until then the player can claim them.
pub async fn pay_unclaimed_documents<S>(
    ctx: &CommandContext<'_, S>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let mut items = BTreeMap::<u32, u32>::new();
        let mut first = None;
        for (item_id, rewarded) in tx.collected_items(ctx.player).await? {
            if rewarded
                || !is_document(ctx.catalog, item_id)
                || rewarded_on_pickup(ctx.catalog, item_id)
            {
                continue;
            }
            for (id, count) in collection_reward_items(&mut tx, ctx, item_id).await? {
                let total = items.entry(id).or_default();
                *total = total.saturating_add(count);
            }
            let row = ctx
                .catalog
                .collection_item_row(item_id)
                .ok_or(StoreError::MissingConfig)?;
            let entry = CollectionItemRow {
                collection_type: u32_field(row, "new_collection_type").unwrap_or(1),
                item_id,
                rewarded: true,
            };
            tx.upsert_collection(ctx.player, &entry).await?;
            first.get_or_insert(item_id);
        }
        let Some(first) = first else {
            return Ok(Default::default());
        };
        let items: Vec<_> = items.into_iter().collect();
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        // Each document is paid once, so the first one names this payment.
        let action = format!("unclaimed_documents:{first}");
        let progress = crate::progress_engine::consume(&mut tx, ctx, &action, events).await?;
        Ok((grant, progress))
    }
    .await;
    let (grant, progress): (GrantOutcome, crate::progress_engine::Delta) = finish(tx, res).await?;
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::PACK_NOTICE,
        OK,
        &pb::PackNotice::default(),
    ));
    push_grant_notices(&mut out, &grant);
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

async fn handle_collecting<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::CollectingReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if let Some(rsp) =
            recorded(&mut tx, ctx.player, ctx.request_key, "collecting", &payload).await?
        {
            return Ok((
                rsp,
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
            ));
        }
        let row = ctx
            .catalog
            .collection_item_row(req.item_id)
            .ok_or(StoreError::MissingConfig)?;
        // C01: Validate scene & collection-type eligibility BEFORE any mutation in the transaction.
        if !ctx
            .catalog
            .can_collect_in_scene(ctx.room.scene_id, req.item_id)
        {
            return Err(DomainError::NotEligible.into());
        }
        let col_type = u32_field(row, "new_collection_type").unwrap_or(1);
        let existing = tx.load_collection(ctx.player, req.item_id).await?;
        let recorded = tx.recorded_collection_item(ctx.player, req.item_id).await?;
        let document = is_document(ctx.catalog, req.item_id);
        let rewarded = existing.as_ref().is_some_and(|e| e.rewarded);
        let mut items = Vec::new();
        if document && !recorded && existing.is_none() {
            items.push((req.item_id, 1));
        }
        let grant = if items.is_empty() {
            GrantOutcome::default()
        } else {
            grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?
        };
        tx.record_collected_item(ctx.player, req.item_id).await?;
        let entry = CollectionItemRow {
            collection_type: col_type,
            item_id: req.item_id,
            rewarded: rewarded || rewarded_on_pickup(ctx.catalog, req.item_id),
        };
        tx.upsert_collection(ctx.player, &entry).await?;
        let mut events = crate::handlers::item_ops::item_received_events(&grant);
        if existing.is_none() && !recorded && matches!(col_type, 1..=8) {
            events.extend([
                ProgressEvent::ExplorePointRecorded {
                    scene_id: ctx.room.scene_id,
                    point_key: format!("coll:{}", req.item_id),
                },
                ProgressEvent::CollectiblePickedUp {
                    scene_id: ctx.room.scene_id,
                    item_id: req.item_id,
                    collection_type: col_type,
                },
            ]);
        }
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let scene_scope = ctx
            .catalog
            .scene_visible_collection_items(ctx.room.scene_id);
        let collected = tx.collected_items(ctx.player).await?;
        let count = collected
            .iter()
            .filter(|(id, _)| scene_scope.get(id) == Some(&col_type))
            .count();
        let count = u32::try_from(count).unwrap_or(u32::MAX);
        // The client treats every entry as picked up just now and opens its panel,
        // which cancels hiding the item before it. Send only this item.
        let (level, exp) =
            ctx.catalog
                .collection_level_progress(ctx.room.scene_id, col_type, count);
        let picked = |status: pb::RewardStatus| pb::CollectionData {
            r#type: col_type,
            item_map: BTreeMap::from([(
                req.item_id,
                pb::PbCollectionRewardData {
                    item_id: req.item_id,
                    status: status as i32,
                },
            )]),
            level,
            exp,
        };
        // The client hides a document by the reward status it held before the
        // entry, then stores the new one. Listing the item as claimed and then as
        // unclaimed hides it at once and keeps the claim button.
        let collections = if entry.rewarded {
            vec![picked(pb::RewardStatus::Reward)]
        } else if document {
            vec![
                picked(pb::RewardStatus::Reward),
                picked(pb::RewardStatus::NotReward),
            ]
        } else {
            vec![picked(pb::RewardStatus::NotReward)]
        };
        let rsp = pb::CollectingRsp {
            status: OK,
            collections,
            items: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out =
                HandlerOutput::reply(OutboundCommand::message(cmd::COLLECTING_RSP, OK, &rsp));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::COLLECTING_RSP,
                code,
                &pb::CollectingRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_collection_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::CollectionRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if let Some(rsp) = recorded::<pb::CollectionRewardRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "collection_reward",
            &payload,
        )
        .await?
        {
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let mut entry = if let Some(entry) = tx.load_collection(ctx.player, req.item_id).await? {
            entry
        } else {
            // Older saves may only have the ownership record used by SceneData.
            let Some(row) = ctx.catalog.collection_item_row(req.item_id) else {
                return Err(DomainError::NotEligible.into());
            };
            if !is_document(ctx.catalog, req.item_id)
                || !tx.recorded_collection_item(ctx.player, req.item_id).await?
            {
                return Err(DomainError::NotEligible.into());
            }
            CollectionItemRow {
                collection_type: u32_field(row, "new_collection_type").unwrap_or(1),
                item_id: req.item_id,
                rewarded: false,
            }
        };
        let grant = if entry.rewarded {
            GrantOutcome::default()
        } else {
            entry.rewarded = true;
            tx.upsert_collection(ctx.player, &entry).await?;
            let items = collection_reward_items(&mut tx, ctx, req.item_id).await?;
            if items.is_empty() {
                GrantOutcome::default()
            } else {
                grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?
            }
        };
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::CollectionRewardRsp {
            status: OK,
            collection_reward_data: Some(pb::PbCollectionRewardData {
                item_id: req.item_id,
                status: pb::RewardStatus::Reward as i32,
            }),
            items: grant.details.clone(),
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::COLLECTION_REWARD_RSP,
                OK,
                &rsp,
            ));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::COLLECTION_REWARD_RSP,
                code,
                &pb::CollectionRewardRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

pub(crate) fn build_pending_chest_items(
    catalog: &Catalog,
    raw_items: &[(u32, u32)],
    min_gear_lv: u32,
    max_gear_lv: u32,
    seed: u64,
) -> Result<(Vec<PendingChestItem>, u32), ServiceError> {
    build_pending_chest_items_with_profile(
        catalog,
        raw_items,
        min_gear_lv,
        max_gear_lv,
        seed,
        lh_catalog::GearRollProfile::StaminaFarm,
    )
}

pub fn build_pending_chest_items_with_profile(
    catalog: &Catalog,
    raw_items: &[(u32, u32)],
    min_gear_lv: u32,
    max_gear_lv: u32,
    seed: u64,
    profile: lh_catalog::GearRollProfile,
) -> Result<(Vec<PendingChestItem>, u32), ServiceError> {
    let mut pending = Vec::new();
    let mut max_quality = 0_u32;
    for (index, &(item_id, count)) in raw_items.iter().enumerate() {
        let quality = catalog.item_quality(item_id).unwrap_or(0).clamp(0, 4);
        max_quality = max_quality.max(quality);
        // The same piece twice in one reward still gets its own stats.
        let repeats = raw_items[..index]
            .iter()
            .filter(|raw| raw.0 == item_id)
            .count() as u64;
        let item_seed = seed ^ u64::from(item_id) ^ (repeats << 40);
        if let Some(ng) = crate::handlers::item_ops::build_scaled_gear_with_profile(
            catalog,
            item_id,
            min_gear_lv,
            max_gear_lv,
            item_seed,
            profile,
        )? {
            for _ in 0..count.max(1) {
                pending.push(PendingChestItem {
                    item_id,
                    count: 1,
                    gear: Some(PendingChestGear {
                        gear_category: ng.gear_category.clone(),
                        level: ng.level,
                        rank: ng.rank,
                        main_stats: ng.main_stats.clone(),
                        sub_stats: ng.sub_stats.clone(),
                    }),
                });
            }
        } else {
            pending.push(PendingChestItem {
                item_id,
                count: count.max(1),
                gear: None,
            });
        }
    }
    Ok((pending, max_quality))
}

fn resolve_treasure_box(
    catalog: &lh_catalog::Catalog,
    scene: u32,
    loc: i32,
    kind: i32,
    index: u32,
) -> Result<(u32, u32, u32), StoreError> {
    if loc == pb::TreasureBoxLocType::Scene as i32
        // ReqTreasureBoxOpen encodes normal boxes as STATIC (0), not eTreasureBoxType.Normal.
        && kind == pb::TreasureBoxType::Static as i32
        && let Some(placements) = catalog.scene_treasure_boxes(scene)
    {
        if let Some((index, id)) = placements
            .iter()
            .copied()
            .find(|&(i, _)| i == index)
            .or_else(|| placements.iter().copied().find(|&(_, id)| id == index))
        {
            return Ok((scene, index, id));
        }
        tracing::warn!(scene, loc, kind, index, "unmapped scene chest index");
        return Err(StoreError::MissingConfig);
    }
    if loc == pb::TreasureBoxLocType::Scene as i32 && kind == pb::TreasureBoxType::Dynamic as i32 {
        // Dynamic indices address the persisted roll, never a static template.
        return Ok((scene, index, 0));
    }
    Ok((0, index, index))
}

fn dynamic_scene_box(loc: i32, kind: i32) -> bool {
    loc == pb::TreasureBoxLocType::Scene as i32 && kind == pb::TreasureBoxType::Dynamic as i32
}

async fn load_world_chest(
    tx: &mut impl ExplorationRepository,
    player: PlayerId,
    room: SceneRoom,
    index: u32,
) -> Result<(TreasureBoxRow, String), ServiceError> {
    let row = tx
        .load_treasure_box(player, room.scene_id, 0, 1, index)
        .await?
        .ok_or(DomainError::NotEligible)?;
    if row
        .dynamic
        .as_ref()
        .is_none_or(|roll| roll.channel_id != room.channel_id)
    {
        return Err(DomainError::NotEligible.into());
    }
    let key = format!("world:{}:{}:{index}", room.scene_id, room.channel_id);
    Ok((row, key))
}

/// The client hides a chest it cannot open only when it hears that the chest is gone
/// (`TreasureEntity.OnOpenTreasureBoxCallBack`).
pub(crate) fn chest_open_status(error: &ServiceError) -> i32 {
    match error {
        ServiceError::Domain(DomainError::AlreadyClaimed) => {
            pb::StatusCode::TreasureBoxNotExist as i32
        }
        error => map_status(error),
    }
}

async fn world_chest_open<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    req: pb::TreasureBoxOpenReq,
    now: i64,
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let (mut row, key) =
            load_world_chest(&mut tx, ctx.player, ctx.room, req.treasure_box_index).await?;
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "world_chest_open",
                &req.encode_to_vec(),
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            return crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &key).await;
        }
        let roll = row
            .dynamic
            .as_mut()
            .ok_or(StoreError::InvalidSceneRequest)?;
        match roll.phase_at(now, row.next_refresh_time) {
            WorldChestPhase::Staged => {
                roll.phase = WorldChestPhase::Opened;
                row.opened = true;
                row.next_refresh_time = row.next_refresh_time.max(now.saturating_add(60));
                tx.upsert_treasure_box(ctx.player, &row).await?;
            }
            WorldChestPhase::Opened | WorldChestPhase::PartiallyCollected => (),
            WorldChestPhase::Collected | WorldChestPhase::Expired => {
                return Err(DomainError::AlreadyClaimed.into());
            }
        }
        let ns = crate::dungeon_chest::session_key(ctx.request_key)?;
        tx.remember_chest_view(
            ctx.player,
            ns,
            &key,
            row.box_index,
            row.pending_items.len() as u32,
        )
        .await?;
        let rsp = pb::TreasureBoxOpenRsp {
            status: OK,
            items: row
                .pending_items
                .iter()
                .map(|p| pending_item_to_detail(ctx.catalog, p))
                .collect(),
            next_refresh_time: ctx
                .clock
                .client_deadline_ms(row.next_refresh_time.saturating_mul(1_000)),
        };
        tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&key), rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    let rsp = finish(tx, res)
        .await
        .unwrap_or_else(|err| pb::TreasureBoxOpenRsp {
            status: chest_open_status(&err),
            ..Default::default()
        });
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::TREASURE_BOX_OPEN_RSP,
        rsp.status,
        &rsp,
    )))
}

async fn world_chest_pickup<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    req: pb::TreasureBoxPickupReq,
    now: i64,
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let (mut row, key) = load_world_chest(&mut tx, ctx.player, ctx.room, req.box_index).await?;
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "world_chest_pickup",
                &req.encode_to_vec(),
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp =
                crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &key).await?;
            return Ok((rsp, None, Default::default()));
        }
        let roll = row
            .dynamic
            .as_mut()
            .ok_or(StoreError::InvalidSceneRequest)?;
        match roll.phase_at(now, row.next_refresh_time) {
            WorldChestPhase::Opened | WorldChestPhase::PartiallyCollected => (),
            WorldChestPhase::Collected => return Err(DomainError::AlreadyClaimed.into()),
            _ => return Err(DomainError::NotEligible.into()),
        }
        let session = crate::dungeon_chest::session_key(ctx.request_key)?;
        if tx
            .chest_view_count(ctx.player, session, &key, row.box_index)
            .await?
            != Some(row.pending_items.len() as u32)
        {
            return Err(DomainError::NotEligible.into());
        }
        let items = if req.pick_index == -1 {
            std::mem::take(&mut row.pending_items)
        } else {
            tracing::info!(
                msg_id = 1747,
                loc_type = req.loc_type,
                box_type = req.box_type,
                pick_index = req.pick_index,
                pending_len = row.pending_items.len(),
                "treasure_box_pickup_single"
            );
            let index = req.pick_index as usize;
            if index >= row.pending_items.len() {
                return Err(DomainError::NotEligible.into());
            }
            vec![row.pending_items.remove(index)]
        };
        let grant = crate::settlement::settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::WorldChest {
                    box_index: row.box_index,
                },
                trigger: CostTrigger::ChestPickup,
                delivery: Delivery::BattleBag,
                cost: None,
            },
            &items,
            &mut crate::handlers::item_ops::InventoryDebits::default(),
        )
        .await?;
        let collected = row.pending_items.is_empty();
        if collected {
            roll.phase = WorldChestPhase::Collected;
            roll.disappear_at = Some(now.saturating_add(roll.disappear_seconds));
        } else {
            roll.phase = WorldChestPhase::PartiallyCollected;
        }
        tx.upsert_treasure_box(ctx.player, &row).await?;
        tx.remember_chest_view(
            ctx.player,
            session,
            &key,
            row.box_index,
            row.pending_items.len() as u32,
        )
        .await?;
        let rsp = pb::TreasureBoxPickupRsp {
            status: OK,
            items: grant.details.clone(),
        };
        tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&key), rsp.encode_to_vec())
            .await?;
        let mut facts: Vec<_> = items
            .iter()
            .map(|i| ProgressEvent::ItemReceived {
                item_id: i.item_id,
                quantity: i.count,
            })
            .collect();
        if collected {
            facts.push(ProgressEvent::SceneChestOpened {
                scene_id: ctx.room.scene_id,
                count: 1,
            });
        }
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, facts).await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    let (rsp, grant, progress) = finish(tx, res).await.unwrap_or_else(|err| {
        (
            pb::TreasureBoxPickupRsp {
                status: map_status(&err),
                ..Default::default()
            },
            None,
            Default::default(),
        )
    });
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::TREASURE_BOX_PICKUP_RSP,
        rsp.status,
        &rsp,
    ));
    if let Some(grant) = grant {
        push_grant_notices(&mut out, &grant);
    }
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

fn static_chest_key(scene: u32, loc: i32, kind: i32, index: u32) -> String {
    format!("static-chest:{scene}:{loc}:{kind}:{index}")
}

async fn handle_treasure_box_open<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::TreasureBoxOpenReq = decode(raw)?;
    if req.loc_type == pb::TreasureBoxLocType::Dungeon as i32 {
        return crate::dungeon_chest::open(ctx, req).await;
    }
    if dynamic_scene_box(req.loc_type, req.box_type) {
        return world_chest_open(ctx, req, now_secs).await;
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::TreasureBoxOpenRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        let (scope_id, box_index, box_id) = resolve_treasure_box(
            ctx.catalog,
            ctx.room.scene_id,
            req.loc_type,
            req.box_type,
            req.treasure_box_index,
        )?;
        if tx
            .claim(ctx.player, ctx.request_key, "treasure_box_open", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay_run(
                &mut tx,
                ctx.player,
                ctx.request_key,
                &static_chest_key(scope_id, req.loc_type, req.box_type, box_index),
            )
            .await?;
            return Ok((
                rsp,
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
            ));
        }
        let existing = tx
            .load_treasure_box(ctx.player, scope_id, req.loc_type, req.box_type, box_index)
            .await?;

        let row = ctx
            .catalog
            .treasure_box_row(box_id)
            .ok_or(StoreError::MissingConfig)?;
        let is_hidden = ctx.catalog.hidden_chest(box_id);
        if let Some(prev) = &existing
            && is_hidden
            && !prev.pending_items.is_empty()
        {
            let rsp = pb::TreasureBoxOpenRsp {
                status: OK,
                items: prev
                    .pending_items
                    .iter()
                    .map(|item| pending_item_to_detail(ctx.catalog, item))
                    .collect(),
                next_refresh_time: ctx
                    .clock
                    .client_deadline_ms(prev.next_refresh_time.saturating_mul(1000)),
            };
            let key = static_chest_key(scope_id, req.loc_type, req.box_type, box_index);
            tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&key), rsp.encode_to_vec())
                .await?;
            return Ok((
                rsp,
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
            ));
        }
        let effective_open_time = ctx.scene_entered_at.unwrap_or(now_secs);
        if let Some(prev) = &existing
            && prev.opened
            && (prev.next_refresh_time == 0
                || now_secs < prev.next_refresh_time
                || effective_open_time < prev.next_refresh_time)
        {
            return Err(DomainError::AlreadyClaimed.into());
        }

        // Addendum #2: resolve collection_treasure_box refresh via `box_id` or `relate_i_d`,
        // capping periodic map chests at the 4-hour (`14400s`) session cycle while preserving
        // explicit `0` one-time chests and hidden chests.
        let catalog_refresh = ctx
            .catalog
            .collection_treasure_box_refresh_seconds(box_id)
            .and_then(|s| i64::try_from(s).ok())
            .or_else(|| {
                row.get("refresh_time")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                    .and_then(Value::as_i64)
            });
        let refresh = match catalog_refresh {
            Some(0) => 0,
            Some(r) if scope_id != 0 && !is_hidden => r.min(14_400),
            Some(r) => r,
            None if scope_id != 0 && !is_hidden => 14_400,
            None => 0,
        };
        let next_refresh_time = if refresh > 0 { now_secs + refresh } else { 0 };
        let seed = getrandom::u64().unwrap_or(0) ^ (now_secs.max(0) as u64);
        let world_level = tx.player_world_level(ctx.player).await?;
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let today = cn_day_number(now_secs);

        let (raw_items, min_gear_lv, max_gear_lv, immediate, gear_profile) = {
            let (min_lv, max_lv) = ctx.catalog.world_level_gear_range(world_level);
            let mut rolled_items: Option<Vec<(u32, u32)>> = None;
            let mut immediate = false;
            if let Some(pool) = crate::newcomer::guide_chest_pool(box_id) {
                // The chest table marks these like a hidden chest, but what they hold is fixed.
                rolled_items = Some(
                    resolve_reward(&mut tx, ctx.catalog, ctx.player, pool, player_lv)
                        .await?
                        .ok_or(StoreError::MissingConfig)?,
                );
            } else if let Some(reward_id) = u32_field(row, "relate_i_d")
                .or_else(|| u32_field(row, "reward_i_d"))
                .filter(|&id| id != 0)
                && let Some(items) =
                    resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv).await?
            {
                let has_modal_loot = items
                    .iter()
                    .any(|&(id, _)| matches!(ctx.catalog.item_tag(id), Some(2 | 3 | 17)));
                immediate = !has_modal_loot;
                rolled_items = Some(items);
            }
            if is_hidden {
                if rolled_items.is_none() {
                    rolled_items = Some(
                        crate::settlement::LocalRules::hidden_chest_v1(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            box_id,
                            seed,
                        )
                        .await?,
                    );
                }
                // TreasureEntity auto-picks Single rewards and builds the popup
                // from 1748.items. Open only stages the stable preview.
                immediate = false;
                if rolled_items.as_ref().is_none_or(|items| items.len() != 1) {
                    return Err(StoreError::MissingConfig.into());
                }
            }
            let (items, profile) = if let Some(items) = rolled_items {
                (items, lh_catalog::GearRollProfile::StaminaFarm)
            } else {
                // [SUY ĐOÁN — dựa trên trải nghiệm dev về game gốc]:
                // Account First-Open (+30%), Daily First-Open (+15%, reset 05:00 UTC+8),
                // and Daily Diminishing Returns with a non-zero rarity floor.
                let account_first_open = existing.is_none();
                let daily_opens_so_far =
                    tx.load_normal_chest_daily_opens(ctx.player, today).await?;
                let daily_first_open = daily_opens_so_far == 0;
                tx.increment_normal_chest_daily_opens(
                    ctx.player,
                    today,
                    now_secs.saturating_mul(1_000),
                )
                .await?;
                let unlocked = tx.load_unlocked_item_ids(ctx.player).await?;
                let items = ctx.catalog.world_chest_loot(
                    scope_id,
                    box_index,
                    box_id,
                    player_lv,
                    world_level,
                    seed,
                    &unlocked,
                    lh_catalog::ChestLootModifiers {
                        account_first_open,
                        daily_first_open,
                        daily_opens_so_far,
                    },
                );
                (items, lh_catalog::GearRollProfile::NormalChest)
            };
            (items, min_lv, max_lv, immediate, profile)
        };

        let (grant, pending_items, reply_details) = if immediate {
            let payout: Vec<_> = raw_items
                .iter()
                .map(|&(item_id, count)| PendingChestItem {
                    item_id,
                    count,
                    gear: None,
                })
                .collect();
            let grant = crate::settlement::settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::WorldChest { box_index },
                    trigger: CostTrigger::GameplayClaim,
                    delivery: Delivery::Inventory,
                    cost: None,
                },
                &payout,
                &mut crate::handlers::item_ops::InventoryDebits::default(),
            )
            .await?;
            let details = grant.details.clone();
            (grant, Vec::new(), details)
        } else {
            let (pending, _) = build_pending_chest_items_with_profile(
                ctx.catalog,
                &raw_items,
                min_gear_lv,
                max_gear_lv,
                seed,
                gear_profile,
            )?;
            let details = pending
                .iter()
                .map(|p| pending_item_to_detail(ctx.catalog, p))
                .collect();
            (GrantOutcome::default(), pending, details)
        };

        tx.upsert_treasure_box(
            ctx.player,
            &TreasureBoxRow {
                run_id: None,
                dynamic: None,
                scope_id,
                loc_type: req.loc_type,
                box_type: req.box_type,
                box_index,
                opened: true,
                picked_mask: 0,
                next_refresh_time,
                pending_items,
            },
        )
        .await?;
        let mut facts = vec![ProgressEvent::SceneChestOpened {
            scene_id: scope_id,
            count: 1,
        }];
        if refresh == 0 || ctx.catalog.is_explore_scene_box(scope_id, box_id) {
            facts.push(ProgressEvent::ExplorePointRecorded {
                scene_id: scope_id,
                point_key: format!("box:{box_index}:{box_id}"),
            });
        }
        facts.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, facts).await?;
        let rsp = pb::TreasureBoxOpenRsp {
            status: OK,
            items: reply_details,
            next_refresh_time: ctx
                .clock
                .client_deadline_ms(next_refresh_time.saturating_mul(1000)),
        };
        let key = static_chest_key(scope_id, req.loc_type, req.box_type, box_index);
        tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&key), rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_OPEN_RSP,
                OK,
                &rsp,
            ));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = chest_open_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_OPEN_RSP,
                code,
                &pb::TreasureBoxOpenRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_treasure_box_pickup<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::TreasureBoxPickupReq = decode(raw)?;
    if req.pick_index < -1 || req.pick_index >= 64 {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::TREASURE_BOX_PICKUP_RSP,
            BAD_REQ,
            &pb::TreasureBoxPickupRsp {
                status: BAD_REQ,
                items: Vec::new(),
            },
        )));
    }
    if req.loc_type == pb::TreasureBoxLocType::Dungeon as i32 {
        return crate::dungeon_chest::pickup(ctx, req).await;
    }
    if dynamic_scene_box(req.loc_type, req.box_type) {
        return world_chest_pickup(ctx, req, ctx.clock.unix_seconds()).await;
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::TreasureBoxPickupRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        let (scope_id, box_index, box_id) = resolve_treasure_box(
            ctx.catalog,
            ctx.room.scene_id,
            req.loc_type,
            req.box_type,
            req.box_index,
        )?;
        let identity = static_chest_key(scope_id, req.loc_type, req.box_type, box_index);
        if tx
            .claim(ctx.player, ctx.request_key, "treasure_box_pickup", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp =
                crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &identity)
                    .await?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let mut row = tx
            .load_treasure_box(ctx.player, scope_id, req.loc_type, req.box_type, box_index)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if !row.opened {
            return Err(DomainError::NotEligible.into());
        }

        if row.pending_items.is_empty() {
            if ctx.catalog.hidden_chest(box_id) {
                return Err(DomainError::AlreadyClaimed.into());
            }
            if req.pick_index >= 0 {
                let bit = 1_u64 << (req.pick_index as u32);
                if row.picked_mask & bit != 0 {
                    return Err(DomainError::AlreadyClaimed.into());
                }
                row.picked_mask |= bit;
                tx.upsert_treasure_box(ctx.player, &row).await?;
            }
            let rsp = pb::TreasureBoxPickupRsp {
                status: OK,
                items: Vec::new(),
            };
            tx.save_scoped_receipt(
                ctx.player,
                ctx.request_key,
                Some(&identity),
                rsp.encode_to_vec(),
            )
            .await?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }

        let target_indices: Vec<usize> = if req.pick_index == -1 {
            (0..row.pending_items.len()).collect()
        } else {
            tracing::info!(
                msg_id = 1747,
                loc_type = req.loc_type,
                box_type = req.box_type,
                pick_index = req.pick_index,
                pending_len = row.pending_items.len(),
                "treasure_box_pickup_single"
            );
            let idx = req.pick_index as usize;
            if idx >= row.pending_items.len() {
                return Err(DomainError::NotEligible.into());
            }
            vec![idx]
        };

        let picked_items: Vec<PendingChestItem> = target_indices
            .iter()
            .map(|&idx| row.pending_items[idx].clone())
            .collect();
        let outcome = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::WorldChest { box_index },
                trigger: CostTrigger::ChestPickup,
                delivery: Delivery::BattleBag,
                cost: None,
            },
            &picked_items,
            &mut crate::handlers::item_ops::InventoryDebits::default(),
        )
        .await?;
        for idx in target_indices.into_iter().rev() {
            row.pending_items.remove(idx);
        }
        tx.upsert_treasure_box(ctx.player, &row).await?;
        let events = crate::handlers::item_ops::item_received_events(&outcome);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::TreasureBoxPickupRsp {
            status: OK,
            items: outcome.details.clone(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(&identity),
            rsp.encode_to_vec(),
        )
        .await?;
        Ok((rsp, outcome, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_PICKUP_RSP,
                OK,
                &rsp,
            ));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_BOX_PICKUP_RSP,
                code,
                &pb::TreasureBoxPickupRsp {
                    status: code,
                    items: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_pickup<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::PickupReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let result = async {
        if req.drop_item_index == 0 || req.pick_index < -1 {
            return Err(DomainError::InvalidInput.into());
        }
        let active_run = tx.active_chest_run(ctx.player).await?;
        let run_id = match active_run {
            Some(run) => {
                if ctx.catalog.dungeon_is_abyss(run.dungeon_id) {
                    return Err(DomainError::NotEligible.into());
                }
                run.run_id
            }
            None => format!("scene:{}:{}", ctx.room.scene_id, ctx.room.channel_id),
        };
        if tx
            .claim(ctx.player, ctx.request_key, "floor_pickup", raw)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &run_id)
                .await?;
            return Ok((rsp, None, crate::progress_engine::Delta::default()));
        }
        let mut slots = tx
            .floor_drop(ctx.player, &run_id, req.drop_item_index)
            .await?
            .ok_or(DomainError::NotEligible)?;
        // After each single pick the client moves the items behind it one place forward
        // (`DropItemModel.ReceivePickItemMsg`), so the next index counts only what is left.
        slots.retain(Option::is_some);
        if slots.is_empty() {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let items: Vec<PendingChestItem> = if req.pick_index == -1 {
            std::mem::take(&mut slots).into_iter().flatten().collect()
        } else {
            let slot = usize::try_from(req.pick_index).map_err(|_| DomainError::InvalidInput)?;
            if slot >= slots.len() {
                return Err(DomainError::InvalidInput.into());
            }
            slots.remove(slot).into_iter().collect()
        };
        let picked_count = u32::try_from(items.len()).unwrap_or(1);
        let grant = crate::settlement::settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::FloorDrop {
                    drop_index: req.drop_item_index,
                },
                trigger: CostTrigger::FloorPickup,
                delivery: Delivery::BattleBag,
                cost: None,
            },
            &items,
            &mut crate::handlers::item_ops::InventoryDebits::default(),
        )
        .await?;
        tx.save_floor_drop(ctx.player, &run_id, req.drop_item_index, &slots)
            .await?;
        let mut events = vec![ProgressEvent::FloorDropPickedUp {
            count: picked_count,
        }];
        events.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::PickupRsp {
            status: OK,
            items: grant.details.clone(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(&run_id),
            rsp.encode_to_vec(),
        )
        .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    match finish(tx, result).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(cmd::PICKUP_RSP, OK, &rsp));
            if let Some(grant) = grant {
                push_grant_notices(&mut out, &grant);
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::PICKUP_RSP,
                status,
                &pb::PickupRsp {
                    status,
                    ..Default::default()
                },
            )))
        }
    }
}

/// The client takes level 1 as "new to the handbook": it shows the item in a reward window and the
/// character comments on it (`ItemLevelSystem.OnUpdateItemLevel`). Zero shows nothing. Every item
/// of `ItemLevel` is a gathering item. Levels 2 and 3 have only a voice line, and nothing in the
/// game data says how much they take, so they are not sent.
fn gather_item_level(first_time: Option<bool>) -> u32 {
    u32::from(first_time == Some(true))
}

/// Gathering in the world costs no energy, although `life_gather_item` lists one of item 11 for
/// every plant and creature. The project owner recalls that the original server took none, and the
/// Wiki names only cooking, fishing, weaving and crafting as uses of energy.
async fn handle_gather<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    today: i64,
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::GatherReq = decode(raw)?;
    let Some(gather_item) = req.gather_item else {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::GATHER_RSP,
            BAD_REQ,
            &pb::GatherRsp {
                status: BAD_REQ,
                ..Default::default()
            },
        )));
    };
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let player_scene_id = tx.player_scene_id(ctx.player).await?;
        let (scene_id, mut reward) = if let Some(run) = tx.active_chest_run(ctx.player).await? {
            ctx.catalog
                .dungeon_gather_reward(run.dungeon_id, gather_item.index, gather_item.reward)
                .or_else(|| {
                    ctx.catalog
                        .gather_reward(player_scene_id, gather_item.index, gather_item.reward)
                        .map(|r| (player_scene_id, r))
                })
        } else {
            ctx.catalog
                .gather_reward(player_scene_id, gather_item.index, gather_item.reward)
                .map(|r| (player_scene_id, r))
        }
        .ok_or_else(|| {
            tracing::warn!(
                player_id = ctx.player.0,
                scene_id = player_scene_id,
                gather_index = gather_item.index,
                gather_reward = gather_item.reward,
                reason = "gather pointer or drop group missing",
                "handle_gather rejected"
            );
            StoreError::MissingConfig
        })?;
        let claim = tx
            .claim(ctx.player, ctx.request_key, "gather", &payload)
            .await?;
        let mut lim = tx
            .load_gather_limit(ctx.player, scene_id, reward.kind, today)
            .await?;
        if claim == MutationEffect::AlreadyApplied {
            return Ok((
                scene_id,
                (lim.used_count, lim.lucky_count),
                reward,
                GrantOutcome::default(),
                Default::default(),
                0,
            ));
        }
        lim.used_count = validate_gather_limit(lim.used_count, reward.cap)?;
        // The client rolls the lucky finish from its own ability bonuses; the daily limit is ours.
        if gather_item.is_lucky
            && lim.lucky_count < reward.lucky_cap
            && !reward.lucky_items.is_empty()
        {
            lim.lucky_count += 1;
            reward.items = std::mem::take(&mut reward.lucky_items);
        }
        lim.last_recover_at = now_secs;
        tx.save_gather_limit(ctx.player, &lim).await?;
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &reward.items).await?;
        let mut first_time = None;
        for &(item_id, count) in &reward.items {
            if item_id != 0 && count > 0 && ctx.catalog.life_book_item(6, item_id) {
                let total = tx
                    .increment_gather_life_achieve(ctx.player, item_id, count)
                    .await?;
                first_time = Some(first_time.unwrap_or(true) && total == count);
            }
        }
        let item_level = gather_item_level(first_time);
        let progress = crate::progress_engine::consume(
            &mut tx,
            ctx,
            ctx.request_key,
            vec![ProgressEvent::Gathered {
                scene_id,
                tool: reward.kind,
                items: reward.items.clone(),
            }],
        )
        .await?;
        Ok((
            scene_id,
            (lim.used_count, lim.lucky_count),
            reward,
            grant,
            progress,
            item_level,
        ))
    }
    .await;
    match finish(tx, res).await {
        Ok((scene_id, used, reward, grant, progress, item_level)) => {
            let limit_wire = gather_usage_wire(reward.kind, used);
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::GATHER_RSP,
                OK,
                &pb::GatherRsp {
                    status: OK,
                    index: gather_item.index,
                    items: grant.details.clone(),
                    group_gather_limit: Some(pb::GroupGatherLimit {
                        gather_group_id: reward.group_id,
                        gather_limit: Some(limit_wire),
                    }),
                    scene_gather_limit: Some(pb::SceneGatherLimit {
                        scene_id,
                        gather_limits: vec![limit_wire],
                    }),
                    item_level,
                },
            ));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = super::item_ops::map_limit_or_status(&e, pb::StatusCode::GatherLimit);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::GATHER_RSP,
                code,
                &pb::GatherRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_area_state<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    target_state: i32,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let (area_id, payload, rsp_id, scope) = if target_state == 0 {
        let req: pb::AreaCloseReq = decode(raw)?;
        (
            req.area_id,
            req.encode_to_vec(),
            cmd::AREA_CLOSE_RSP,
            "area_close",
        )
    } else {
        let req: pb::AreaUnlockReq = decode(raw)?;
        (
            req.area_id,
            req.encode_to_vec(),
            cmd::AREA_UNLOCK_RSP,
            "area_unlock",
        )
    };
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let existing = tx.load_area(ctx.player, area_id).await?;
        if tx
            .claim(ctx.player, ctx.request_key, scope, &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            if let Some(replayed) =
                replay::<pb::AreaUnlockRsp>(&mut tx, ctx.player, ctx.request_key).await?
            {
                return Ok((
                    replayed.area.unwrap_or_else(|| {
                        area_wire(&existing.unwrap_or(AreaRow {
                            area_id,
                            state: target_state,
                            level: 1,
                        }))
                    }),
                    GrantOutcome::default(),
                    crate::progress_engine::Delta::default(),
                ));
            }
            if let Some(row) = existing {
                return Ok((
                    area_wire(&row),
                    GrantOutcome::default(),
                    crate::progress_engine::Delta::default(),
                ));
            }
        }
        ctx.catalog
            .area_data_entry(area_id)
            .ok_or(StoreError::MissingConfig)?;
        let newly_unlocked = target_state == 1 && existing.as_ref().is_none_or(|e| e.state != 1);
        let mut row = existing.unwrap_or(AreaRow {
            area_id,
            state: target_state,
            level: 1,
        });
        row.state = target_state;
        row.level = row.level.max(1);
        tx.upsert_area(ctx.player, &row).await?;

        let scene_id = ctx.catalog.scene_id_for_area(area_id);
        let mut facts = Vec::new();
        if newly_unlocked && let Some(scene_id) = scene_id {
            facts.push(ProgressEvent::AreaUnlocked { scene_id, area_id });
            facts.push(ProgressEvent::ExplorePointRecorded {
                scene_id,
                point_key: format!("area:{area_id}"),
            });
        }
        let delta = crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, facts).await?;
        let area_data = area_wire(&row);
        let bytes = if target_state == 0 {
            pb::AreaCloseRsp {
                status: OK,
                area: Some(area_data.clone()),
            }
            .encode_to_vec()
        } else {
            pb::AreaUnlockRsp {
                status: OK,
                area: Some(area_data.clone()),
            }
            .encode_to_vec()
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, bytes)
            .await?;
        Ok((area_data, GrantOutcome::default(), delta))
    }
    .await;
    match finish(tx, res).await {
        Ok((area_data, grant, delta)) => {
            let reply = if target_state == 0 {
                OutboundCommand::message(
                    rsp_id,
                    OK,
                    &pb::AreaCloseRsp {
                        status: OK,
                        area: Some(area_data),
                    },
                )
            } else {
                OutboundCommand::message(
                    rsp_id,
                    OK,
                    &pb::AreaUnlockRsp {
                        status: OK,
                        area: Some(area_data),
                    },
                )
            };
            let mut out = HandlerOutput::reply(reply);
            if !grant.details.is_empty()
                || !grant.pack_items.is_empty()
                || grant.player_level_exp.is_some()
            {
                push_grant_notices(&mut out, &grant);
            }
            crate::progress_engine::publish(&mut out, delta);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            let reply = if target_state == 0 {
                OutboundCommand::message(
                    rsp_id,
                    code,
                    &pb::AreaCloseRsp {
                        status: code,
                        area: None,
                    },
                )
            } else {
                OutboundCommand::message(
                    rsp_id,
                    code,
                    &pb::AreaUnlockRsp {
                        status: code,
                        area: None,
                    },
                )
            };
            Ok(HandlerOutput::reply(reply))
        }
    }
}

async fn handle_area_level_up<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::AreaLevelUpReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if let Some(rsp) = recorded::<pb::AreaLevelUpRsp>(
            &mut tx,
            ctx.player,
            ctx.request_key,
            "area_level_up",
            &payload,
        )
        .await?
        {
            return Ok((
                rsp,
                GrantOutcome::default(),
                crate::progress_engine::Delta::default(),
                true,
            ));
        }
        let mut row = tx
            .load_area(ctx.player, req.area_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if row.state != 1 {
            return Err(DomainError::NotEligible.into());
        }
        let cur_level = row.level.max(1);
        let next_level = cur_level.saturating_add(1);
        let entry = ctx
            .catalog
            .area_level_entry(req.area_id, next_level)
            .ok_or(DomainError::MaxLevelReached)?;
        for aid in ctx
            .catalog
            .area_level_mission_achieves(req.area_id, cur_level)
        {
            if !crate::progress_engine::is_achieve_satisfied(
                &mut tx,
                ctx.catalog,
                ctx.player,
                aid,
                crate::progress_engine::AchieveCheckWindow::Permanent,
            )
            .await?
            {
                return Err(DomainError::NotEligible.into());
            }
        }
        row.level = next_level;
        tx.upsert_area(ctx.player, &row).await?;
        let mut grant = GrantOutcome::default();
        if let Some(reward_id) = u32_field(entry, "reward_i_d").filter(|&r| r != 0) {
            let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
            if let Some(items) =
                resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv).await?
            {
                grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
            }
        }
        let mut events = vec![ProgressEvent::AreaLeveledUp {
            area_id: req.area_id,
            level: next_level,
        }];
        events.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let mut achieves = Vec::new();
        for aid in ctx
            .catalog
            .area_level_mission_achieves(req.area_id, next_level)
        {
            let count = crate::progress_engine::effective_achieve_count(
                &mut tx,
                ctx.catalog,
                ctx.player,
                aid,
                crate::progress_engine::AchieveCheckWindow::Permanent,
            )
            .await?;
            achieves.push(pb::Achieve {
                achieve_id: aid,
                count,
            });
        }
        let rsp = pb::AreaLevelUpRsp {
            status: OK,
            area: Some(area_wire(&row)),
            items: grant.details.clone(),
            achieves,
        };
        let rsp = record(&mut tx, ctx.player, ctx.request_key, rsp).await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, is_replay)) => {
            let mut out =
                HandlerOutput::reply(OutboundCommand::message(cmd::AREA_LEVEL_UP_RSP, OK, &rsp));
            if !is_replay {
                push_grant_notices(&mut out, &grant);
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::AREA_LEVEL_UP_RSP,
                code,
                &pb::AreaLevelUpRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_area_achieves<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: ExplorationReader + UnitOfWork,
    for<'a> S::Transaction<'a>: ProgressionRepository,
{
    let req: pb::AreaAchieveListReq = decode(raw)?;
    if ctx.catalog.area_data_entry(req.area_id).is_none() {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::AREA_ACHIEVE_LIST_RSP,
            pb::StatusCode::CfgNotFound as i32,
            &pb::AreaAchieveListRsp {
                status: pb::StatusCode::CfgNotFound as i32,
                area_id: req.area_id,
                achieves: Vec::new(),
            },
        )));
    }
    let ids = ctx.catalog.area_mission_achieves(req.area_id);
    let mut tx = ctx.store.begin().await?;
    let mut achieves = Vec::with_capacity(ids.len());
    for id in ids {
        let count = crate::progress_engine::effective_achieve_count(
            &mut tx,
            ctx.catalog,
            ctx.player,
            id,
            crate::progress_engine::AchieveCheckWindow::Permanent,
        )
        .await?;
        achieves.push(pb::Achieve {
            achieve_id: id,
            count,
        });
    }
    tx.rollback().await?;
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::AREA_ACHIEVE_LIST_RSP,
        OK,
        &pb::AreaAchieveListRsp {
            status: OK,
            area_id: req.area_id,
            achieves,
        },
    )))
}

async fn handle_voice_region<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::CollectVoiceRegionReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        // C07: Short-circuit replays immediately so map changes never overwrite recorded scene_id.
        if tx
            .claim(ctx.player, ctx.request_key, "voice_region", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok(());
        }
        ctx.catalog
            .voice_region_row(req.voice_id)
            .ok_or(StoreError::MissingConfig)?;
        // Never overwrite an already-collected voice region's scene_id when triggered from another map.
        if tx
            .load_moon_entry(ctx.player, "voice_region", req.voice_id)
            .await?
            .is_some()
        {
            return Ok(());
        }
        let current_scene = tx.player_scene_id(ctx.player).await?;
        let scene_id = match ctx.catalog.voice_region_scene_id(req.voice_id) {
            Some(expected_scene) if expected_scene != current_scene => {
                return Err(DomainError::NotEligible.into());
            }
            Some(expected_scene) => expected_scene,
            None => current_scene,
        };
        tx.upsert_moon_entry(
            ctx.player,
            "voice_region",
            &MoonEntryRow {
                entry_id: req.voice_id,
                scene_id,
                interacted: true,
                data: json!({}),
            },
        )
        .await
        .map_err(Into::into)
    }
    .await;
    let code = match finish(tx, res).await {
        Ok(()) => OK,
        Err(e) => map_status(&e),
    };
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::COLLECT_VOICE_REGION_RSP,
        code,
        &pb::CollectVoiceRegionRsp {
            status: code,
            voice_id: req.voice_id,
        },
    )))
}

/// MoonStone collect: grants persisted state & reward + `PackNotice` ONLY.
/// Never emits `2580 CollectMoonInfoUpdateNotice` during collection so the animation does not break.
async fn handle_collect_moon<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::CollectMoonReq = decode(raw)?;
    if req.moon_id == 0 {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::COLLECT_MOON_RSP,
            BAD_REQ,
            &pb::CollectMoonRsp {
                status: BAD_REQ,
                moon_id: req.moon_id,
                rewards: Vec::new(),
            },
        )));
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "collect_moon", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((GrantOutcome::default(), Default::default()));
        }
        if tx
            .load_moon_entry(ctx.player, "moon", req.moon_id)
            .await?
            .is_some()
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let scene_id = tx.player_scene_id(ctx.player).await?;
        // C03: Validate Moon Piece ID (collection type 10) and scene BEFORE writing or paying.
        if !ctx
            .catalog
            .validate_moon_in_scene(10, req.moon_id, scene_id)
        {
            return Err(DomainError::NotEligible.into());
        }
        let reward_id = ctx
            .catalog
            .global_config_u32("MoonStone_ChangeReward")
            .filter(|&r| r != 0)
            .ok_or(StoreError::MissingConfig)?;
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let items = resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
            .await?
            .ok_or(StoreError::MissingConfig)?;
        tx.upsert_moon_entry(
            ctx.player,
            "moon",
            &MoonEntryRow {
                entry_id: req.moon_id,
                scene_id,
                interacted: true,
                data: json!({}),
            },
        )
        .await?;
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        Ok((grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::COLLECT_MOON_RSP,
                OK,
                &pb::CollectMoonRsp {
                    status: OK,
                    moon_id: req.moon_id,
                    rewards: grant.details.clone(),
                },
            ));
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::COLLECT_MOON_RSP,
                code,
                &pb::CollectMoonRsp {
                    status: code,
                    moon_id: req.moon_id,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

/// How many passing miracles a scene shows a day. The game has the places but neither a number nor a
/// period, so three a day, changing with the game day, is the project owner's choice (28/12/2026).
const MIRACLES_A_DAY: usize = 3;

/// Today's miracles that nobody has touched yet. One touched today keeps its place among the three,
/// so touching it does not bring a fourth.
fn miracles_of_the_day(
    catalog: &Catalog,
    scene_id: u32,
    today: i64,
    touched: &[MoonEntryRow],
) -> Vec<u32> {
    let touched: BTreeMap<u32, bool> = touched
        .iter()
        .map(|moon| (moon.entry_id, moon.data["day"] == today))
        .collect();
    catalog
        .passing_miracles(scene_id, today)
        .into_iter()
        .filter(|id| touched.get(id).copied().unwrap_or(true))
        .take(MIRACLES_A_DAY)
        .filter(|id| !touched.contains_key(id))
        .collect()
}

/// The client asks on entering a scene, and again after `CollectMoonInfoUpdateNotice`. A touched
/// miracle stays on the list: its small moons can only be picked up while it is there.
async fn handle_get_collect_moon_info<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    today: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: ExplorationReader + UnitOfWork,
{
    let req: pb::GetCollectMoonInfoReq = decode(raw)?;
    let (moons, emotions) = ctx.store.load_moon_info(ctx.player, req.scene_id).await?;
    let passing = miracles_of_the_day(ctx.catalog, req.scene_id, today, &emotions);
    let emotion_moons = emotions
        .into_iter()
        .map(|e| pb::EmotionMoonInfo {
            moon_id: e.entry_id,
            interacted: e.interacted,
        })
        .chain(passing.into_iter().map(|moon_id| pb::EmotionMoonInfo {
            moon_id,
            interacted: false,
        }))
        .collect();
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::GET_COLLECT_MOON_INFO_RSP,
        OK,
        &pb::GetCollectMoonInfoRsp {
            status: OK,
            scene_id: req.scene_id,
            collected_moon_ids: moons,
            emotion_moons,
        },
    )))
}

/// Touching a miracle pays nothing by itself: it sets its small moons free, and each of those pays when
/// it is picked up (`CollectionBigMoonController.OnCollectCoroutine`).
async fn handle_emotion_moon<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    today: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::EmotionMoonInteractReq = decode(raw)?;
    if req.emotion_moon_id == 0 {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::EMOTION_MOON_INTERACT_RSP,
            BAD_REQ,
            &pb::EmotionMoonInteractRsp {
                status: BAD_REQ,
                info: None,
            },
        )));
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "emotion_moon", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok(pb::EmotionMoonInfo {
                moon_id: req.emotion_moon_id,
                interacted: true,
            });
        }
        let scene_id = tx.player_scene_id(ctx.player).await?;
        // C03: Validate Emotion Moon ID (collection type 11) and scene BEFORE writing.
        if !ctx
            .catalog
            .validate_moon_in_scene(11, req.emotion_moon_id, scene_id)
        {
            return Err(DomainError::NotEligible.into());
        }
        let known = tx
            .load_moon_entry(ctx.player, "emotion_moon", req.emotion_moon_id)
            .await?;
        if known.is_none() {
            tx.upsert_moon_entry(
                ctx.player,
                "emotion_moon",
                &MoonEntryRow {
                    entry_id: req.emotion_moon_id,
                    scene_id,
                    interacted: true,
                    data: json!({ "day": today }),
                },
            )
            .await?;
        }
        Ok(pb::EmotionMoonInfo {
            moon_id: req.emotion_moon_id,
            interacted: true,
        })
    }
    .await;
    match finish(tx, res).await {
        Ok(info) => Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::EMOTION_MOON_INTERACT_RSP,
            OK,
            &pb::EmotionMoonInteractRsp {
                status: OK,
                info: Some(info),
            },
        ))),
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::EMOTION_MOON_INTERACT_RSP,
                code,
                &pb::EmotionMoonInteractRsp {
                    status: code,
                    info: None,
                },
            )))
        }
    }
}

async fn handle_place_moon_spot<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::PlaceMoonSpotReq = decode(raw)?;
    let Some(mut data) = req.data else {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::PLACE_MOON_SPOT_RSP,
            BAD_REQ,
            &pb::PlaceMoonSpotRsp { status: BAD_REQ },
        )));
    };
    let op_place = pb::MoonSpotOperateType::OperateTypePlace as i32;
    let op_remove = pb::MoonSpotOperateType::OperateTypeRemove as i32;
    let op_move = pb::MoonSpotOperateType::OperateTypeMove as i32;
    if !matches!(req.operate, o if o == op_place || o == op_remove || o == op_move)
        || (req.operate == op_place && data.id == 0)
    {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::PLACE_MOON_SPOT_RSP,
            BAD_REQ,
            &pb::PlaceMoonSpotRsp { status: BAD_REQ },
        )));
    }
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::PlaceMoonSpotNotice, ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "place_moon_spot", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        let pos_v = data.pos.unwrap_or_default();
        let rot_v = data.rot.unwrap_or_default();
        if req.operate != op_remove {
            validate_moon_spot_pos(
                [pos_v.x as f32, pos_v.y as f32, pos_v.z as f32],
                [rot_v.x as f32, rot_v.y as f32, rot_v.z as f32],
            )?;
        }
        let scene_id = ctx.room.scene_id;
        let channel_id = ctx.room.channel_id;
        tx.prune_expired_moon_spots_tx(scene_id, channel_id, now_secs)
            .await?;
        if req.operate == op_remove {
            if data.instance_id == 0
                || !tx
                    .delete_moon_spot_tx(ctx.player, scene_id, channel_id, data.instance_id)
                    .await?
            {
                return Err(DomainError::NotEligible.into());
            }
        } else if req.operate == op_move {
            if data.instance_id == 0
                || !tx
                    .move_moon_spot_tx(
                        ctx.player,
                        scene_id,
                        channel_id,
                        data.instance_id,
                        [pos_v.x, pos_v.y, pos_v.z],
                        i32::try_from(pos_v.decimal_places).unwrap_or(2),
                        [rot_v.x, rot_v.y, rot_v.z],
                        i32::try_from(rot_v.decimal_places).unwrap_or(2),
                    )
                    .await?
            {
                return Err(DomainError::NotEligible.into());
            }
        } else {
            let (recycle_secs, _radius) = ctx
                .catalog
                .moon_spot_config(data.id)
                .ok_or(StoreError::MissingConfig)?;
            let existing = tx
                .list_player_moon_spots_in_room_tx(ctx.player, scene_id, channel_id, now_secs)
                .await?;
            if existing.len()
                >= lh_domain::companions::CompanionsLocalRules::MOON_SPOT_MAX_PER_ROOM_V1
            {
                return Err(DomainError::LimitReached.into());
            }
            if data.instance_id != 0 && existing.iter().any(|s| s.instance_id == data.instance_id) {
                return Err(DomainError::AlreadyClaimed.into());
            }
            let expire_time = if recycle_secs > 0 {
                now_secs.saturating_add(recycle_secs)
            } else {
                0
            };
            let row = MoonSpotRow {
                player_id: ctx.player.0,
                scene_id,
                channel_id,
                spot_id: data.id,
                instance_id: data.instance_id,
                pos_x: pos_v.x,
                pos_y: pos_v.y,
                pos_z: pos_v.z,
                pos_dp: i32::try_from(pos_v.decimal_places).unwrap_or(2),
                rot_x: rot_v.x,
                rot_y: rot_v.y,
                rot_z: rot_v.z,
                rot_dp: i32::try_from(rot_v.decimal_places).unwrap_or(2),
                create_time: now_secs,
                expire_time,
            };
            let assigned = tx.upsert_moon_spot_tx(&row).await?;
            data.instance_id = assigned;
            data.create_time = now_secs;
        }
        let notice = pb::PlaceMoonSpotNotice {
            status: OK,
            operate: req.operate,
            data: Some(data),
            player_id: ctx.player.0,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, notice.encode_to_vec())
            .await?;
        Ok(notice)
    }
    .await;
    match finish(tx, res).await {
        Ok(notice) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::PLACE_MOON_SPOT_RSP,
                OK,
                &pb::PlaceMoonSpotRsp { status: OK },
            ));
            out.push_notice(cmd::PLACE_MOON_SPOT_NOTICE, notice.encode_to_vec());
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::PLACE_MOON_SPOT_RSP,
                code,
                &pb::PlaceMoonSpotRsp { status: code },
            )))
        }
    }
}

fn treasure_dig_seed(
    player: PlayerId,
    request_key: &str,
    treasure_id: u32,
    shovel_id: u32,
    now: i64,
) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for b in player
        .0
        .to_le_bytes()
        .into_iter()
        .chain(treasure_id.to_le_bytes())
        .chain(shovel_id.to_le_bytes())
        .chain(now.to_le_bytes())
        .chain(request_key.bytes())
    {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    lh_catalog::reward_entropy(h, 0)
}

async fn handle_treasure_dig<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::TreasureDigReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::TreasureDigRsp,
            GrantOutcome,
            crate::progress_engine::Delta,
            bool,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "treasure_dig", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, GrantOutcome::default(), Default::default(), true));
        }
        // The client names the map by its own number (`GatheringSystem.ReqTreasureDig`).
        let map = tx
            .treasure_maps(ctx.player)
            .await?
            .into_iter()
            .find(|map| map.instance_id == req.treasure_id)
            .ok_or(DomainError::InsufficientItems)?;
        let shovels = ctx.catalog.shovels();
        let mut owned_shovel: Option<lh_catalog::ShovelTemplate> = None;
        for shovel in shovels {
            let owned = tx.stackable_balance(ctx.player, shovel.item_id).await? > 0
                || tx.owns_reward_item(ctx.player, shovel.item_id).await?;
            if owned {
                let replace = owned_shovel.as_ref().is_none_or(|cur| {
                    (
                        shovel.success_rate,
                        std::cmp::Reverse(shovel.excavate_time),
                        shovel.id,
                    ) > (
                        cur.success_rate,
                        std::cmp::Reverse(cur.excavate_time),
                        cur.id,
                    )
                });
                if replace {
                    owned_shovel = Some(shovel);
                }
            }
        }
        let Some(shovel) = owned_shovel else {
            return Err(DomainError::NotEligible.into());
        };
        if shovel.excavate_time > 0 {
            let last = tx.treasure_dig_last_time(ctx.player, shovel.id).await?;
            if last > 0 && now < last.saturating_add(i64::from(shovel.excavate_time)) {
                return Err(DomainError::LimitReached.into());
            }
        }
        tx.save_treasure_dig_time(ctx.player, shovel.id, now)
            .await?;
        let seed = treasure_dig_seed(ctx.player, ctx.request_key, req.treasure_id, shovel.id, now);
        let success = evaluate_treasure_dig_v1(shovel.success_rate, seed);
        // A used map stays in the handbook.
        tx.record_collected_item(ctx.player, map.item_id).await?;
        // Every dig uses up its map, also when nothing is found: the client removes the map from
        // the bag after any answer (`GatheringSystem.OnTreasureDigRsp`).
        spend_stackable(&mut tx, ctx.player, map.item_id, 1).await?;
        tx.remove_treasure_map(ctx.player, map.instance_id).await?;
        let (level, _) = tx.player_level_and_exp(ctx.player).await?;
        let (item_id, count) =
            crate::treasure_maps::dig_find(ctx.catalog, map.item_id, success, level, seed)
                .ok_or(StoreError::MissingConfig)?;
        let grant = settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            SettlementPlan {
                source: RewardSource::TreasureDig {
                    treasure_id: map.item_id,
                    shovel_id: shovel.id,
                },
                trigger: CostTrigger::TreasureDig,
                delivery: Delivery::Inventory,
                cost: None,
            },
            &[PendingChestItem {
                item_id,
                count,
                gear: None,
            }],
            &mut crate::handlers::item_ops::InventoryDebits::default(),
        )
        .await?;
        let progress = crate::progress_engine::consume(
            &mut tx,
            ctx,
            ctx.request_key,
            vec![ProgressEvent::ItemReceived {
                item_id,
                quantity: count,
            }],
        )
        .await?;
        let rsp = pb::TreasureDigRsp {
            status: OK,
            treasure_id: req.treasure_id,
            rewards: grant.details.clone(),
            success,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, grant, progress, false))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress, replayed)) => {
            let mut out =
                HandlerOutput::reply(OutboundCommand::message(cmd::TREASURE_DIG_RSP, OK, &rsp));
            if !replayed {
                push_grant_notices(&mut out, &grant);
                crate::progress_engine::publish(&mut out, progress);
            }
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_DIG_RSP,
                code,
                &pb::TreasureDigRsp {
                    status: code,
                    treasure_id: req.treasure_id,
                    rewards: Vec::new(),
                    success: false,
                },
            )))
        }
    }
}

async fn handle_treasure_illus_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::TreasureIllustrationRewardReq = decode(raw)?;
    let kind = crate::archaeology::category(req.archaeology_type).map(|(_, table)| table);
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = crate::handlers::item_ops::InventoryDebits::default();
    let res = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "treasure_illus_reward",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        let kind = kind.ok_or(DomainError::InvalidInput)?;
        let reward_id = ctx
            .catalog
            .archaeology_collection_reward(req.archaeology_type, req.id)
            .ok_or(StoreError::MissingConfig)?;
        let evidence = tx.archaeology_evidence(ctx.player).await?;
        // Fragments are used up, as the client itself takes them off its bag after the reply. No
        // message can tell it which furniture was claimed, only the fragments left decide whether
        // the button shows, so furniture is an exchange that works again with enough fragments.
        let recipe = crate::archaeology::recipe(ctx.catalog, req.archaeology_type, req.id);
        let exchange = req.archaeology_type == 3 && !recipe.is_empty();
        let assembled = !recipe.is_empty() && evidence.holds(&recipe);
        let owned = !exchange && evidence.owns_entry(ctx.catalog, req.archaeology_type, req.id);
        if !assembled && !owned {
            return Err(DomainError::NotEligible.into());
        }
        let first = tx
            .insert_treasure_illustration(ctx.player, req.archaeology_type, kind, req.id)
            .await?;
        if !first && !exchange {
            return Err(DomainError::AlreadyClaimed.into());
        }
        if assembled {
            for (fragment, count) in recipe {
                debits
                    .spend(&mut tx, ctx.player, fragment, i64::from(count))
                    .await?;
            }
        }
        let grant =
            settle_progress_reward(&mut tx, ctx.catalog, ctx.player, req.id, reward_id).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::TreasureIllustrationRewardRsp {
            status: OK,
            archaeology_type: req.archaeology_type,
            id: req.id,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
                OK,
                &rsp,
            ));
            if let Some(grant) = grant {
                debits.push_with_grants(&mut out, ctx.catalog, grant);
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::TREASURE_ILLUSTRATION_REWARD_RSP,
                code,
                &pb::TreasureIllustrationRewardRsp {
                    status: code,
                    archaeology_type: req.archaeology_type,
                    id: req.id,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_treasure_achieve_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::GetTreasureAchieveRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "treasure_achieve_reward",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        let reward_id = ctx
            .catalog
            .archaeology_achieve_reward(req.archaeology_type, req.achieve_id)
            .ok_or(StoreError::MissingConfig)?;
        let evidence = tx.archaeology_evidence(ctx.player).await?;
        crate::progress_engine::require_count(
            ctx.catalog,
            req.achieve_id,
            evidence.progress(ctx.catalog, req.archaeology_type, req.achieve_id),
        )?;
        if !tx
            .insert_treasure_illustration(
                ctx.player,
                req.archaeology_type,
                "achieve",
                req.achieve_id,
            )
            .await?
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant =
            settle_progress_reward(&mut tx, ctx.catalog, ctx.player, req.achieve_id, reward_id)
                .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::GetTreasureAchieveRewardRsp {
            status: OK,
            items: grant.details.clone(),
            rewarded_achieve_ids: tx
                .list_rewarded_treasure_achieves(ctx.player, req.archaeology_type)
                .await?,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::GET_TREASURE_ACHIEVE_REWARD_RSP,
                OK,
                &rsp,
            ));
            if let Some(grant) = grant {
                push_grant_notices(&mut out, &grant);
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::GET_TREASURE_ACHIEVE_REWARD_RSP,
                code,
                &pb::GetTreasureAchieveRewardRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

/// The result screen always asks for the reward with game coins (`UIGomokuSystem.ShowResultView`):
/// it offers pool 6003 for a win and 6002 for a loss, once for each coin, for at most three coins.
/// Leaving without the reward sends nothing.
const GOMOKU_COINS: i64 = 3;
const GOMOKU_LOSS_REWARD: u32 = 6002;
const GOMOKU_WIN_REWARD: u32 = 6003;

async fn handle_gomoku<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: ExplorationRepository,
{
    let req: pb::GomokuSinglePlayerRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let mut debits = crate::handlers::item_ops::InventoryDebits::default();
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "gomoku_single", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, GrantOutcome::default(), Default::default()));
        }
        let is_self_win = check_gomoku_win(&req.board, req.self_, req.last_row, req.last_col)?;
        let mut grant = GrantOutcome::default();
        if req.is_use_game_coin {
            let owned = tx.stackable_balance(ctx.player, ITEM_GAME_COIN).await?;
            let coins = owned.min(GOMOKU_COINS);
            if coins <= 0 {
                return Err(DomainError::InsufficientItems.into());
            }
            let pool = if is_self_win {
                GOMOKU_WIN_REWARD
            } else {
                GOMOKU_LOSS_REWARD
            };
            let (level, _) = tx.player_level_and_exp(ctx.player).await?;
            let mut items = resolve_reward(&mut tx, ctx.catalog, ctx.player, pool, level)
                .await?
                .ok_or(StoreError::MissingConfig)?;
            for (_, count) in &mut items {
                *count = count.saturating_mul(coins as u32);
            }
            debits
                .spend(&mut tx, ctx.player, ITEM_GAME_COIN, coins)
                .await?;
            grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
        }
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let response = pb::GomokuSinglePlayerRewardRsp {
            status: OK,
            is_self_win,
            items: grant.details.clone(),
            ..Default::default()
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, response.encode_to_vec())
            .await?;
        Ok((response, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::GOMOKU_SINGLE_PLAYER_REWARD_RSP,
                OK,
                &response,
            ));
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::GOMOKU_SINGLE_PLAYER_REWARD_RSP,
                code,
                &pb::GomokuSinglePlayerRewardRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

fn area_wire(row: &AreaRow) -> pb::AreaData {
    pb::AreaData {
        area_id: row.area_id,
        area_state: row.state,
        level: row.level.max(1),
        items: Vec::new(),
    }
}

fn u32_field(value: &Value, key: &str) -> Option<u32> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
}

fn decode<M: Message + Default>(bytes: &[u8]) -> Result<M, ServiceError> {
    M::decode(bytes).map_err(|_| StoreError::InvalidSceneRequest.into())
}

#[cfg(test)]
mod world_reward_tests {
    use super::*;

    #[test]
    fn expiry_and_collection_have_distinct_lifetimes() {
        let mut roll = WorldChestRoll {
            kind: WorldRewardKind::Encounter,
            source_id: 1001,
            box_id: 300000,
            pool: None,
            rule: WorldLootRule::WorldFallbackV1,
            seed: 41,
            channel_id: 1,
            reward_day: 0,
            phase: WorldChestPhase::Staged,
            disappear_seconds: 5,
            disappear_at: None,
        };
        roll.phase = WorldChestPhase::Staged;
        assert_eq!(roll.phase_at(179, 180), WorldChestPhase::Staged);
        assert_eq!(roll.phase_at(180, 180), WorldChestPhase::Staged);
        for phase in [WorldChestPhase::Opened, WorldChestPhase::PartiallyCollected] {
            roll.phase = phase;
            assert_eq!(roll.phase_at(179, 180), phase);
            assert_eq!(roll.phase_at(180, 180), WorldChestPhase::Expired);
        }
        roll.phase = WorldChestPhase::Collected;
        roll.disappear_at = Some(182);
        assert_eq!(roll.phase_at(181, 180), WorldChestPhase::Collected);
        assert_eq!(roll.phase_at(182, 180), WorldChestPhase::Collected);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn hidden_chest_preview_uses_the_outfit_oneof() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        assert_eq!(
            resolve_treasure_box(&catalog, 1, 0, 0, 7).unwrap(),
            (1, 7, 101008)
        );
        assert!(catalog.hidden_chest(101008));
        let item = PendingChestItem {
            item_id: 4200282,
            count: 1,
            gear: None,
        };
        let preview = pending_item_to_detail(&catalog, &item);
        assert_eq!(
            preview.pack_type,
            pb::item_detail::PackType::TempStorageArea as i32
        );
        let Some(pb::item_info::Item::Outfit(outfit)) = preview.main_item.unwrap().item else {
            panic!("fashion preview missing");
        };
        assert_eq!(outfit.outfit_id, 4200282);
        assert!(outfit.dye_schemes[0].is_un_lock);
    }

    #[test]
    #[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
    fn pinned_world_sources_and_challenge_boundaries() {
        let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&path).unwrap();
        assert_eq!(
            catalog
                .rows("Dungeon", "dungeon")
                .iter()
                .filter(|row| u32_field(row, "i_d").is_some_and(|id| catalog.dungeon_is_abyss(id)))
                .count(),
            204
        );
        assert_eq!(catalog.encounter_treasure_box_disappear(300_000), (180, 5));
        assert_eq!(catalog.dungeon_coin_pool(21105, 0), None);
        assert!(catalog.dungeon_coin_placement(21105, 0).is_some());
        assert_eq!(catalog.dungeon_coin_pool(21105, 99), None);
        assert_eq!(catalog.dungeon_coin_pool(11101, 0), None);
        assert_eq!(
            catalog.global_config_u32("RiddleTreasureLimitCountEveryDay"),
            Some(10)
        );
        assert!(catalog.reward_items(3, 50).is_none());
        let cfg = catalog.challenge_row(400001).unwrap();
        let timers =
            ["star_timer1", "star_timer2", "star_timer3"].map(|key| u32_field(cfg, key).unwrap());
        for (ms, stars) in [
            (2126, 3),
            (4999, 3),
            (5000, 3),
            (5001, 2),
            (9999, 2),
            (10000, 2),
            (10001, 1),
        ] {
            assert_eq!(
                compute_challenge_stars(ChallengeDurationMs::from_wire(ms), timers),
                stars
            );
        }
        let cfg = catalog.riddle_row(400001).unwrap();
        assert_eq!(
            (
                u32_field(cfg, "reward_pool_i_d"),
                u32_field(cfg, "repeat_reward_pool_i_d")
            ),
            (Some(2001), Some(2002))
        );
    }

    #[test]
    fn c04_effective_challenge_duration_floors_to_server_elapsed_and_isolates_clock_id() {
        // Client reports 500ms, server observed 8_500ms elapsed since START -> floor to 8_500ms.
        assert_eq!(
            effective_challenge_duration(500, Some(10_000), 18_500).wire(),
            8_500
        );
        // Client reports 9_000ms, server observed 8_500ms -> keep client's larger duration.
        assert_eq!(
            effective_challenge_duration(9_000, Some(10_000), 18_500).wire(),
            9_000
        );
        // Missing START tick (e.g. legacy direct FINISH or restart with new clock_id) -> keep client time.
        assert_eq!(
            effective_challenge_duration(1_234, None, 18_500).wire(),
            1_234
        );
        // Clock epoch scoping ensures a restart (different clock_id) does not reuse stale ticks.
        let k_old: ChallengeStartKey = (1, 42, 5, 400_001);
        let k_new: ChallengeStartKey = (2, 42, 5, 400_001);
        {
            let mut starts = challenge_starts().lock().unwrap();
            starts.insert(k_old, 10_000);
            assert_eq!(starts.get(&k_old).copied(), Some(10_000));
            assert_eq!(starts.get(&k_new).copied(), None);
            starts.remove(&k_old);
        }
    }
}
