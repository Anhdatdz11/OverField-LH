use crate::handlers::item_ops::resolve_reward;
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        exploration::{ExplorationRepository, WorldChestSource, WorldRewardKind, stage_world_box},
        item_ops::{
            BatchInventoryRepository, FAIL, GrantOutcome, InventoryDebits, OK, grant_items,
            map_status, push_grant_notices,
        },
        progression::ProgressionRepository,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, NoticeSink, OutboundCommand, Repository,
        StoreError, SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, entry_plan, replay_run, scale_cost, settle_in_tx},
};
use lh_domain::{
    DomainError,
    combat::{
        BATTLE_STATE_FINISH, DungeonPhase, compute_dungeon_stars_ms, validate_abyss_team,
        validate_battle_transition,
    },
};
use lh_domain::{
    progress_fact::ProgressEvent,
    scene::{ScenePose, SceneRoom},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{CombatTick, DurationMs, MsgId, PlayerId};
use prost::Message;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
};

mod boss_rush;
pub use boss_rush::{refresh_season, send_season_rewards_tx};

pub struct CombatAndDungeon;

#[derive(Clone, Debug, Default)]
pub struct DungeonRow {
    pub dungeon_id: u32,
    pub all_task_finished: bool,
    pub enter_times: u32,
    pub exit_times: u32,
    pub finish_times: u32,
    pub last_finish_time: i64,
    pub last_duration_ms: Option<DurationMs>,
    pub best_duration_ms: Option<DurationMs>,
    pub last_enter_time: i64,
    pub task_finish_reward: i32,
    pub star_reward: i32,
    pub best_star: u32,
    pub coins: Vec<u32>,
    pub monsters: Vec<u32>,
    pub char1: u32,
    pub char2: u32,
    pub char3: u32,
    pub pos: Option<[i32; 4]>,
    pub rot: Option<[i32; 4]>,
    pub is_open_secret_box: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ActiveDungeonRow {
    pub run_id: Option<String>,
    pub chest_fee_paid: bool,
    pub dungeon_id: u32,
    pub started_at: i64,
    pub start_operate_at: i64,
    pub char1: u32,
    pub char2: u32,
    pub char3: u32,
    pub dead_chars: Vec<u32>,
    pub pending_drops: Vec<u32>,
    pub anchor: Option<CombatTick>,
    pub elapsed_ms: DurationMs,
    pub phase: DungeonPhase,
    pub return_point: Option<DungeonReturnPoint>,
    pub part: u8,
    pub bonus_type: i32,
    pub season_id: u32,
    pub alt_team: [u32; 3],
    pub reward_rate: u32,
    pub dungeon_finish_granted_pool: Option<u32>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct DungeonReturnPoint {
    scene_id: u32,
    channel_id: u32,
    channel_label: u32,
    owner: Option<u32>,
    position: Option<[f64; 3]>,
    yaw: Option<f64>,
    pub active_character: Option<u32>,
}

impl DungeonReturnPoint {
    pub fn new(room: SceneRoom, pose: ScenePose, active_character: Option<u32>) -> Self {
        Self {
            scene_id: room.scene_id,
            channel_id: room.channel_id,
            channel_label: room.channel_label,
            owner: room.garden_owner.map(|id| id.0),
            position: pose.position(),
            yaw: pose.yaw(),
            active_character,
        }
    }

    pub fn room(self) -> SceneRoom {
        SceneRoom {
            scene_id: self.scene_id,
            channel_id: self.channel_id,
            channel_label: self.channel_label,
            garden_owner: self.owner.map(PlayerId),
        }
    }

    pub fn pose(self) -> ScenePose {
        ScenePose::new(self.position, self.yaw).unwrap_or_default()
    }
}

impl ActiveDungeonRow {
    fn freeze_segment(&mut self, now: CombatTick) -> Result<(), DomainError> {
        let anchor = self.anchor.take().ok_or(DomainError::NotEligible)?;
        let elapsed = now.duration_since(anchor).ok_or(DomainError::NotEligible)?;
        self.elapsed_ms = self.elapsed_ms.saturating_add(elapsed);
        Ok(())
    }

    fn fighters(&self) -> Vec<u32> {
        [self.char1, self.char2, self.char3]
            .into_iter()
            .filter(|&id| id != 0)
            .collect()
    }

    pub fn team_wire(&self, catalog: &lh_catalog::Catalog) -> pb::SceneTeam {
        scene_team_wire(
            catalog,
            self.dungeon_id,
            [self.char1, self.char2, self.char3],
            &self.dead_chars,
        )
    }
}

#[derive(Clone, Debug, Default)]
pub struct EncounterRow {
    pub encounter_id: u32,
    pub state: i32,
    pub box_id: u32,
}

#[derive(Clone, Debug, Default)]
pub struct FlagBattleRow {
    pub battle_id: u32,
    pub mission_type: i32,
    pub state: i32,
    pub finish_times: u32,
    pub voice_id: u32,
}

#[derive(Clone, Debug, Default)]
pub struct AbyssEntryRow {
    pub season_id: u32,
    pub bonus_type: i32,
    pub dungeon_id: u32,
    pub team_index: u32,
    pub char1: u32,
    pub char2: u32,
    pub char3: u32,
    pub alt_char1: u32,
    pub alt_char2: u32,
    pub alt_char3: u32,
    pub best_star: u32,
    pub finish_time: u32,
    pub is_challenge: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BossRushStageRecord {
    pub stage_index: i32,
    pub best_score: u64,
    pub is_passed: bool,
    pub total_score: u64,
    pub total_damage_hp: u64,
    pub total_consume_time: i64,
    pub characters: Vec<u32>,
    #[serde(default)]
    pub teams: Vec<BossRushTeamRecord>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BossRushTeamRecord {
    pub characters: Vec<u32>,
    pub total_damage_hp: u64,
    pub total_consume_time: i64,
}

/// One paid challenge: any number of teams fight the same boss until it falls, the hour is over or
/// the player ends it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BossRushAttempt {
    pub phase: lh_domain::combat::BossRushPhase,
    /// Unix seconds.
    pub ends_at: i64,
    /// What the last team left of the boss, in the client's own ids.
    pub trigger_id: u32,
    pub monsters: Vec<(u32, u32)>,
    /// The record of this stage before the challenge.
    pub previous: Option<BossRushStageRecord>,
    pub dungeon_id: u32,
    pub clock_id: u64,
    pub started_tick: Option<u64>,
    pub pending_characters: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct BossRushStateRow {
    pub season_id: u32,
    pub best_total_score: u64,
    pub total_rank_ratio: u32,
    pub current_stage_index: i32,
    pub battle_start_time: i64,
    pub stages: Vec<BossRushStageRecord>,
    pub used_characters: Vec<u32>,
    pub attempt: BossRushAttempt,
}

#[derive(Clone, Debug)]
pub struct AbyssRankPlayer {
    pub id: PlayerId,
    pub name: String,
    pub level: u32,
    pub head: u32,
}

impl AbyssRankPlayer {
    fn wire(self) -> pb::PlayerBriefInfo {
        pb::PlayerBriefInfo {
            player_id: self.id.0,
            nick_name: self.name,
            level: self.level,
            head: self.head,
            ..Default::default()
        }
    }
}

pub trait CombatDungeonReader: Sync {
    fn abyss_rank_candidates(
        &self,
        season: u32,
    ) -> impl Future<Output = Result<Vec<(AbyssRankPlayer, Vec<AbyssEntryRow>)>, StoreError>> + Send;

    fn load_encounters(
        &self,
        player: PlayerId,
        ids: &[u32],
    ) -> impl Future<Output = Result<Vec<EncounterRow>, StoreError>> + Send;

    fn load_dungeon(
        &self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<Option<DungeonRow>, StoreError>> + Send;

    fn load_all_dungeons(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<DungeonRow>, StoreError>> + Send;

    fn load_achieve_progress(
        &self,
        player: PlayerId,
        ids: &[u32],
    ) -> impl Future<Output = Result<Vec<(u32, u64, bool, bool)>, StoreError>> + Send;

    fn load_abyss_season(
        &self,
        player: PlayerId,
        season_id: u32,
    ) -> impl Future<Output = Result<Vec<AbyssEntryRow>, StoreError>> + Send;

    fn load_abyss_claimed_conditions_for_season(
        &self,
        player: PlayerId,
        season_id: u32,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;

    fn load_abyss_claimed_conditions_in_seasons(
        &self,
        player: PlayerId,
        seasons: &[u32],
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;
}

pub trait CombatDungeonRepository: crate::handlers::progression::ProgressionRepository {
    fn owned_character_ids(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;

    fn player_scene_id(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn reset_dungeon_treasure_boxes(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_flag_battle(
        &mut self,
        player: PlayerId,
        battle_id: u32,
    ) -> impl Future<Output = Result<Option<FlagBattleRow>, StoreError>> + Send;

    fn upsert_flag_battle(
        &mut self,
        player: PlayerId,
        row: &FlagBattleRow,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_encounter_tx(
        &mut self,
        player: PlayerId,
        encounter_id: u32,
    ) -> impl Future<Output = Result<Option<EncounterRow>, StoreError>> + Send;

    fn upsert_encounter(
        &mut self,
        player: PlayerId,
        row: &EncounterRow,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_dungeon_tx(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<Option<DungeonRow>, StoreError>> + Send;

    fn upsert_dungeon(
        &mut self,
        player: PlayerId,
        row: &DungeonRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_active_dungeon(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<ActiveDungeonRow>, StoreError>> + Send;

    fn upsert_active_dungeon(
        &mut self,
        player: PlayerId,
        row: &ActiveDungeonRow,
        now_secs: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn clear_active_dungeon(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_abyss_season_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> impl Future<Output = Result<Vec<AbyssEntryRow>, StoreError>> + Send;

    fn load_abyss_entry_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
        bonus_type: i32,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<Option<AbyssEntryRow>, StoreError>> + Send;

    fn upsert_abyss_entry(
        &mut self,
        player: PlayerId,
        row: &AbyssEntryRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn save_overworld_pose_tx(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        pos: [f64; 3],
        yaw: Option<f64>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn claim_abyss_quest(
        &mut self,
        player: PlayerId,
        season_id: u32,
        condition_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn load_abyss_claimed_conditions(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> impl Future<Output = Result<BTreeSet<u32>, StoreError>> + Send;

    fn load_boss_rush_tx(
        &mut self,
        player: PlayerId,
        season_id: u32,
    ) -> impl Future<Output = Result<BossRushStateRow, StoreError>> + Send;

    fn save_boss_rush(
        &mut self,
        player: PlayerId,
        row: &BossRushStateRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn claim_boss_rush_achieve(
        &mut self,
        player: PlayerId,
        season_id: u32,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn take_dungeon_multi(
        &mut self,
        player: PlayerId,
        dungeon_id: u32,
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn clear_dungeon_multi(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn is_achieve_finished(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for CombatAndDungeon
where
    S: UnitOfWork + CombatDungeonReader,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
        cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
        cmd::BATTLE_ENCOUNTER_INFO_REQ,
        cmd::DUNGEON_REPEAT_ENTER_REQ,
        cmd::DUNGEON_VIEW_REQ,
        cmd::DUNGEON_ENTER_REQ,
        cmd::DUNGEON_EXIT_REQ,
        cmd::DUNGEON_FINISH_REQ,
        cmd::DUNGEON_TASK_FINISH_REWARD_REQ,
        cmd::DUNGEON_STAR_REWARD_REQ,
        cmd::DUNGEON_OPERATE_REQ,
        cmd::DUNGEON_SWEEP_REQ,
        cmd::MONSTER_DEAD_REQ,
        cmd::CHARACTER_DEAD_REQ,
        cmd::ABYSS_FRIEND_RANK_REQ,
        cmd::ABYSS_ALL_SERVER_RANK_REQ,
        cmd::ABYSS_INFO_REQ,
        cmd::ABYSS_QUEST_REWARD_REQ,
        cmd::ABYSS_TEAM_UPDATE_REQ,
        cmd::ABYSS_TEAM_SWITCH_REQ,
        cmd::CHARACTER_REVIVE_REQ,
        cmd::BOSS_RUSH_START_CHALLENGE_REQ,
        cmd::BOSS_RUSH_ENTER_STAGE_REQ,
        cmd::BOSS_RUSH_START_BATTLE_REQ,
        cmd::BOSS_RUSH_LEAVE_STAGE_REQ,
        cmd::BOSS_RUSH_TERMINATE_CHALLENGE_REQ,
        cmd::BOSS_RUSH_QUEST_REWARD_REQ,
        cmd::COLLAPSE_FAIL_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        let now_secs = ctx.clock.unix_seconds();
        match frame.msg_id {
            cmd::FLAG_BATTLE_STATE_UPDATE_REQ => {
                handle_flag_battle(ctx, frame.payload, now_secs).await
            }
            cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ => {
                handle_encounter_update(ctx, frame.payload, now_secs).await
            }
            cmd::BATTLE_ENCOUNTER_INFO_REQ => handle_encounter_info(ctx, frame.payload).await,
            cmd::DUNGEON_VIEW_REQ => handle_dungeon_view(ctx, frame.payload).await,
            cmd::DUNGEON_ENTER_REQ => handle_dungeon_enter(ctx, frame.payload, now_secs).await,
            cmd::DUNGEON_REPEAT_ENTER_REQ => {
                handle_dungeon_repeat_enter(ctx, frame.payload, now_secs).await
            }
            cmd::DUNGEON_OPERATE_REQ => handle_dungeon_operate(ctx, frame.payload, now_secs).await,
            cmd::DUNGEON_EXIT_REQ => handle_dungeon_exit(ctx, frame.payload).await,
            cmd::DUNGEON_FINISH_REQ => handle_dungeon_finish(ctx, frame.payload, now_secs).await,
            cmd::DUNGEON_TASK_FINISH_REWARD_REQ => {
                handle_dungeon_reward(ctx, frame.payload, true).await
            }
            cmd::DUNGEON_STAR_REWARD_REQ => handle_dungeon_reward(ctx, frame.payload, false).await,
            cmd::DUNGEON_SWEEP_REQ => handle_dungeon_sweep(ctx, frame.payload).await,
            cmd::MONSTER_DEAD_REQ => handle_monster_dead(ctx, frame.payload).await,
            cmd::CHARACTER_DEAD_REQ => {
                handle_char_dead_or_revive(ctx, frame.payload, true, now_secs).await
            }
            cmd::CHARACTER_REVIVE_REQ => {
                handle_char_dead_or_revive(ctx, frame.payload, false, now_secs).await
            }
            cmd::ABYSS_FRIEND_RANK_REQ | cmd::ABYSS_ALL_SERVER_RANK_REQ => {
                handle_abyss_rank(ctx, frame).await
            }
            cmd::ABYSS_INFO_REQ => handle_abyss_info(ctx, frame.payload).await,
            cmd::ABYSS_TEAM_UPDATE_REQ => handle_abyss_team_update(ctx, frame.payload).await,
            cmd::ABYSS_TEAM_SWITCH_REQ => handle_abyss_team_switch(ctx, frame.payload).await,
            cmd::ABYSS_QUEST_REWARD_REQ => handle_abyss_quest_reward(ctx, frame.payload).await,
            cmd::BOSS_RUSH_START_CHALLENGE_REQ
            | cmd::BOSS_RUSH_ENTER_STAGE_REQ
            | cmd::BOSS_RUSH_START_BATTLE_REQ
            | cmd::BOSS_RUSH_LEAVE_STAGE_REQ
            | cmd::BOSS_RUSH_TERMINATE_CHALLENGE_REQ => boss_rush::handle(ctx, frame).await,
            cmd::BOSS_RUSH_QUEST_REWARD_REQ => handle_br_quest_reward(ctx, frame.payload).await,
            cmd::COLLAPSE_FAIL_REQ => {
                let _: pb::CollapseFailReq = decode(frame.payload)?;
                Ok(HandlerOutput::reply(OutboundCommand::message(
                    cmd::COLLAPSE_FAIL_RSP,
                    FAIL,
                    &pb::CollapseFailRsp { status: FAIL },
                )))
            }
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

fn push_world_progress(
    out: &mut HandlerOutput,
    mut delta: crate::progress_engine::Delta,
    extra_grant: Option<&GrantOutcome>,
) {
    if !delta.flags.is_empty() {
        out.push_notice(
            cmd::FLAG_UNLOCK_ADD_NOTICE,
            pb::FlagUnlockAddNotice {
                status: OK,
                flag_ids: std::mem::take(&mut delta.flags),
            }
            .encode_to_vec(),
        );
    }
    if !delta.quests.is_empty() {
        out.push_notice(
            cmd::QUEST_NOTICE,
            pb::QuestNotice {
                status: OK,
                quests: std::mem::take(&mut delta.quests),
                ..Default::default()
            }
            .encode_to_vec(),
        );
    }
    if let Some(grant) = extra_grant {
        push_grant_notices(out, grant);
    }
    push_grant_notices(out, &delta.grant);
    crate::progress_engine::publish_wish_fragments(out, delta.wish_fragments);
    crate::progress_engine::publish_achieves(out, delta.achieves, delta.finished_achieves);
}

async fn handle_flag_battle<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::FlagBattleStateUpdateReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let result = |row: &FlagBattleRow, chest| pb::FlagBattleStateUpdateRsp {
        status: OK,
        battle_data: Some(pb::FlagBattleData {
            battle_id: row.battle_id,
            state: row.state,
            r#type: row.mission_type,
            finish_times: row.finish_times,
            voice_id: row.voice_id,
        }),
        dynamic_treasure_box_base_info: chest,
    };
    let res: Result<_, ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "flag_battle_update", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((
                rsp,
                GrantOutcome::default(),
                Vec::new(),
                crate::progress_engine::Delta::default(),
                false,
            ));
        }
        let existing = tx.load_flag_battle(ctx.player, req.battle_id).await?;
        if req.mission_type == pb::EMissionType::ScenicSpot as i32
            && let Some(scenic_row) = ctx.catalog.scenic_row(req.battle_id)
        {
            let prev_state = existing.as_ref().map(|r| r.state);
            if req.battle_state != 0 {
                validate_battle_transition(prev_state, req.battle_state)?;
            }
            let voice_id = scenic_row
                .get("guide_voice")
                .and_then(Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let mut row = existing.unwrap_or(FlagBattleRow {
                battle_id: req.battle_id,
                mission_type: req.mission_type,
                voice_id,
                ..Default::default()
            });
            row.state = BATTLE_STATE_FINISH;
            row.mission_type = req.mission_type;
            if row.voice_id == 0 {
                row.voice_id = voice_id;
            }
            let mut grant = GrantOutcome::default();
            if prev_state != Some(BATTLE_STATE_FINISH) {
                row.finish_times = row.finish_times.saturating_add(1).max(1);
                if let Some(reward_id) = scenic_row
                    .get("first_reward_i_d")
                    .and_then(Value::as_u64)
                    .and_then(|v| u32::try_from(v).ok())
                    .filter(|&id| id != 0)
                {
                    let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
                    if let Some(items) =
                        resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
                            .await?
                    {
                        grant = grant_items(&mut tx, ctx.catalog, ctx.player, &items).await?;
                    }
                }
                tx.upsert_flag_battle(ctx.player, &row, now_secs).await?;
            }
            let progress = if prev_state != Some(BATTLE_STATE_FINISH) {
                let mut events = vec![ProgressEvent::MissionFinished {
                    scene_id: ctx.room.scene_id,
                    battle_id: req.battle_id,
                    mission_type: req.mission_type,
                }];
                events.extend(crate::handlers::item_ops::item_received_events(&grant));
                crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?
            } else {
                Default::default()
            };
            let rsp = result(&row, None);
            tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                .await?;
            return Ok((
                rsp,
                grant,
                Vec::new(),
                progress,
                prev_state != Some(BATTLE_STATE_FINISH),
            ));
        }

        let related_flags = ctx.catalog.flag_ids_for_battle(req.battle_id);
        if ctx.catalog.flag_row(req.battle_id).is_none() && related_flags.is_empty() {
            return Err(StoreError::MissingConfig.into());
        }
        let prev_state = existing.as_ref().map(|r| r.state);
        validate_battle_transition(prev_state, req.battle_state)?;
        let mut row = existing.unwrap_or(FlagBattleRow {
            battle_id: req.battle_id,
            mission_type: req.mission_type,
            ..Default::default()
        });
        row.state = req.battle_state;
        row.mission_type = req.mission_type;
        let mut chest = None;
        let mut removed_flags = Vec::new();
        let mut progress = crate::progress_engine::Delta::default();
        if req.battle_state == BATTLE_STATE_FINISH {
            row.finish_times = row.finish_times.saturating_add(1);
            if prev_state != Some(BATTLE_STATE_FINISH) {
                let mut events = vec![ProgressEvent::MissionFinished {
                    scene_id: ctx.room.scene_id,
                    battle_id: req.battle_id,
                    mission_type: req.mission_type,
                }];
                if mission_is_fight(req.mission_type) {
                    let team = tx.active_team(ctx.player).await?;
                    events.push(ProgressEvent::FightWon { team });
                }
                progress =
                    crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
                // Only world missions use the encounter chest. Dungeon, scenic
                // and activity rewards are settled by their own RPCs.
                if related_flags.iter().any(|&id| {
                    ctx.catalog.world_mission_matches(
                        id,
                        req.battle_id,
                        req.mission_type,
                        ctx.room.scene_id,
                    )
                }) && let Some(box_id) = ctx.catalog.default_encounter_box_id()
                {
                    chest = Some(
                        stage_world_box(
                            &mut tx,
                            ctx.catalog,
                            ctx.player,
                            ctx.room,
                            now_secs,
                            WorldChestSource {
                                kind: WorldRewardKind::Flag,
                                id: req.battle_id,
                                pool: None,
                                box_id,
                            },
                        )
                        .await?,
                    );
                }
                for fid in related_flags {
                    let is_scenic = ctx
                        .catalog
                        .flag_row(fid)
                        .and_then(|r| u32_field(r, "icon_i_d"))
                        == Some(3);
                    if !is_scenic && !removed_flags.contains(&fid) {
                        removed_flags.push(fid);
                    }
                }
            }
        }
        tx.upsert_flag_battle(ctx.player, &row, now_secs).await?;
        let rsp = result(&row, chest);
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((
            rsp,
            GrantOutcome::default(),
            removed_flags,
            progress,
            req.battle_state == BATTLE_STATE_FINISH && prev_state != Some(BATTLE_STATE_FINISH),
        ))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, removed_flags, progress, finished)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
                OK,
                &rsp,
            ));
            if !removed_flags.is_empty() {
                out.push_notice(
                    cmd::FLAG_UN_LOCK_REMOVE_NOTICE,
                    pb::FlagUnLockRemoveNotice {
                        status: OK,
                        flag_ids: removed_flags,
                    }
                    .encode_to_vec(),
                );
            }
            push_world_progress(&mut out, progress, Some(&grant));
            if finished {
                out.record_progress(
                    ctx,
                    ProgressEvent::MissionFinished {
                        scene_id: ctx.room.scene_id,
                        battle_id: req.battle_id,
                        mission_type: req.mission_type,
                    },
                );
            }
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::FLAG_BATTLE_STATE_UPDATE_RSP,
                code,
                &pb::FlagBattleStateUpdateRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

/// Map missions whose text asks to `击败所有敌人`. A gathering mission says `跟随指引采集目标物品`.
fn mission_is_fight(mission_type: i32) -> bool {
    [
        pb::EMissionType::NormalBattle,
        pb::EMissionType::DefenderBattle,
        pb::EMissionType::GuideBattle,
    ]
    .into_iter()
    .any(|kind| kind as i32 == mission_type)
}

async fn handle_encounter_update<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::BattleEncounterStateUpdateReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "encounter_update", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, Default::default(), false));
        }
        let existing = tx.load_encounter_tx(ctx.player, req.encounter_id).await?;
        ctx.catalog
            .battle_encounter_row(req.encounter_id)
            .ok_or(StoreError::MissingConfig)?;
        validate_battle_transition(existing.as_ref().map(|r| r.state), req.battle_state)?;
        let mut row = existing.unwrap_or(EncounterRow {
            encounter_id: req.encounter_id,
            ..Default::default()
        });
        row.state = req.battle_state;
        let mut chest = None;
        let mut progress = Default::default();
        if req.battle_state == BATTLE_STATE_FINISH {
            let team = tx.active_team(ctx.player).await?;
            progress = crate::progress_engine::consume(
                &mut tx,
                ctx,
                ctx.request_key,
                vec![
                    ProgressEvent::EncounterWon {
                        scene_id: ctx.room.scene_id,
                        encounter_id: req.encounter_id,
                    },
                    ProgressEvent::FightWon { team },
                ],
            )
            .await?;
            if let Some(box_id) = ctx.catalog.encounter_has_gift_box(req.encounter_id) {
                chest = Some(
                    stage_world_box(
                        &mut tx,
                        ctx.catalog,
                        ctx.player,
                        ctx.room,
                        now_secs,
                        WorldChestSource {
                            kind: WorldRewardKind::Encounter,
                            id: req.encounter_id,
                            pool: None,
                            box_id,
                        },
                    )
                    .await?,
                );
            }
        }
        row.box_id = chest.as_ref().map_or(0, |b| b.box_id);
        tx.upsert_encounter(ctx.player, &row, now_secs).await?;
        let rsp = pb::BattleEncounterStateUpdateRsp {
            status: OK,
            encounter: Some(pb::BattleEncounterData {
                battle_id: row.encounter_id,
                state: row.state,
                box_id: row.box_id,
            }),
            dynamic_treasure_box_base_info: chest,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, progress, req.battle_state == BATTLE_STATE_FINISH))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, progress, won)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
                OK,
                &rsp,
            ));
            push_world_progress(&mut out, progress, None);
            if won {
                out.record_progress(
                    ctx,
                    ProgressEvent::EncounterWon {
                        scene_id: ctx.room.scene_id,
                        encounter_id: req.encounter_id,
                    },
                );
            }
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::BATTLE_ENCOUNTER_STATE_UPDATE_RSP,
                code,
                &pb::BattleEncounterStateUpdateRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_encounter_info<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: CombatDungeonReader + UnitOfWork,
{
    let req: pb::BattleEncounterInfoReq = decode(raw)?;
    let rows = ctx
        .store
        .load_encounters(ctx.player, &req.encounter_ids)
        .await?;
    let map: BTreeMap<u32, EncounterRow> = rows.into_iter().map(|r| (r.encounter_id, r)).collect();
    let encounters = req
        .encounter_ids
        .into_iter()
        .map(|id| {
            let mut row = map.get(&id).cloned().unwrap_or(EncounterRow {
                encounter_id: id,
                state: 0,
                box_id: 0,
            });
            if row.box_id == 0 && row.state != BATTLE_STATE_FINISH {
                row.box_id = ctx.catalog.encounter_has_gift_box(id).unwrap_or(0);
            }
            pb::BattleEncounterData {
                battle_id: row.encounter_id,
                state: row.state,
                box_id: row.box_id,
            }
        })
        .collect();
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::BATTLE_ENCOUNTER_INFO_RSP,
        OK,
        &pb::BattleEncounterInfoRsp {
            status: OK,
            encounters,
        },
    )))
}

async fn handle_dungeon_view<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: CombatDungeonReader + UnitOfWork,
{
    let req: pb::DungeonViewReq = decode(raw)?;
    if ctx.catalog.dungeon_row(req.dungeon_id).is_none() {
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::DUNGEON_VIEW_RSP,
            pb::StatusCode::CfgNotFound as i32,
            &pb::DungeonViewRsp {
                status: pb::StatusCode::CfgNotFound as i32,
                ..Default::default()
            },
        )));
    }
    let row = ctx
        .store
        .load_dungeon(ctx.player, req.dungeon_id)
        .await?
        .unwrap_or(DungeonRow {
            dungeon_id: req.dungeon_id,
            ..Default::default()
        });
    let achieve_ids = ctx.catalog.dungeon_quest_achieves(req.dungeon_id);
    let progress = ctx
        .store
        .load_achieve_progress(ctx.player, &achieve_ids)
        .await?;
    let abyss_claimed = if let Some((season_id, _)) = ctx.catalog.abyss_find_stage_season(
        req.dungeon_id,
        ctx.catalog.abyss_active_season_id(ctx.clock.unix_seconds()),
    ) {
        ctx.store
            .load_abyss_claimed_conditions_for_season(ctx.player, season_id)
            .await?
    } else {
        BTreeSet::new()
    };
    let pmap: BTreeMap<u32, (u64, bool, bool)> = progress
        .into_iter()
        .map(|(id, c, f, r)| (id, (c, f, r)))
        .collect();
    let task_data_lst = achieve_ids
        .into_iter()
        .filter_map(|id| {
            let (count, finished, rewarded) = pmap.get(&id).copied().unwrap_or((0, false, false));
            if rewarded || abyss_claimed.contains(&id) {
                return None;
            }
            Some(pb::Achieve {
                achieve_id: id,
                count: if finished && count == 0 { 1 } else { count },
            })
        })
        .collect();
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::DUNGEON_VIEW_RSP,
        OK,
        &pb::DungeonViewRsp {
            status: OK,
            dungeon_data: Some(dungeon_wire(&row)),
            task_data_lst,
        },
    )))
}

async fn build_dungeon_enter_extras(
    tx: &mut impl ExplorationRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    dungeon_id: u32,
    d_row: &Value,
    now_secs: i64,
) -> Result<(Vec<pb::TreasureBoxData>, u32, Vec<pb::GatherLimit>), ServiceError> {
    let treasure_boxes = catalog
        .dungeon_treasure_boxes(dungeon_id)
        .unwrap_or_default()
        .into_iter()
        .map(|(index, box_id)| pb::TreasureBoxData {
            index,
            box_id,
            r#type: pb::ETreasureBoxType::Normal as i32,
            state: pb::TreasureBoxState::Close as i32,
            next_refresh_time: 0,
            rewards: Vec::new(),
        })
        .collect();
    let dungeon_scene_id = u32_field(d_row, "scene_i_d").unwrap_or(0);
    let current_gather_group_id = if dungeon_scene_id != 0 {
        catalog.scene_gather_group(dungeon_scene_id)
    } else {
        0
    };
    let mut gather_limits = Vec::new();
    if dungeon_scene_id != 0 {
        let today = lh_domain::economy::cn_day_number(now_secs);
        for kind in 0..6 {
            if catalog.gather_limit(dungeon_scene_id, kind).is_some() {
                let row = tx
                    .load_gather_limit(player, dungeon_scene_id, kind, today)
                    .await?;
                gather_limits.push(crate::handlers::exploration::gather_usage_wire(
                    kind,
                    (row.used_count, row.lucky_count),
                ));
            }
        }
    }
    Ok((treasure_boxes, current_gather_group_id, gather_limits))
}

async fn handle_dungeon_enter<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::DungeonEnterReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "dungeon_enter", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let active = tx
                .load_active_dungeon(ctx.player)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            if active.run_id.as_deref() != Some(ctx.request_key) {
                return Err(DomainError::AlreadyClaimed.into());
            }
            let rsp = replay_run(&mut tx, ctx.player, ctx.request_key, ctx.request_key).await?;
            return Ok((rsp, Default::default()));
        }
        let d_row = ctx
            .catalog
            .dungeon_row(req.dungeon_id)
            .ok_or(StoreError::MissingConfig)?;
        if let Some(pre_id) = ctx.catalog.dungeon_prereq_id(req.dungeon_id) {
            let pre_done = tx
                .load_dungeon_tx(ctx.player, pre_id)
                .await?
                .is_some_and(|pre| pre.finish_times > 0);
            if !pre_done {
                return Err(DomainError::NotEligible.into());
            }
        }
        let active_season = ctx.catalog.abyss_active_season_id(ctx.clock.unix_seconds());
        let (abyss_season_id, abyss_double) = if ctx.catalog.dungeon_is_abyss(req.dungeon_id) {
            match ctx
                .catalog
                .abyss_find_stage_season(req.dungeon_id, active_season)
            {
                Some((sid, is_double)) => {
                    if let Some(unlock_id) = ctx.catalog.abyss_season_unlock_dungeon(sid) {
                        let unlocked = tx
                            .load_dungeon_tx(ctx.player, unlock_id)
                            .await?
                            .is_some_and(|u| u.finish_times > 0);
                        if !unlocked {
                            return Err(DomainError::NotEligible.into());
                        }
                    }
                    (sid, is_double)
                }
                None => (0, false),
            }
        } else {
            (0, false)
        };
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let need_lv = u32_field(d_row, "need_player_level").unwrap_or(1);
        if player_lv < need_lv {
            return Err(DomainError::NotEligible.into());
        }
        let owned = tx.owned_character_ids(ctx.player).await?;
        let team = validate_abyss_team([req.char1, req.char2, req.char3], &owned)?;
        let max_members = u32_field(d_row, "use_character_max_number").unwrap_or(3) as usize;
        if team.len() > max_members.max(1) {
            return Err(DomainError::InvalidInput.into());
        }
        let alt_team = if abyss_season_id != 0 && abyss_double {
            tx.load_abyss_entry_tx(ctx.player, abyss_season_id, 0, req.dungeon_id)
                .await?
                .map(|e| [e.alt_char1, e.alt_char2, e.alt_char3])
                .unwrap_or([0, 0, 0])
        } else {
            [0, 0, 0]
        };
        let rule = ctx.catalog.dungeon_cost_rule(req.dungeon_id)?;
        let reward_rate = tx
            .take_dungeon_multi(ctx.player, req.dungeon_id)
            .await?
            .unwrap_or(1)
            .clamp(1, 3);
        let mut debits = InventoryDebits::default();
        settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            entry_plan(rule, req.dungeon_id, reward_rate),
            &[],
            &mut debits,
        )
        .await?;
        let update_item = debits.details(ctx.catalog);
        tx.reset_dungeon_treasure_boxes(ctx.player, req.dungeon_id)
            .await?;
        let mut d = tx
            .load_dungeon_tx(ctx.player, req.dungeon_id)
            .await?
            .unwrap_or(DungeonRow {
                dungeon_id: req.dungeon_id,
                ..Default::default()
            });
        d.enter_times = d.enter_times.saturating_add(1);
        d.last_enter_time = now_secs;
        d.char1 = req.char1;
        d.char2 = req.char2;
        d.char3 = req.char3;
        if let Some(pos) = req.pos.as_ref() {
            d.pos = Some([pos.x, pos.y, pos.z, pos.decimal_places as i32]);
            if (pos.x != 0 || pos.y != 0 || pos.z != 0)
                && ctx.room.can_save(ctx.player)
                && ctx
                    .dungeon_return
                    .is_none_or(|point| point.pose().position().is_none())
            {
                let scene_id = ctx.room.scene_id;
                let meters = vector3_to_meters(pos);
                let yaw = req.rot.as_ref().map(|r| vector3_to_meters(r)[1]);
                tx.save_overworld_pose_tx(ctx.player, scene_id, meters, yaw)
                    .await?;
            }
        }
        if let Some(rot) = req.rot.as_ref() {
            d.rot = Some([rot.x, rot.y, rot.z, rot.decimal_places as i32]);
        }
        tx.upsert_dungeon(ctx.player, &d).await?;
        tx.upsert_active_dungeon(
            ctx.player,
            &ActiveDungeonRow {
                run_id: Some(ctx.request_key.to_owned()),
                chest_fee_paid: false,
                dungeon_id: req.dungeon_id,
                started_at: now_secs,
                start_operate_at: now_secs,
                char1: req.char1,
                char2: req.char2,
                char3: req.char3,
                dead_chars: Vec::new(),
                pending_drops: Vec::new(),
                anchor: Some(ctx.clock.combat_tick()),
                elapsed_ms: DurationMs::default(),
                phase: DungeonPhase::Entered,
                return_point: ctx.dungeon_return.map(|point| {
                    let requested = ScenePose::new(
                        req.pos.as_ref().map(vector3_to_meters),
                        req.rot.as_ref().map(|r| vector3_to_meters(r)[1]),
                    )
                    .unwrap_or_default();
                    DungeonReturnPoint::new(
                        point.room(),
                        requested.merge(point.pose()),
                        point.active_character,
                    )
                }),
                part: 0,
                bonus_type: 0,
                season_id: abyss_season_id,
                alt_team,
                reward_rate,
                dungeon_finish_granted_pool: None,
            },
            now_secs,
        )
        .await?;
        let (treasure_boxes, current_gather_group_id, gather_limits) = build_dungeon_enter_extras(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.dungeon_id,
            d_row,
            now_secs,
        )
        .await?;
        let response = pb::DungeonEnterRsp {
            status: OK,
            dungeon_data: Some(dungeon_wire(&d)),
            update_item,
            team: Some(scene_team_wire(
                ctx.catalog,
                req.dungeon_id,
                [req.char1, req.char2, req.char3],
                &[],
            )),
            treasure_boxes,
            current_gather_group_id,
            gather_limits,
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(ctx.request_key),
            response.encode_to_vec(),
        )
        .await?;
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, Vec::new()).await?;
        Ok((response, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_ENTER_RSP,
                OK,
                &response,
            ));
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            tracing::warn!(
                player_id = ctx.player.0,
                dungeon_id = req.dungeon_id,
                reason = %e,
                "dungeon_enter rejected"
            );
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_ENTER_RSP,
                code,
                &pb::DungeonEnterRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_dungeon_repeat_enter<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::DungeonRepeatEnterReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "dungeon_repeat_enter",
                &payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let active = tx
                .load_active_dungeon(ctx.player)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            if active.run_id.as_deref() != Some(ctx.request_key) {
                return Err(DomainError::AlreadyClaimed.into());
            }
            let rsp = replay_run(&mut tx, ctx.player, ctx.request_key, ctx.request_key).await?;
            return Ok((rsp, Default::default()));
        }
        let active = tx
            .load_active_dungeon(ctx.player)
            .await?
            .ok_or(DomainError::NotEligible)?;
        let owned = tx.owned_character_ids(ctx.player).await?;
        let _ = validate_abyss_team([req.char1, req.char2, req.char3], &owned)?;
        let d_row = ctx
            .catalog
            .dungeon_row(active.dungeon_id)
            .ok_or(StoreError::MissingConfig)?;
        if d_row["can_re_play"] == false
            || [req.char1, req.char2, req.char3]
                .into_iter()
                .filter(|&id| id != 0)
                .count()
                > u32_field(d_row, "use_character_max_number")
                    .unwrap_or(3)
                    .max(1) as usize
        {
            return Err(DomainError::NotEligible.into());
        }
        let rule = ctx.catalog.dungeon_cost_rule(active.dungeon_id)?;
        let reward_rate = tx
            .take_dungeon_multi(ctx.player, active.dungeon_id)
            .await?
            .unwrap_or(active.reward_rate)
            .clamp(1, 3);
        let mut debits = InventoryDebits::default();
        settle_in_tx(
            &mut tx,
            ctx.catalog,
            ctx.player,
            entry_plan(rule, active.dungeon_id, reward_rate),
            &[],
            &mut debits,
        )
        .await?;
        let update_item = debits.details(ctx.catalog);
        let mut d = tx
            .load_dungeon_tx(ctx.player, active.dungeon_id)
            .await?
            .unwrap_or(DungeonRow {
                dungeon_id: active.dungeon_id,
                ..Default::default()
            });
        d.enter_times = d.enter_times.saturating_add(1);
        d.last_enter_time = now_secs;
        d.char1 = req.char1;
        d.char2 = req.char2;
        d.char3 = req.char3;
        tx.upsert_dungeon(ctx.player, &d).await?;
        tx.reset_dungeon_treasure_boxes(ctx.player, active.dungeon_id)
            .await?;
        tx.upsert_active_dungeon(
            ctx.player,
            &ActiveDungeonRow {
                run_id: Some(ctx.request_key.to_owned()),
                chest_fee_paid: false,
                dungeon_id: active.dungeon_id,
                started_at: now_secs,
                start_operate_at: now_secs,
                char1: req.char1,
                char2: req.char2,
                char3: req.char3,
                dead_chars: Vec::new(),
                pending_drops: Vec::new(),
                anchor: Some(ctx.clock.combat_tick()),
                elapsed_ms: DurationMs::default(),
                phase: DungeonPhase::Entered,
                return_point: active.return_point.or(ctx.dungeon_return),
                part: 0,
                bonus_type: 0,
                season_id: active.season_id,
                alt_team: active.alt_team,
                reward_rate,
                dungeon_finish_granted_pool: None,
            },
            now_secs,
        )
        .await?;
        let (treasure_boxes, current_gather_group_id, gather_limits) = build_dungeon_enter_extras(
            &mut tx,
            ctx.catalog,
            ctx.player,
            active.dungeon_id,
            d_row,
            now_secs,
        )
        .await?;
        let response = pb::DungeonRepeatEnterRsp {
            status: OK,
            dungeon_data: Some(dungeon_wire(&d)),
            update_item,
            team: Some(scene_team_wire(
                ctx.catalog,
                active.dungeon_id,
                [req.char1, req.char2, req.char3],
                &[],
            )),
            treasure_boxes,
            current_gather_group_id,
            gather_limits,
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(ctx.request_key),
            response.encode_to_vec(),
        )
        .await?;
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, Vec::new()).await?;
        Ok((response, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_REPEAT_ENTER_RSP,
                OK,
                &response,
            ));
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_REPEAT_ENTER_RSP,
                code,
                &pb::DungeonRepeatEnterRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_dungeon_operate<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::DungeonOperateReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let mut active = tx
            .load_active_dungeon(ctx.player)
            .await?
            .ok_or(DomainError::NotEligible)?;
        let run = active.run_id.clone().ok_or(DomainError::NotEligible)?;
        if tx
            .claim(ctx.player, ctx.request_key, "dungeon_operate", raw)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay_run(&mut tx, ctx.player, ctx.request_key, &run).await;
        }
        let two_team = ctx
            .catalog
            .abyss_stage_meta(active.season_id, active.dungeon_id)
            .unwrap_or_else(|| active.alt_team.iter().any(|&id| id != 0));
        let mut star = 0;
        match req.operate_type {
            0 if active.phase == DungeonPhase::Entered
                || (active.phase == DungeonPhase::Fighting
                    && active.part == 1
                    && active.anchor.is_none()) =>
            {
                if active.season_id != 0 {
                    if active.part != 0 && req.bonus_type != active.bonus_type {
                        return Err(DomainError::NotEligible.into());
                    }
                    if two_team && active.part == 0 {
                        let configuration = tx
                            .load_abyss_entry_tx(
                                ctx.player,
                                active.season_id,
                                req.bonus_type,
                                active.dungeon_id,
                            )
                            .await?
                            .ok_or(DomainError::NotEligible)?;
                        let alternate = [
                            configuration.alt_char1,
                            configuration.alt_char2,
                            configuration.alt_char3,
                        ];
                        let ids = validate_abyss_team(
                            alternate,
                            &tx.owned_character_ids(ctx.player).await?,
                        )?;
                        if ids
                            .iter()
                            .any(|id| [active.char1, active.char2, active.char3].contains(id))
                        {
                            return Err(DomainError::InvalidInput.into());
                        }
                        active.alt_team = alternate;
                    }
                    active.bonus_type = req.bonus_type;
                }
                active.anchor = Some(ctx.clock.combat_tick());
                active.start_operate_at = now_secs;
                active.phase = DungeonPhase::Fighting;
            }
            0 => return Err(DomainError::NotEligible.into()),
            1 => {
                if active.part == 1 && active.anchor.is_none() {
                    return Err(DomainError::NotEligible.into());
                }
                active.phase = active.phase.end(active.part == 0 && two_team)?;
                active.freeze_segment(ctx.clock.combat_tick())?;
                if active.phase == DungeonPhase::Ended {
                    let row = ctx
                        .catalog
                        .dungeon_row(active.dungeon_id)
                        .ok_or(StoreError::MissingConfig)?;
                    star = compute_dungeon_stars_ms(active.elapsed_ms.0, dungeon_star_timers(row));
                }
            }
            _ => return Err(DomainError::InvalidInput.into()),
        }
        tx.upsert_active_dungeon(ctx.player, &active, now_secs)
            .await?;
        let rsp = pb::DungeonOperateRsp {
            status: OK,
            consume_time: active.elapsed_ms.0,
            star,
        };
        tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&run), rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::DUNGEON_OPERATE_RSP,
            OK,
            &rsp,
        ))),
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_OPERATE_RSP,
                code,
                &pb::DungeonOperateRsp {
                    status: code,
                    consume_time: 0,
                    star: 0,
                },
            )))
        }
    }
}

