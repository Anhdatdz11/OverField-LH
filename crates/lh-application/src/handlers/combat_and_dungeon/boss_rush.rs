use super::{
    BossRushAttempt, BossRushStageRecord, BossRushStateRow, BossRushTeamRecord,
    CombatDungeonRepository, boss_rush_stage_wire,
};
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        exploration::ExplorationRepository,
        item_ops::{OK, map_status, reply_bytes},
    },
    ports::{CommandContext, HandlerOutput, InboundCommand, Repository, StoreError, UnitOfWork},
    settlement::SettlementReceiptRepository,
};
use lh_domain::{
    DomainError,
    combat::{
        BossRushPhase, compute_boss_rush_score, validate_boss_result, validate_boss_rush_stage_team,
    },
};
use lh_proto::{commands as cmd, pb};
use lh_types::{CombatTick, MsgId};
use prost::Message;
use std::collections::BTreeSet;

enum Action {
    Select(i32),
    Enter(Vec<u32>),
    Start,
    Settle(pb::BossRushLeaveStageReq),
    Terminate,
}

pub(super) async fn handle<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    for<'a> S::Transaction<'a>: CombatDungeonRepository + ExplorationRepository,
{
    macro_rules! route {
        ($req:ident, $rsp:ident, $scope:literal, $action:expr) => {{
            let req =
                pb::$req::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
            (req.season_id, cmd::$rsp, $scope, $action(req))
        }};
    }
    let (season, rsp_id, scope, action) = match frame.msg_id {
        cmd::BOSS_RUSH_START_CHALLENGE_REQ => route!(
            BossRushStartChallengeReq,
            BOSS_RUSH_START_CHALLENGE_RSP,
            "br_select",
            |r: pb::BossRushStartChallengeReq| Action::Select(r.stage_index)
        ),
        cmd::BOSS_RUSH_ENTER_STAGE_REQ => route!(
            BossRushEnterStageReq,
            BOSS_RUSH_ENTER_STAGE_RSP,
            "br_enter",
            |r: pb::BossRushEnterStageReq| Action::Enter(r.characters)
        ),
        cmd::BOSS_RUSH_START_BATTLE_REQ => route!(
            BossRushStartBattleReq,
            BOSS_RUSH_START_BATTLE_RSP,
            "br_start",
            |_| Action::Start
        ),
        cmd::BOSS_RUSH_LEAVE_STAGE_REQ => route!(
            BossRushLeaveStageReq,
            BOSS_RUSH_LEAVE_STAGE_RSP,
            "br_settle",
            Action::Settle
        ),
        cmd::BOSS_RUSH_TERMINATE_CHALLENGE_REQ => route!(
            BossRushTerminateChallengeReq,
            BOSS_RUSH_TERMINATE_CHALLENGE_RSP,
            "br_stop",
            |_| Action::Terminate
        ),
        _ => return Err(StoreError::InvalidSceneRequest.into()),
    };
    let mut tx = ctx.store.begin().await?;
    let result = async {
        if tx
            .claim(ctx.player, ctx.request_key, scope, frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return tx
                .load_action_receipt(ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        ctx.catalog
            .boss_rush_season_row(season)
            .ok_or(StoreError::MissingConfig)?;
        let mut state = tx.load_boss_rush_tx(ctx.player, season).await?;
        let reply = apply(ctx, &mut tx, &mut state, action).await?;
        tx.save_boss_rush(ctx.player, &state).await?;
        tx.save_action_receipt(ctx.player, ctx.request_key, reply.clone())
            .await?;
        Ok(reply)
    }
    .await;
    let (status, body) = match finish(tx, result).await {
        Ok(body) => (OK, body),
        Err(error) => {
            let status = map_status(&error);
            (status, failure(rsp_id, season, status))
        }
    };
    Ok(reply_bytes(rsp_id, status, body))
}

fn stage_info(state: &BossRushStateRow, index: i32) -> pb::BossRushStageInfo {
    state
        .stages
        .iter()
        .find(|row| row.stage_index == index)
        .map(boss_rush_stage_wire)
        .unwrap_or(pb::BossRushStageInfo {
            stage_index: index,
            ..Default::default()
        })
}

fn failure(msg: MsgId, season: u32, status: i32) -> Vec<u8> {
    match msg {
        cmd::BOSS_RUSH_START_CHALLENGE_RSP => pb::BossRushStartChallengeRsp {
            status,
            season_id: season,
            ..Default::default()
        }
        .encode_to_vec(),
        cmd::BOSS_RUSH_ENTER_STAGE_RSP => pb::BossRushEnterStageRsp {
            status,
            season_id: season,
            ..Default::default()
        }
        .encode_to_vec(),
        cmd::BOSS_RUSH_START_BATTLE_RSP => pb::BossRushStartBattleRsp {
            status,
            season_id: season,
            ..Default::default()
        }
        .encode_to_vec(),
        cmd::BOSS_RUSH_LEAVE_STAGE_RSP => pb::BossRushLeaveStageRsp {
            status,
            ..Default::default()
        }
        .encode_to_vec(),
        _ => pb::BossRushTerminateChallengeRsp {
            status,
            season_id: season,
        }
        .encode_to_vec(),
    }
}

async fn apply<S: UnitOfWork>(
    ctx: &CommandContext<'_, S>,
    tx: &mut impl CombatDungeonRepository,
    state: &mut BossRushStateRow,
    action: Action,
) -> Result<Vec<u8>, ServiceError> {
    let season = state.season_id;
    if matches!(action, Action::Terminate) {
        clear_attempt(state);
        return Ok(pb::BossRushTerminateChallengeRsp {
            status: OK,
            season_id: season,
        }
        .encode_to_vec());
    }
    let index = match action {
        Action::Select(index) => index,
        _ => state.current_stage_index,
    };
    let stage = ctx
        .catalog
        .boss_rush_stage_open(season, index, ctx.clock.client_millis().div_euclid(1_000))
        .ok_or(DomainError::NotEligible)?;
    if !matches!(action, Action::Select(_)) && state.attempt.dungeon_id != stage.dungeon_id {
        return Err(DomainError::NotEligible.into());
    }
    use BossRushPhase::{Fighting, Idle, Selected, TeamCommitted};
    let phase = state.attempt.phase;
    match action {
        Action::Select(_) if phase == Idle => {
            state.current_stage_index = index;
            if !state.stages.iter().any(|row| row.stage_index == index) {
                state.stages.push(BossRushStageRecord {
                    stage_index: index,
                    ..Default::default()
                });
            }
            state.attempt = BossRushAttempt {
                dungeon_id: stage.dungeon_id,
                phase: Selected,
                ..Default::default()
            };
            Ok(pb::BossRushStartChallengeRsp {
                status: OK,
                season_id: season,
                stage_info: Some(stage_info(state, index)),
            }
            .encode_to_vec())
        }
        Action::Enter(team) if phase == Selected => {
            let owned = tx.owned_character_ids(ctx.player).await?;
            let locked = state
                .stages
                .iter()
                .filter(|stage| stage.stage_index != index)
                .flat_map(stage_characters)
                .collect();
            state.attempt.pending_characters =
                validate_boss_rush_stage_team(&team, &owned, &locked)?;
            state.attempt.phase = TeamCommitted;
            let dungeon = ctx
                .catalog
                .dungeon_row(stage.dungeon_id)
                .ok_or(StoreError::MissingConfig)?;
            // The catalog's cap describes the boss encounter as a whole. Keep
            // per-monster HP unset where no per-monster join is available.
            let ids: Vec<_> = dungeon["monster_i_ds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| u32::try_from(id.as_u64()?).ok())
                .collect();
            let remain_hp = if ids.len() == 1 {
                u32::try_from(stage.max_hp).unwrap_or(0)
            } else {
                0
            };
            let monsters = ids
                .into_iter()
                .map(|monster_id| pb::MonsterInfo {
                    monster_id,
                    remain_hp,
                })
                .collect();
            Ok(pb::BossRushEnterStageRsp {
                status: OK,
                season_id: season,
                battle_info: Some(pb::BossRushStageBattleInfo {
                    stage_index: index,
                    trigger_id: stage.dungeon_id,
                    monsters,
                }),
            }
            .encode_to_vec())
        }
        Action::Start if phase == TeamCommitted && !state.attempt.pending_characters.is_empty() => {
            let tick = ctx.clock.combat_tick();
            state.attempt.phase = Fighting;
            state.attempt.started_tick = Some(tick.millis);
            state.attempt.clock_id = tick.clock_id;
            state.battle_start_time = ctx.clock.client_millis().div_euclid(1_000);
            Ok(pb::BossRushStartBattleRsp {
                status: OK,
                season_id: season,
                stage_index: index,
                battle_start_time: state.battle_start_time,
            }
            .encode_to_vec())
        }
        Action::Settle(req)
            if phase == Fighting && !state.attempt.pending_characters.is_empty() =>
        {
            let battle = req.battle_info.ok_or(DomainError::InvalidInput)?;
            if battle.stage_index != index
                || (battle.trigger_id != 0 && battle.trigger_id != stage.dungeon_id)
            {
                return Err(DomainError::InvalidInput.into());
            }
            let start = CombatTick {
                clock_id: state.attempt.clock_id,
                millis: state.attempt.started_tick.ok_or(DomainError::NotEligible)?,
            };
            let elapsed = ctx
                .clock
                .combat_tick()
                .duration_since(start)
                .ok_or(DomainError::NotEligible)?;
            validate_boss_result(req.total_damage_hp, req.win, stage.max_hp, elapsed)?;
            let consume_ms = i64::try_from(elapsed.0).map_err(|_| DomainError::InvalidInput)?;
            let score = compute_boss_rush_score(req.total_damage_hp, stage.max_hp, req.win);
            let best = record_battle(
                state,
                index,
                req.total_damage_hp,
                consume_ms,
                score,
                req.win,
            );
            clear_attempt(state);
            Ok(pb::BossRushLeaveStageRsp {
                status: OK,
                stage_best_score: best,
                best_total_score: state.best_total_score,
                total_rank_ratio: state.total_rank_ratio,
            }
            .encode_to_vec())
        }
        _ => Err(DomainError::NotEligible.into()),
    }
}

fn stage_characters(stage: &BossRushStageRecord) -> impl Iterator<Item = u32> + '_ {
    stage
        .characters
        .iter()
        .chain(stage.teams.iter().flat_map(|team| team.characters.iter()))
        .copied()
}

fn clear_attempt(state: &mut BossRushStateRow) {
    state.attempt = BossRushAttempt::default();
    state.current_stage_index = -1;
    state.battle_start_time = 0;
}

fn record_battle(
    state: &mut BossRushStateRow,
    index: i32,
    damage: u64,
    elapsed: i64,
    score: u64,
    won: bool,
) -> u64 {
    let roster = std::mem::take(&mut state.attempt.pending_characters);
    let i = state
        .stages
        .iter()
        .position(|row| row.stage_index == index)
        .unwrap_or_else(|| {
            state.stages.push(BossRushStageRecord {
                stage_index: index,
                ..Default::default()
            });
            state.stages.len() - 1
        });
    let row = &mut state.stages[i];
    row.best_score = row.best_score.max(score);
    row.total_score = row.total_score.saturating_add(score);
    row.total_damage_hp = row.total_damage_hp.saturating_add(damage);
    row.total_consume_time = row.total_consume_time.saturating_add(elapsed);
    row.is_passed |= won;
    if let Some(team) = row.teams.iter_mut().find(|t| t.characters == roster) {
        team.total_damage_hp = team.total_damage_hp.saturating_add(damage);
        team.total_consume_time = team.total_consume_time.saturating_add(elapsed);
    } else {
        row.teams.push(BossRushTeamRecord {
            characters: roster,
            total_damage_hp: damage,
            total_consume_time: elapsed,
        });
    }
    let best = row.best_score;
    state.used_characters = state
        .stages
        .iter()
        .flat_map(stage_characters)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    state.best_total_score = state
        .stages
        .iter()
        .map(|s| s.best_score)
        .fold(0, u64::saturating_add);
    best
}