/// Ends the run the player is in, if any, and returns it.
pub async fn leave_active_dungeon_tx(
    tx: &mut impl CombatDungeonRepository,
    player: PlayerId,
) -> Result<Option<ActiveDungeonRow>, StoreError> {
    let Some(active) = tx.load_active_dungeon(player).await? else {
        return Ok(None);
    };
    let mut dungeon = tx
        .load_dungeon_tx(player, active.dungeon_id)
        .await?
        .unwrap_or(DungeonRow {
            dungeon_id: active.dungeon_id,
            ..Default::default()
        });
    dungeon.exit_times = dungeon.exit_times.saturating_add(1);
    tx.upsert_dungeon(player, &dungeon).await?;
    tx.clear_active_dungeon(player).await?;
    tx.clear_dungeon_multi(player).await?;
    Ok(Some(active))
}

async fn handle_dungeon_exit<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::DungeonExitReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "dungeon_exit", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None));
        }
        let mut exit = None;
        let mut scene_id = CombatDungeonRepository::player_scene_id(&mut tx, ctx.player).await?;
        if let Some(active) = leave_active_dungeon_tx(&mut tx, ctx.player).await? {
            scene_id = active
                .return_point
                .map_or(scene_id, |point| point.room().scene_id);
            exit = Some(crate::ports::DungeonExitProjection {
                point: active.return_point,
            });
        }
        let rsp = pb::DungeonExitRsp {
            status: OK,
            scene_id,
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, exit))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, exit)) => {
            let mut out =
                HandlerOutput::reply(OutboundCommand::message(cmd::DUNGEON_EXIT_RSP, OK, &rsp));
            out.dungeon_exit = exit;
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_EXIT_RSP,
                code,
                &pb::DungeonExitRsp {
                    status: code,
                    scene_id: 0,
                },
            )))
        }
    }
}

async fn handle_dungeon_finish<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let _: pb::DungeonFinishReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        let scene_id = CombatDungeonRepository::player_scene_id(&mut tx, ctx.player).await?;
        let active = tx
            .load_active_dungeon(ctx.player)
            .await?
            .ok_or(DomainError::NotEligible)?;
        let mut active = active;
        let run_id = active.run_id.clone().ok_or(DomainError::NotEligible)?;
        if tx
            .claim(ctx.player, ctx.request_key, "dungeon_finish", &[])
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((
                replay_run(&mut tx, ctx.player, ctx.request_key, &run_id).await?,
                GrantOutcome::default(),
                None,
                Default::default(),
                Vec::new(),
            ));
        }
        let d_row = ctx
            .catalog
            .dungeon_row(active.dungeon_id)
            .ok_or(StoreError::MissingConfig)?;
        let timers = dungeon_star_timers(d_row);
        let two_team = ctx
            .catalog
            .abyss_stage_meta(active.season_id, active.dungeon_id)
            .unwrap_or_else(|| active.alt_team.iter().any(|&id| id != 0));
        let policy = if two_team {
            lh_domain::combat::DungeonClearPolicy::TwoTeamTimed
        } else if active.season_id != 0 && timers != [0, 0, 0] {
            lh_domain::combat::DungeonClearPolicy::SingleTeamTimed
        } else {
            lh_domain::combat::DungeonClearPolicy::ClientSimulatedLegacy
        };
        if !active.phase.can_clear_with_policy(policy, active.part)
            || [active.char1, active.char2, active.char3]
                .into_iter()
                .filter(|&id| id != 0)
                .all(|id| active.dead_chars.contains(&id))
        {
            return Err(DomainError::NotEligible.into());
        }
        use crate::handlers::exploration::PendingChestItem;
        use lh_catalog::{ConsumptionTrigger, RewardSpec};
        use lh_domain::settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan};
        let cost_rule = ctx.catalog.dungeon_cost_rule(active.dungeon_id)?;
        let reward_rate = active.reward_rate.clamp(1, 3);
        let mut granted_pool: Option<u32> = None;
        let mut grant = if cost_rule.trigger == ConsumptionTrigger::Success {
            let rule = ctx.catalog.dungeon_reward_rule(active.dungeon_id)?;
            let RewardSpec::Pool(pool_id) = rule.reward else {
                return Err(rule
                    .error("reward_i_d", "victory requires an explicit reward pool")
                    .into());
            };
            let (level, _) = tx.player_level_and_exp(ctx.player).await?;
            let mut merged_counts: BTreeMap<u32, u32> = BTreeMap::new();
            for _ in 0..reward_rate {
                for (item_id, count) in ctx.catalog.verified_dungeon_pool(&rule, level)? {
                    let entry = merged_counts.entry(item_id).or_insert(0);
                    *entry = entry.saturating_add(count);
                }
            }
            let items: Vec<_> = merged_counts
                .into_iter()
                .map(|(item_id, count)| PendingChestItem {
                    item_id,
                    count,
                    gear: None,
                })
                .collect();
            granted_pool = Some(pool_id);
            settle_in_tx(
                &mut tx,
                ctx.catalog,
                ctx.player,
                SettlementPlan {
                    source: RewardSource::CatalogPool {
                        dungeon_id: rule.id,
                        pool_id,
                    },
                    trigger: CostTrigger::DungeonSucceed,
                    delivery: Delivery::Inventory,
                    cost: scale_cost(cost_rule.cost, reward_rate),
                },
                &items,
                &mut debits,
            )
            .await?
        } else {
            GrantOutcome::default()
        };
        if active.phase != DungeonPhase::Ended {
            active.freeze_segment(ctx.clock.combat_tick())?;
        }
        let elapsed_ms = active.elapsed_ms.0;
        let star = compute_dungeon_stars_ms(elapsed_ms, dungeon_star_timers(d_row));
        let mut d = tx
            .load_dungeon_tx(ctx.player, active.dungeon_id)
            .await?
            .unwrap_or(DungeonRow {
                dungeon_id: active.dungeon_id,
                ..Default::default()
            });
        let previous_abyss = if active.season_id == 0 {
            Vec::new()
        } else {
            abyss_progress(&mut tx, ctx.catalog, ctx.player, active.season_id).await?
        };
        d.finish_times = d.finish_times.saturating_add(1);
        d.last_finish_time = now_secs;
        d.last_duration_ms = (elapsed_ms > 0).then_some(active.elapsed_ms);
        if let Some(elapsed) = d.last_duration_ms {
            d.best_duration_ms = Some(d.best_duration_ms.map_or(elapsed, |best| best.min(elapsed)));
        }
        d.best_star = d.best_star.max(star);
        tx.upsert_dungeon(ctx.player, &d).await?;

        if active.season_id != 0 {
            let mut abyss = tx
                .load_abyss_entry_tx(
                    ctx.player,
                    active.season_id,
                    active.bonus_type,
                    active.dungeon_id,
                )
                .await?
                .unwrap_or(AbyssEntryRow {
                    season_id: active.season_id,
                    bonus_type: active.bonus_type,
                    dungeon_id: active.dungeon_id,
                    team_index: 0,
                    char1: d.char1,
                    char2: d.char2,
                    char3: d.char3,
                    alt_char1: active.alt_team[0],
                    alt_char2: active.alt_team[1],
                    alt_char3: active.alt_team[2],
                    best_star: 0,
                    finish_time: 0,
                    is_challenge: false,
                });
            if abyss.char1 == 0 && abyss.char2 == 0 && abyss.char3 == 0 {
                abyss.char1 = d.char1;
                abyss.char2 = d.char2;
                abyss.char3 = d.char3;
            }
            let dur_u32 = u32::try_from(elapsed_ms).unwrap_or(u32::MAX);
            if dur_u32 > 0 && (abyss.finish_time == 0 || dur_u32 < abyss.finish_time) {
                abyss.finish_time = dur_u32;
            }
            abyss.best_star = abyss.best_star.max(star);
            if active.bonus_type == 3 {
                abyss.is_challenge = true;
            }
            tx.upsert_abyss_entry(ctx.player, &abyss).await?;
        }

        if !matches!(
            cost_rule.trigger,
            ConsumptionTrigger::Success | ConsumptionTrigger::SpecifiedTreasure { .. }
        ) && let Some(reward_id) = u32_field(d_row, "reward_i_d").filter(|&r| r != 0)
        {
            let fallback_rate =
                if cost_rule.trigger == ConsumptionTrigger::Entry && cost_rule.cost.is_some() {
                    reward_rate
                } else {
                    1
                };
            let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
            let mut merged_counts: BTreeMap<u32, u32> = BTreeMap::new();
            let mut any_resolved = false;
            for _ in 0..fallback_rate {
                if let Some(items) =
                    resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv).await?
                {
                    any_resolved = true;
                    for (item_id, count) in items {
                        let entry = merged_counts.entry(item_id).or_insert(0);
                        *entry = entry.saturating_add(count);
                    }
                }
            }
            if any_resolved {
                let items: Vec<(u32, u32)> = merged_counts.into_iter().collect();
                granted_pool = Some(reward_id);
                grant = crate::handlers::item_ops::grant_items(
                    &mut tx,
                    ctx.catalog,
                    ctx.player,
                    &items,
                )
                .await?;
            }
        }
        active.phase = DungeonPhase::Cleared;
        active.dungeon_finish_granted_pool = granted_pool;
        tx.upsert_active_dungeon(ctx.player, &active, now_secs)
            .await?;

        let event = ProgressEvent::DungeonCleared {
            dungeon_id: active.dungeon_id,
            abyss_season_id: (active.season_id != 0).then_some(active.season_id),
            run_id: run_id.clone(),
            duration: active.elapsed_ms,
            stars: star,
        };
        let mut events = vec![
            event.clone(),
            ProgressEvent::FightWon {
                team: active.fighters(),
            },
        ];
        events.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        if !d.all_task_finished {
            let quest_achieves = ctx.catalog.dungeon_quest_achieves(active.dungeon_id);
            let mut all_done = true;
            for aid in quest_achieves {
                if !tx.is_achieve_finished(ctx.player, aid).await? {
                    all_done = false;
                    break;
                }
            }
            if all_done {
                d.all_task_finished = true;
                tx.upsert_dungeon(ctx.player, &d).await?;
            }
        }
        let response = pb::DungeonFinishRsp {
            status: OK,
            scene_id,
            dungeon_data: Some(dungeon_wire(&d)),
            update_items: debits.details(ctx.catalog),
            rewards: grant.details.clone(),
        };
        tx.save_scoped_receipt(
            ctx.player,
            ctx.request_key,
            Some(&run_id),
            response.encode_to_vec(),
        )
        .await?;
        let abyss_progress = if let ProgressEvent::DungeonCleared {
            abyss_season_id: Some(season),
            ..
        } = &event
        {
            let claimed = tx
                .load_abyss_claimed_conditions(ctx.player, *season)
                .await?;
            let mut progress = abyss_progress(&mut tx, ctx.catalog, ctx.player, *season).await?;
            progress.retain(|(id, count, met)| {
                !claimed.contains(id)
                    && previous_abyss
                        .iter()
                        .any(|(old, prior, was)| id == old && (count != prior || met != was))
            });
            for (id, _, met) in &mut progress {
                *met = *met && !previous_abyss.iter().any(|(old, _, was)| id == old && *was);
            }
            progress
        } else {
            Vec::new()
        };
        Ok((response, grant, Some(event), progress, abyss_progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, grant, event, progress, abyss_progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_FINISH_RSP,
                OK,
                &response,
            ));
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            if let Some(event) = event {
                out.record_progress(ctx, event);
            }
            crate::progress_engine::publish(&mut out, progress);
            emit_abyss_progress(&mut out, abyss_progress, Some(now_secs));
            Ok(out)
        }
        Err(e) => {
            tracing::warn!(
                player_id = ctx.player.0,
                reason = %e,
                "dungeon_finish rejected"
            );
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_FINISH_RSP,
                code,
                &pb::DungeonFinishRsp {
                    status: code,
                    ..Default::default()
                },
            )))
        }
    }
}

async fn handle_dungeon_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    is_task: bool,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository,
{
    let (dungeon_id, payload, rsp_id, scope) = if is_task {
        let req: pb::DungeonTaskFinishRewardReq = decode(raw)?;
        (
            req.dungeon_id,
            req.encode_to_vec(),
            cmd::DUNGEON_TASK_FINISH_REWARD_RSP,
            "dungeon_task_reward",
        )
    } else {
        let req: pb::DungeonStarRewardReq = decode(raw)?;
        (
            req.dungeon_id,
            req.encode_to_vec(),
            cmd::DUNGEON_STAR_REWARD_RSP,
            "dungeon_star_reward",
        )
    };
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, scope, &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok((GrantOutcome::default(), Default::default()));
        }
        let d_row = ctx
            .catalog
            .dungeon_row(dungeon_id)
            .ok_or(StoreError::MissingConfig)?;
        let mut d = tx
            .load_dungeon_tx(ctx.player, dungeon_id)
            .await?
            .ok_or(DomainError::NotEligible)?;
        if d.finish_times == 0 || (!is_task && d.best_star == 0) {
            return Err(DomainError::NotEligible.into());
        }
        if is_task {
            let quest_achieves = ctx.catalog.dungeon_quest_achieves(dungeon_id);
            for aid in quest_achieves {
                if !tx.is_achieve_finished(ctx.player, aid).await? {
                    tracing::warn!(
                        player_id = ctx.player.0,
                        dungeon_id,
                        missing_achieve_id = aid,
                        reason = "dungeon quest achieve incomplete",
                        "dungeon_task_finish_reward rejected"
                    );
                    return Err(DomainError::NotEligible.into());
                }
            }
            if d.task_finish_reward != 0 {
                return Err(DomainError::AlreadyClaimed.into());
            }
            d.all_task_finished = true;
            d.task_finish_reward = 1;
        } else {
            if d.star_reward != 0 {
                return Err(DomainError::AlreadyClaimed.into());
            }
            d.star_reward = 1;
        }
        tx.upsert_dungeon(ctx.player, &d).await?;
        let reward_id = if is_task {
            u32_field(d_row, "show_reward_i_d").or_else(|| u32_field(d_row, "reward_i_d"))
        } else {
            u32_field(d_row, "reward_i_d")
        }
        .unwrap_or(0);
        if reward_id == 0 {
            return Ok((GrantOutcome::default(), Default::default()));
        }
        let (player_lv, _) = tx.player_level_and_exp(ctx.player).await?;
        let items = resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, player_lv)
            .await?
            .ok_or(StoreError::MissingConfig)?;
        let grant =
            crate::handlers::item_ops::grant_items(&mut tx, ctx.catalog, ctx.player, &items)
                .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        Ok((grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((grant, progress)) => {
            let mut out = if is_task {
                HandlerOutput::reply(OutboundCommand::message(
                    rsp_id,
                    OK,
                    &pb::DungeonTaskFinishRewardRsp {
                        status: OK,
                        rewards: grant.details.clone(),
                    },
                ))
            } else {
                HandlerOutput::reply(OutboundCommand::message(
                    rsp_id,
                    OK,
                    &pb::DungeonStarRewardRsp {
                        status: OK,
                        rewards: grant.details.clone(),
                    },
                ))
            };
            push_grant_notices(&mut out, &grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                rsp_id,
                code,
                &pb::DungeonStarRewardRsp {
                    status: code,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_dungeon_sweep<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    use crate::{
        handlers::exploration::PendingChestItem,
        settlement::{
            LocalRules, SettlementReceiptRepository, replay, settle_in_tx, training_plan,
        },
    };
    use lh_domain::settlement::{CostTrigger, Delivery, RewardSource, SettlementPlan};
    let req: pb::DungeonSweepReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "dungeon_sweep",
                &req.encode_to_vec(),
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            // A pre-0021 command may have committed the legacy sweep. Never pay it again.
            let response = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((response, GrantOutcome::default(), Default::default()));
        }
        let rule = ctx.catalog.dungeon_reward_rule(req.dungeon_id)?;
        if !rule.can_sweep
            || !tx
                .load_dungeon_tx(ctx.player, req.dungeon_id)
                .await?
                .is_some_and(|d| d.finish_times > 0)
        {
            return Err(DomainError::NotEligible.into());
        }
        let (plan, items) = match rule.reward {
            lh_catalog::RewardSpec::TrainingPreview(_) => {
                let seed = getrandom::u64().map_err(|e| StoreError::Backend(Box::new(e)))?;
                let owned = tx.load_unlocked_item_ids(ctx.player).await?;
                // Always one payout: the client sends the 1x-3x choice only when the player starts a
                // run. Its sweep button checks the plain cost and sends no multiplier.
                // Source: client 1.1.12, UIMissionCardSystem.OnClickSweepButton and OnSelectDungeon.
                (
                    training_plan(&rule, CostTrigger::Sweep, false, 1),
                    LocalRules::TrainingRewardV1.resolve(ctx.catalog, &rule, seed, &owned)?,
                )
            }
            lh_catalog::RewardSpec::Pool(pool_id) => {
                let (level, _) = tx.player_level_and_exp(ctx.player).await?;
                let items = ctx
                    .catalog
                    .verified_dungeon_pool(&rule, level)?
                    .into_iter()
                    .map(|(item_id, count)| PendingChestItem {
                        item_id,
                        count,
                        gear: None,
                    })
                    .collect();
                (
                    SettlementPlan {
                        source: RewardSource::CatalogPool {
                            dungeon_id: rule.id,
                            pool_id,
                        },
                        trigger: CostTrigger::Sweep,
                        delivery: Delivery::Inventory,
                        cost: rule.cost,
                    },
                    items,
                )
            }
        };
        let grant =
            settle_in_tx(&mut tx, ctx.catalog, ctx.player, plan, &items, &mut debits).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let response = pb::DungeonSweepRsp {
            status: OK,
            rewards: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, response.encode_to_vec())
            .await?;
        Ok((response, grant, progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((response, grant, progress)) => {
            let mut out = HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_SWEEP_RSP,
                OK,
                &response,
            ));
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(e) => {
            if let ServiceError::DungeonReward(error) = &e {
                tracing::warn!(%error,"sweep reward configuration rejected");
            }
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::DUNGEON_SWEEP_RSP,
                code,
                &pb::DungeonSweepRsp {
                    status: code,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

/// `[LOCAL RULE — owner decision]` Overworld monster beam drop probability (`20%`),
/// independent of encounter gift boxes (`L-03`) and disabled in Home `9999` / dungeons / Abyss.
pub const OVERWORLD_MONSTER_BEAM_DROP_RATE_PCT: u64 = 20;

async fn handle_monster_dead<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::MonsterDeadReq = decode(raw)?;
    let mut tx = ctx.store.begin().await?;
    let result = async {
        let mut rsp = pb::MonsterDeadRsp {
            status: OK,
            monster_index: req.monster_index,
            drop_item: None,
        };
        let monster = ctx
            .catalog
            .monster_row(req.monster_id)
            .ok_or(StoreError::MissingConfig)?;
        let Some(active) = tx.load_active_dungeon(ctx.player).await? else {
            // [LOCAL RULE — L-04]: outside dungeons (exploration maps, excluding SceneGuide 100 and Home 9999),
            // each killed monster has a 20% chance to drop 1 colored beam item (`quantity = 1`).
            if !matches!(ctx.room.scene_id, 100 | 9999) {
                let run = format!("scene:{}:{}", ctx.room.scene_id, ctx.room.channel_id);
                if tx
                    .claim(ctx.player, ctx.request_key, "monster_dead", raw)
                    .await?
                    == MutationEffect::AlreadyApplied
                {
                    let rsp =
                        crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &run)
                            .await?;
                    return Ok((rsp, Default::default()));
                }
                let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
                if seed % 100 < OVERWORLD_MONSTER_BEAM_DROP_RATE_PCT {
                    let world =
                        ExplorationRepository::player_world_level(&mut tx, ctx.player).await?;
                    let unlocked = tx.load_unlocked_item_ids(ctx.player).await?;
                    if let Some(drop) = ctx
                        .catalog
                        .roll_overworld_monster_drop_gear(world, seed, &unlocked)
                    {
                        let (min, max) = ctx.catalog.world_level_gear_range(world);
                        let (items, _) =
                            crate::handlers::exploration::build_pending_chest_items_with_profile(
                                ctx.catalog,
                                &[(drop.item_id, drop.quantity)],
                                min,
                                max,
                                seed,
                                lh_catalog::GearRollProfile::NormalChest,
                            )?;
                        let wire = items
                            .iter()
                            .map(|item| {
                                crate::handlers::exploration::pending_item_to_detail(
                                    ctx.catalog,
                                    item,
                                )
                            })
                            .collect();
                        let slots: Vec<_> = items.into_iter().map(Some).collect();
                        if let Some(index) = tx
                            .insert_overworld_floor_drop(
                                ctx.player,
                                &run,
                                req.monster_index,
                                req.monster_id,
                                &slots,
                            )
                            .await?
                        {
                            rsp.drop_item = Some(pb::DropItem { index, items: wire });
                        }
                    }
                }
                tx.save_scoped_receipt(
                    ctx.player,
                    ctx.request_key,
                    Some(&run),
                    rsp.encode_to_vec(),
                )
                .await?;
                let progress = crate::progress_engine::consume(
                    &mut tx,
                    ctx,
                    &format!("kill:{run}:{}", ctx.request_key),
                    vec![ProgressEvent::MonsterKilled {
                        scene_id: ctx.room.scene_id,
                        monster_id: req.monster_id,
                        dungeon_id: None,
                    }],
                )
                .await?;
                return Ok((rsp, progress));
            }
            return Ok((rsp, Default::default()));
        };
        let Some(run) = active.run_id else {
            return Ok((rsp, Default::default()));
        };
        let abyss = ctx.catalog.dungeon_is_abyss(active.dungeon_id);
        let reward_id = if abyss {
            None
        } else {
            u32_field(monster, "reward_pool_i_d").filter(|&id| id != 0)
        };
        if tx
            .claim(ctx.player, ctx.request_key, "monster_dead", raw)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp =
                crate::settlement::replay_run(&mut tx, ctx.player, ctx.request_key, &run).await?;
            return Ok((rsp, Default::default()));
        }
        if !active.phase.can_record_monster_dead() {
            tracing::warn!(
                player_id = ctx.player.0,
                dungeon_id = active.dungeon_id,
                run_id = %run,
                monster_id = req.monster_index,
                phase = ?active.phase,
                reason = "monster_dead invalid phase",
                "monster_dead rejected"
            );
            return Err(DomainError::NotEligible.into());
        }
        let (lv, _) = tx.player_level_and_exp(ctx.player).await?;
        if let Some(reward_id) = reward_id
            && let Some(rewards) =
                resolve_reward(&mut tx, ctx.catalog, ctx.player, reward_id, lv).await?
            && !rewards.is_empty()
        {
            let world = ExplorationRepository::player_world_level(&mut tx, ctx.player).await?;
            let (min, max) = ctx.catalog.world_level_gear_range(world);
            let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
            let (items, _) = crate::handlers::exploration::build_pending_chest_items(
                ctx.catalog,
                &rewards,
                min,
                max,
                seed,
            )?;
            let wire = items
                .iter()
                .map(|item| crate::handlers::exploration::pending_item_to_detail(ctx.catalog, item))
                .collect();
            let slots: Vec<_> = items.into_iter().map(Some).collect();
            let index = if req.monster_index == 0 {
                tx.insert_overworld_floor_drop(
                    ctx.player,
                    &run,
                    req.monster_index,
                    req.monster_id,
                    &slots,
                )
                .await?
            } else {
                tx.insert_floor_drop(ctx.player, &run, req.monster_index, req.monster_id, &slots)
                    .await?
            }
            .ok_or(DomainError::AlreadyClaimed)?;
            rsp.drop_item = Some(pb::DropItem { index, items: wire });
        }
        tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&run), rsp.encode_to_vec())
            .await?;
        let progress_action = if req.monster_index == 0 {
            format!("kill:{run}:req:{}", ctx.request_key)
        } else {
            format!("kill:{run}:{}:{}", req.monster_index, req.monster_id)
        };
        let progress = crate::progress_engine::consume(
            &mut tx,
            ctx,
            &progress_action,
            vec![ProgressEvent::MonsterKilled {
                scene_id: ctx.room.scene_id,
                monster_id: req.monster_id,
                dungeon_id: Some(active.dungeon_id),
            }],
        )
        .await?;
        Ok((rsp, progress))
    }
    .await;
    let (rsp, progress) = finish(tx, result).await.unwrap_or_else(|err| {
        (
            pb::MonsterDeadRsp {
                status: map_status(&err),
                monster_index: req.monster_index,
                drop_item: None,
            },
            Default::default(),
        )
    });
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::MONSTER_DEAD_RSP,
        rsp.status,
        &rsp,
    ));
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

async fn handle_char_dead_or_revive<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
    is_dead: bool,
    now_secs: i64,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository,
{
    let (char_id, payload, rsp_id, scope) = if is_dead {
        let req: pb::CharacterDeadReq = decode(raw)?;
        (
            req.character_id,
            req.encode_to_vec(),
            cmd::CHARACTER_DEAD_RSP,
            "char_dead",
        )
    } else {
        let req: pb::CharacterReviveReq = decode(raw)?;
        (
            req.character_id,
            req.encode_to_vec(),
            cmd::CHARACTER_REVIVE_RSP,
            "char_revive",
        )
    };
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, scope, &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok(Default::default());
        }
        let owned = tx.owned_character_ids(ctx.player).await?;
        if !owned.contains(&char_id) {
            return Err(DomainError::CharacterNotFound.into());
        }
        if let Some(mut active) = tx.load_active_dungeon(ctx.player).await? {
            if !active.phase.can_change_vitals()
                || ![active.char1, active.char2, active.char3].contains(&char_id)
            {
                return Err(DomainError::NotEligible.into());
            }
            if is_dead {
                if !active.dead_chars.contains(&char_id) {
                    active.dead_chars.push(char_id);
                }
            } else {
                active.dead_chars.retain(|&c| c != char_id);
            }
            tx.upsert_active_dungeon(ctx.player, &active, now_secs)
                .await?;
        }
        if !is_dead {
            return Ok(Default::default());
        }
        crate::progress_engine::report(&mut tx, ctx, ProgressEvent::CharacterDied).await
    }
    .await;
    let (code, progress) = match finish(tx, res).await {
        Ok(progress) => (OK, progress),
        Err(e) => (map_status(&e), Default::default()),
    };
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        rsp_id,
        code,
        &pb::CharacterDeadRsp { status: code },
    ));
    crate::progress_engine::publish(&mut out, progress);
    Ok(out)
}

async fn handle_abyss_rank<S: CombatDungeonReader + UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError> {
    let friend = frame.msg_id == cmd::ABYSS_FRIEND_RANK_REQ;
    let (season, bonus) = if friend {
        let req: pb::AbyssFriendRankReq = decode(frame.payload)?;
        (req.season_id, 0)
    } else {
        let req: pb::AbyssAllServerRankReq = decode(frame.payload)?;
        (req.season_id, req.bonus_type)
    };
    let stages = ctx.catalog.abyss_non_challenge_stage_dungeons(season);
    let status = if stages.is_empty() || !(0..=3).contains(&bonus) {
        pb::StatusCode::Fail as i32
    } else {
        OK
    };
    let records = if status == OK {
        ctx.store.abyss_rank_candidates(season).await?
    } else {
        Vec::new()
    };
    if friend {
        // This offline profile has no authenticated friends graph. Return its
        // own rankable evidence instead of treating unrelated profiles as friends.
        let rank_list = records
            .into_iter()
            .filter(|(p, _)| p.id == ctx.player)
            .map(|(player_info, entries)| {
                let abyss_info = abyss_season_wire(ctx.catalog, season, entries, &BTreeMap::new());
                pb::AbyssFriendRankInfo {
                    player_info: Some(player_info.wire()),
                    abyss_info: Some(abyss_info),
                }
            })
            .collect();
        let rsp = pb::AbyssFriendRankRsp { status, rank_list };
        return Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::ABYSS_FRIEND_RANK_RSP,
            status,
            &rsp,
        )));
    }
    let mut rank_list: Vec<_> = records
        .into_iter()
        .filter_map(|(player_info, entries)| {
            let total_time = stages.iter().try_fold(0_u32, |sum, &stage| {
                let time = entries
                    .iter()
                    .filter(|entry| {
                        entry.dungeon_id == stage
                            && entry.bonus_type == bonus
                            && entry.finish_time > 0
                    })
                    .map(|entry| entry.finish_time)
                    .min()?;
                sum.checked_add(time)
            })?;
            Some(pb::AbyssAllServerRankInfo {
                season_id: season,
                total_time,
                player_info: Some(player_info.wire()),
            })
        })
        .collect();
    rank_list.sort_by_key(|r| (r.total_time, r.player_info.as_ref().map(|p| p.player_id)));
    rank_list.truncate(100);
    let rsp = pb::AbyssAllServerRankRsp { status, rank_list };
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::ABYSS_ALL_SERVER_RANK_RSP,
        status,
        &rsp,
    )))
}

async fn handle_abyss_info<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: CombatDungeonReader + UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository,
{
    let _: pb::AbyssInfoReq = decode(raw)?;
    let current = ctx.catalog.abyss_active_season_id(ctx.clock.unix_seconds());
    let mut seasons = Vec::new();
    for sid in [lh_catalog::ABYSS_REGULAR_SEASON_ID, current] {
        if !seasons.contains(&sid) && ctx.catalog.abyss_season_row(sid).is_some() {
            seasons.push(sid);
        }
    }
    if seasons.is_empty() {
        seasons.push(current);
    }

    let all_dungeons: BTreeMap<u32, DungeonRow> = ctx
        .store
        .load_all_dungeons(ctx.player)
        .await?
        .into_iter()
        .map(|d| (d.dungeon_id, d))
        .collect();

    let mut season_info = BTreeMap::new();
    for season_id in seasons {
        let entries = ctx.store.load_abyss_season(ctx.player, season_id).await?;
        let season = abyss_season_wire(ctx.catalog, season_id, entries, &all_dungeons);
        season_info.insert(season_id, season);
    }
    let mut tx = ctx.store.begin().await?;
    let result = async {
        let mut current_progress = Vec::new();
        for season in season_info.keys().copied() {
            let claimed = tx.load_abyss_claimed_conditions(ctx.player, season).await?;
            let snapshot =
                abyss_season_snapshot(&mut tx, ctx.catalog, ctx.player, season, &claimed).await?;
            current_progress.extend(
                snapshot
                    .into_iter()
                    .map(|entry| (entry.condition_id, entry.count, entry.met)),
            );
        }
        Ok(current_progress)
    }
    .await;
    let progress = finish(tx, result).await?;
    let mut out = HandlerOutput::reply(OutboundCommand::message(
        cmd::ABYSS_INFO_RSP,
        OK,
        &pb::AbyssInfoRsp {
            status: OK,
            abyss_info: Some(pb::AbyssInfo {
                season_info,
                player_id: ctx.player.0,
            }),
            in_progress_season_id: current,
        },
    ));
    emit_abyss_progress(&mut out, progress, None);
    Ok(out)
}

fn abyss_season_wire(
    catalog: &lh_catalog::Catalog,
    season_id: u32,
    entries: Vec<AbyssEntryRow>,
    all_dungeons: &BTreeMap<u32, DungeonRow>,
) -> pb::AbyssSeasonInfo {
    let stages = catalog.abyss_stage_dungeons(season_id);
    let regular = season_id == lh_catalog::ABYSS_REGULAR_SEASON_ID;
    let mut season = pb::AbyssSeasonInfo {
        season_id,
        ..Default::default()
    };
    for e in entries {
        if !stages.contains(&e.dungeon_id) {
            continue;
        }
        let mut abyss_teams = Vec::new();
        if e.char1 != 0 || e.char2 != 0 || e.char3 != 0 {
            abyss_teams.push(pb::Team {
                char1: e.char1,
                char2: e.char2,
                char3: e.char3,
            });
        }
        if e.alt_char1 != 0 || e.alt_char2 != 0 || e.alt_char3 != 0 {
            abyss_teams.push(pb::Team {
                char1: e.alt_char1,
                char2: e.alt_char2,
                char3: e.alt_char3,
            });
        }
        let finish_time = if e.finish_time > 0 || !regular {
            e.finish_time
        } else {
            all_dungeons
                .get(&e.dungeon_id)
                .filter(|d| d.finish_times > 0)
                .map_or(0, |d| {
                    u32::try_from(d.best_duration_ms.map_or(0, |time| time.0)).unwrap_or(u32::MAX)
                })
        };
        let info = pb::AbyssDungeonInfo {
            dungeon_id: e.dungeon_id,
            abyss_teams,
            finish_time,
            is_challenge: e.is_challenge,
        };
        match e.bonus_type {
            1 => {
                season.dungeon_info_50.insert(e.dungeon_id, info);
            }
            2 => {
                season.dungeon_info_0.insert(e.dungeon_id, info);
            }
            _ => {
                season.dungeon_info.insert(e.dungeon_id, info);
            }
        }
    }
    if regular {
        for &did in &stages {
            if season.dungeon_info.contains_key(&did) {
                continue;
            }
            if let Some(dg) = all_dungeons.get(&did)
                && dg.finish_times > 0
            {
                let mut abyss_teams = Vec::new();
                if dg.char1 != 0 || dg.char2 != 0 || dg.char3 != 0 {
                    abyss_teams.push(pb::Team {
                        char1: dg.char1,
                        char2: dg.char2,
                        char3: dg.char3,
                    });
                }
                season.dungeon_info.insert(
                    did,
                    pb::AbyssDungeonInfo {
                        dungeon_id: did,
                        abyss_teams,
                        finish_time: u32::try_from(dg.best_duration_ms.map_or(0, |time| time.0))
                            .unwrap_or(u32::MAX),
                        is_challenge: false,
                    },
                );
            }
        }
    }
    season
}
async fn handle_abyss_team_update<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository,
{
    let req: pb::AbyssTeamUpdateReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "abyss_team_update", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok(());
        }
        let Some(team) = req.abyss_team else {
            return Err(DomainError::InvalidInput.into());
        };
        if req.team_index > 1 {
            return Err(DomainError::InvalidInput.into());
        }
        let owned = tx.owned_character_ids(ctx.player).await?;
        let _ = validate_abyss_team([team.char1, team.char2, team.char3], &owned)?;
        let active_season = ctx.catalog.abyss_active_season_id(ctx.clock.unix_seconds());
        let (season_id, is_double) = ctx
            .catalog
            .abyss_find_stage_season(req.dungeon_id, active_season)
            .unwrap_or((ctx.catalog.abyss_latest_season_id(), false));
        if req.team_index == 1 && !is_double {
            return Err(DomainError::InvalidInput.into());
        }
        let mut entry = tx
            .load_abyss_entry_tx(ctx.player, season_id, req.bonus_type, req.dungeon_id)
            .await?
            .unwrap_or(AbyssEntryRow {
                season_id,
                bonus_type: req.bonus_type,
                dungeon_id: req.dungeon_id,
                ..Default::default()
            });
        entry.team_index = req.team_index;
        if req.team_index == 1 {
            let primary: BTreeSet<u32> = [entry.char1, entry.char2, entry.char3]
                .into_iter()
                .filter(|&c| c != 0)
                .collect();
            if [team.char1, team.char2, team.char3]
                .into_iter()
                .any(|c| c != 0 && primary.contains(&c))
            {
                return Err(DomainError::InvalidInput.into());
            }
            entry.alt_char1 = team.char1;
            entry.alt_char2 = team.char2;
            entry.alt_char3 = team.char3;
        } else {
            let alt: BTreeSet<u32> = [entry.alt_char1, entry.alt_char2, entry.alt_char3]
                .into_iter()
                .filter(|&c| c != 0)
                .collect();
            if [team.char1, team.char2, team.char3]
                .into_iter()
                .any(|c| c != 0 && alt.contains(&c))
            {
                return Err(DomainError::InvalidInput.into());
            }
            entry.char1 = team.char1;
            entry.char2 = team.char2;
            entry.char3 = team.char3;
        }
        tx.upsert_abyss_entry(ctx.player, &entry)
            .await
            .map_err(Into::into)
    }
    .await;
    let code = match finish(tx, res).await {
        Ok(()) => OK,
        Err(e) => map_status(&e),
    };
    Ok(HandlerOutput::reply(OutboundCommand::message(
        cmd::ABYSS_TEAM_UPDATE_RSP,
        code,
        &pb::AbyssTeamUpdateRsp { status: code },
    )))
}

async fn handle_abyss_team_switch<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::AbyssTeamSwitchReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let now_secs = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        let active = tx.load_active_dungeon(ctx.player).await?;
        if tx
            .claim(ctx.player, ctx.request_key, "abyss_team_switch", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return if let Some(active) = &active {
                let run = active.run_id.as_deref().ok_or(DomainError::NotEligible)?;
                replay_run(&mut tx, ctx.player, ctx.request_key, run).await
            } else {
                crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                    .await?
                    .ok_or_else(|| DomainError::AlreadyClaimed.into())
            };
        }
        if let Some(mut active) = active {
            if !ctx.catalog.dungeon_is_abyss(active.dungeon_id)
                || active.phase != DungeonPhase::Switching
                || active.part != 0
                || active.bonus_type != req.bonus_type
                || active.alt_team.iter().all(|&id| id == 0)
            {
                return Err(DomainError::NotEligible.into());
            }
            let run = active.run_id.clone().ok_or(DomainError::NotEligible)?;
            active.part = 1;
            active.phase = DungeonPhase::Fighting;
            active.anchor = None;
            // The first team has won its half. The second one counts when the dungeon is cleared.
            // Nothing that waits for won fights is announced, so there is no notice to send.
            crate::progress_engine::report(
                &mut tx,
                ctx,
                ProgressEvent::FightWon {
                    team: active.fighters(),
                },
            )
            .await?;
            [active.char1, active.char2, active.char3] = active.alt_team;
            tx.upsert_active_dungeon(ctx.player, &active, now_secs)
                .await?;
            let rsp = pb::AbyssTeamSwitchRsp {
                status: OK,
                team: Some(active.team_wire(ctx.catalog)),
            };
            tx.save_scoped_receipt(ctx.player, ctx.request_key, Some(&run), rsp.encode_to_vec())
                .await?;
            return Ok(rsp);
        }
        let active_season = ctx.catalog.abyss_active_season_id(ctx.clock.unix_seconds());
        let mut seen_seasons = std::collections::BTreeSet::new();
        let candidate_seasons: Vec<u32> = [
            lh_catalog::ABYSS_REGULAR_SEASON_ID,
            active_season,
            ctx.catalog.abyss_latest_season_id(),
        ]
        .into_iter()
        .chain(
            ctx.catalog
                .rows("Abyss", "abyss_season")
                .iter()
                .filter_map(|r| u32_field(r, "i_d")),
        )
        .filter(|season_id| *season_id != 0 && seen_seasons.insert(*season_id))
        .collect();
        for season_id in candidate_seasons {
            let rows = tx.load_abyss_season_tx(ctx.player, season_id).await?;
            if let Some(found) = rows.into_iter().find(|r| r.bonus_type == req.bonus_type) {
                let team = if found.alt_char1 != 0 || found.alt_char2 != 0 || found.alt_char3 != 0 {
                    [found.alt_char1, found.alt_char2, found.alt_char3]
                } else {
                    [found.char1, found.char2, found.char3]
                };
                let rsp = pb::AbyssTeamSwitchRsp {
                    status: OK,
                    team: Some(scene_team_wire(ctx.catalog, found.dungeon_id, team, &[])),
                };
                tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
                    .await?;
                return Ok(rsp);
            }
        }
        Err(DomainError::NotEligible.into())
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(HandlerOutput::reply(OutboundCommand::message(
            cmd::ABYSS_TEAM_SWITCH_RSP,
            OK,
            &rsp,
        ))),
        Err(e) => {
            let code = map_status(&e);
            Ok(HandlerOutput::reply(OutboundCommand::message(
                cmd::ABYSS_TEAM_SWITCH_RSP,
                code,
                &pb::AbyssTeamSwitchRsp {
                    status: code,
                    team: None,
                },
            )))
        }
    }
}

async fn abyss_progress(
    tx: &mut impl CombatDungeonRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    season: u32,
) -> Result<Vec<(u32, u64, bool)>, ServiceError> {
    let stages = catalog.abyss_stage_dungeons(season);
    let non_challenge_stages = catalog.abyss_non_challenge_stage_dungeons(season);
    let entries = tx.load_abyss_season_tx(player, season).await?;
    let regular = season == lh_catalog::ABYSS_REGULAR_SEASON_ID;
    let mut observed = BTreeMap::new();
    for id in stages {
        let mut stars = 0;
        let mut time = None;
        let mut clears = 0;
        for row in entries.iter().filter(|r| r.dungeon_id == id) {
            stars = stars.max(row.best_star);
            if row.finish_time > 0 {
                time = Some(time.map_or(u64::from(row.finish_time), |t: u64| {
                    t.min(u64::from(row.finish_time))
                }));
            }
        }
        if stars > 0 || time.is_some() {
            clears = 1;
        }
        if regular && let Some(d) = tx.load_dungeon_tx(player, id).await? {
            stars = stars.max(d.best_star);
            clears = clears.max(u64::from(d.finish_times));
            if time.is_none() {
                time = d.best_duration_ms.map(|ms| ms.0).filter(|&ms| ms > 0);
            }
        }
        observed.insert(id, (stars, time, clears));
    }
    let best_total_time = if non_challenge_stages.is_empty() {
        None
    } else if regular {
        non_challenge_stages.iter().try_fold(0_u64, |sum, id| {
            let t = observed.get(id).and_then(|(_, t, _)| *t)?;
            Some(sum.saturating_add(t))
        })
    } else {
        let bonus_types: BTreeSet<i32> = entries.iter().map(|r| r.bonus_type).collect();
        bonus_types
            .into_iter()
            .filter_map(|bonus| {
                non_challenge_stages.iter().try_fold(0_u64, |sum, &stage| {
                    let best = entries
                        .iter()
                        .filter(|r| {
                            r.dungeon_id == stage && r.bonus_type == bonus && r.finish_time > 0
                        })
                        .map(|r| u64::from(r.finish_time))
                        .min()?;
                    Some(sum.saturating_add(best))
                })
            })
            .min()
    };
    let records = catalog
        .abyss_season_conditions(season)
        .into_iter()
        .filter_map(|id| {
            let cfg = catalog.achieve_row(id)?;
            let actual = match u32_field(cfg, "new_achieve_condition")? {
                k @ (6 | 7) => {
                    let dungeon = u32::try_from(cfg["param"][0].as_u64()?).ok()?;
                    observed.get(&dungeon).map_or(0, |(stars, _, clears)| {
                        if k == 6 || *stars >= 3 { *clears } else { 0 }
                    })
                }
                58 => observed.values().map(|(s, _, _)| u64::from(*s)).sum(),
                59 => non_challenge_stages
                    .iter()
                    .filter(|id| observed.get(id).is_some_and(|(_, _, n)| *n > 0))
                    .count() as u64,
                60 => {
                    let limit = cfg["param"][0].as_u64()?;
                    u64::from(best_total_time.is_some_and(|t| t < limit))
                }
                _ => return None,
            };
            Some((
                id,
                actual,
                crate::progress_engine::require_count(catalog, id, actual).is_ok(),
            ))
        })
        .collect();
    Ok(records)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AbyssConditionSnapshot {
    pub season_id: u32,
    pub condition_id: u32,
    pub count: u64,
    pub met: bool,
    pub claimed: bool,
}

/// Build a complete per-season condition snapshot without dropping claimed conditions, so Unity's
/// `ConditionModel._ConditionSets` always instantiates `ConditionData` for claimed rewards.
pub async fn abyss_season_snapshot(
    tx: &mut impl CombatDungeonRepository,
    catalog: &lh_catalog::Catalog,
    player: PlayerId,
    season_id: u32,
    claimed: &BTreeSet<u32>,
) -> Result<Vec<AbyssConditionSnapshot>, ServiceError> {
    let rows = abyss_progress(tx, catalog, player, season_id).await?;
    Ok(rows
        .into_iter()
        .map(|(condition_id, raw_count, raw_met)| {
            let is_claimed = claimed.contains(&condition_id);
            let count = if is_claimed {
                let goal = u64::from(catalog.achieve_count_param(condition_id).max(1));
                raw_count.max(goal)
            } else {
                raw_count
            };
            AbyssConditionSnapshot {
                season_id,
                condition_id,
                count,
                met: raw_met || is_claimed,
                claimed: is_claimed,
            }
        })
        .collect())
}

fn emit_abyss_progress(out: &mut HandlerOutput, progress: Vec<(u32, u64, bool)>, now: Option<i64>) {
    let mut counters = Vec::new();
    let mut milestones = Vec::new();
    for (achieve_id, count, met) in progress {
        counters.push(pb::Achieve { achieve_id, count });
        if met && let Some(now) = now {
            milestones.push(pb::FinishAchieveInfo {
                achieve_id,
                finish_time: now,
            });
        }
    }
    crate::progress_engine::publish_achieves(out, counters, milestones);
}

async fn handle_abyss_quest_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::AbyssQuestRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "abyss_quest_reward", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        let reward_id = ctx
            .catalog
            .abyss_season_achieve_reward(req.season_id, req.condition_id)
            .ok_or(StoreError::MissingConfig)?;
        let actual = abyss_progress(&mut tx, ctx.catalog, ctx.player, req.season_id)
            .await?
            .into_iter()
            .find(|row| row.0 == req.condition_id)
            .map(|row| row.1)
            .ok_or(StoreError::MissingConfig)?;
        crate::progress_engine::require_count(ctx.catalog, req.condition_id, actual)?;
        if !tx
            .claim_abyss_quest(ctx.player, req.season_id, req.condition_id)
            .await?
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant = crate::settlement::settle_progress_reward(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.condition_id,
            reward_id,
        )
        .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::AbyssQuestRewardRsp {
            status: OK,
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
                cmd::ABYSS_QUEST_REWARD_RSP,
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
                cmd::ABYSS_QUEST_REWARD_RSP,
                code,
                &pb::AbyssQuestRewardRsp {
                    status: code,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

async fn handle_br_quest_reward<S>(
    ctx: &CommandContext<'_, S>,
    raw: &[u8],
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    let req: pb::BossRushQuestRewardReq = decode(raw)?;
    let payload = req.encode_to_vec();
    let mut tx = ctx.store.begin().await?;
    let res = async {
        if tx
            .claim(ctx.player, ctx.request_key, "br_quest_reward", &payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = crate::settlement::replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        let reward_id = ctx
            .catalog
            .boss_rush_achieve_reward(req.season_id, req.achieve_id)
            .ok_or(StoreError::MissingConfig)?;
        let kind = ctx
            .catalog
            .achieve_row(req.achieve_id)
            .and_then(|r| u32_field(r, "new_achieve_condition"));
        if kind != Some(178) {
            return Err(StoreError::MissingConfig.into());
        }
        let state = tx.load_boss_rush_tx(ctx.player, req.season_id).await?;
        crate::progress_engine::require_count(ctx.catalog, req.achieve_id, state.best_total_score)?;
        if !tx
            .claim_boss_rush_achieve(ctx.player, req.season_id, req.achieve_id)
            .await?
        {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant = crate::settlement::settle_progress_reward(
            &mut tx,
            ctx.catalog,
            ctx.player,
            req.achieve_id,
            reward_id,
        )
        .await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::BossRushQuestRewardRsp {
            status: OK,
            season_id: req.season_id,
            achieve_id: req.achieve_id,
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
                cmd::BOSS_RUSH_QUEST_REWARD_RSP,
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
                cmd::BOSS_RUSH_QUEST_REWARD_RSP,
                code,
                &pb::BossRushQuestRewardRsp {
                    status: code,
                    season_id: req.season_id,
                    achieve_id: req.achieve_id,
                    rewards: Vec::new(),
                },
            )))
        }
    }
}

pub fn dungeon_wire(row: &DungeonRow) -> pb::DungeonData {
    let to_vec = |arr: Option<[i32; 4]>| {
        arr.map(|[x, y, z, dp]| pb::Vector3 {
            x,
            y,
            z,
            decimal_places: dp.max(0) as u32,
        })
    };
    pb::DungeonData {
        dungeon_id: row.dungeon_id,
        all_task_finished: row.all_task_finished,
        enter_times: row.enter_times,
        exit_times: row.exit_times,
        finish_times: row.finish_times,
        coins: row.coins.clone(),
        last_finish_time: row.last_finish_time,
        task_finish_reward: row.task_finish_reward,
        star_reward: row.star_reward,
        monsters: row.monsters.clone(),
        char1: row.char1,
        char2: row.char2,
        char3: row.char3,
        last_enter_time: row.last_enter_time,
        pos: to_vec(row.pos),
        rot: to_vec(row.rot),
        is_open_secret_box: row.is_open_secret_box,
    }
}

fn dungeon_star_timers(row: &Value) -> [u32; 3] {
    ["star_timer1", "star_timer2", "star_timer3"]
        .map(|field| u32_field(row, field).unwrap_or_default())
}

fn vector3_to_meters(v: &pb::Vector3) -> [f64; 3] {
    let dp = if v.decimal_places == 0 {
        2
    } else {
        v.decimal_places.min(9)
    };
    let scale = 10_f64.powi(dp as i32);
    [
        f64::from(v.x) / scale,
        f64::from(v.y) / scale,
        f64::from(v.z) / scale,
    ]
}

fn scene_team_wire(
    catalog: &lh_catalog::Catalog,
    dungeon_id: u32,
    chars: [u32; 3],
    dead: &[u32],
) -> pb::SceneTeam {
    let spawns = catalog.dungeon_spawn_points(dungeon_id);
    let to_v3 = |[x, y, z]: [f64; 3]| pb::Vector3 {
        x: (x * 100.0).round() as i32,
        y: (y * 100.0).round() as i32,
        z: (z * 100.0).round() as i32,
        decimal_places: 2,
    };
    let mk = |(index, cid): (usize, u32)| {
        if cid == 0 {
            return None;
        }
        let spawn = spawns.get(index).or_else(|| spawns.first());
        Some(pb::SceneCharacter {
            char_id: cid,
            is_dead: dead.contains(&cid),
            pos: spawn.map(|&(p, _)| to_v3(p)),
            rot: spawn.map(|&(_, r)| to_v3(r)),
            ..Default::default()
        })
    };
    pb::SceneTeam {
        char1: mk((0, chars[0])),
        char2: mk((1, chars[1])),
        char3: mk((2, chars[2])),
    }
}

pub fn boss_rush_stage_wire(s: &BossRushStageRecord) -> pb::BossRushStageInfo {
    pb::BossRushStageInfo {
        stage_index: s.stage_index,
        best_score: s.best_score,
        is_passed: s.is_passed,
        total_score: s.total_score,
        total_damage_hp: s.total_damage_hp,
        total_consume_time: s.total_consume_time,
        teams: s
            .teams
            .iter()
            .map(|team| pb::BossRushSeasonDetailStageTeam {
                characters: team.characters.clone(),
                total_damage_hp: team.total_damage_hp,
                total_consume_time: team.total_consume_time,
            })
            .collect(),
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
