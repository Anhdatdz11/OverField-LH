use super::{
    BossRushAttempt, BossRushStageRecord, BossRushStateRow, BossRushTeamRecord,
    CombatDungeonRepository, boss_rush_stage_wire,
};
use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        account_and_social::{AccountSocialRepository, send_system_mail_tx},
        exploration::ExplorationRepository,
        item_ops::{InventoryDebits, OK, map_status, reply_bytes, resolve_reward},
    },
    ports::{CommandContext, HandlerOutput, InboundCommand, Repository, StoreError, UnitOfWork},
    settlement::SettlementReceiptRepository,
};
use lh_catalog::Catalog;
use lh_domain::{
    DomainError,
    combat::{BossRushPhase, boss_damage_counted, validate_boss_rush_stage_team},
};
use lh_proto::{commands as cmd, pb};
use lh_types::{CombatTick, MsgId, PlayerId};
use prost::Message;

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
    let mut debits = InventoryDebits::default();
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
        let reply = apply(ctx, &mut tx, &mut state, &mut debits, action).await?;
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
    let mut output = reply_bytes(rsp_id, status, body);
    if status == OK {
        debits.push_notice(&mut output, ctx.catalog);
    }
    Ok(output)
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
    debits: &mut InventoryDebits,
    action: Action,
) -> Result<Vec<u8>, ServiceError> {
    let season = state.season_id;
    let now = ctx.clock.unix_seconds();
    // A team that was still fighting when the hour ran out may hand in its result.
    if !matches!(action, Action::Settle(_)) && state.attempt.ends_at <= now {
        end_challenge(state);
    }
    use BossRushPhase::{Fighting, Idle, Selected, TeamCommitted};
    let phase = state.attempt.phase;
    let index = match action {
        Action::Terminate => {
            end_challenge(state);
            return Ok(pb::BossRushTerminateChallengeRsp {
                status: OK,
                season_id: season,
            }
            .encode_to_vec());
        }
        Action::Select(index) => index,
        _ if phase == Idle => return Err(DomainError::NotEligible.into()),
        _ => state.current_stage_index,
    };
    let stage = if matches!(action, Action::Select(_)) {
        ctx.catalog
            .boss_rush_stage_open(season, index, ctx.clock.client_millis().div_euclid(1_000))
    } else {
        ctx.catalog
            .boss_rush_stages(season)
            .into_iter()
            .find(|stage| stage.stage_index == index)
            .filter(|stage| stage.dungeon_id == state.attempt.dungeon_id)
    }
    .ok_or(DomainError::NotEligible)?;
    match action {
        // `Text_BossRush_Tips3`: one ticket opens the challenge, whatever happens in it.
        Action::Select(_) if phase == Idle => {
            let rules = ctx
                .catalog
                .boss_rush_challenge_rules(season)
                .ok_or(StoreError::MissingConfig)?;
            if let Some(ticket) = rules.ticket {
                debits.spend(tx, ctx.player, ticket, 1).await?;
            }
            state.current_stage_index = index;
            let row = stage_row(state, index);
            let previous = row.clone();
            *row = BossRushStageRecord {
                stage_index: index,
                best_score: previous.best_score,
                is_passed: previous.is_passed,
                ..Default::default()
            };
            state.used_characters.clear();
            state.attempt = BossRushAttempt {
                dungeon_id: stage.dungeon_id,
                phase: Selected,
                ends_at: now.saturating_add(rules.seconds),
                previous: Some(previous),
                ..Default::default()
            };
            Ok(pb::BossRushStartChallengeRsp {
                status: OK,
                season_id: season,
                stage_info: Some(boss_rush_stage_wire(stage_row(state, index))),
            }
            .encode_to_vec())
        }
        // Also after a team left without a result, such as when the game was closed in the fight.
        Action::Enter(team) if phase != Idle => {
            let owned = tx.owned_character_ids(ctx.player).await?;
            let fought = state.used_characters.iter().copied().collect();
            state.attempt.pending_characters =
                validate_boss_rush_stage_team(&team, &owned, &fought)?;
            state.attempt.phase = TeamCommitted;
            Ok(pb::BossRushEnterStageRsp {
                status: OK,
                season_id: season,
                battle_info: Some(pb::BossRushStageBattleInfo {
                    stage_index: index,
                    trigger_id: state.attempt.trigger_id,
                    monsters: state
                        .attempt
                        .monsters
                        .iter()
                        .map(|&(monster_id, remain_hp)| pb::MonsterInfo {
                            monster_id,
                            remain_hp,
                        })
                        .collect(),
                }),
            }
            .encode_to_vec())
        }
        Action::Start if phase == TeamCommitted && !state.attempt.pending_characters.is_empty() => {
            let tick = ctx.clock.combat_tick();
            state.attempt.phase = Fighting;
            state.attempt.started_tick = Some(tick.millis);
            state.attempt.clock_id = tick.clock_id;
            state.battle_start_time = ctx.clock.client_millis();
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
            if battle.stage_index != index {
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
            let remaining = stage
                .max_hp
                .saturating_sub(stage_row(state, index).total_damage_hp);
            let damage = boss_damage_counted(req.total_damage_hp, req.win, remaining, elapsed)?;
            let consume_ms = i64::try_from(elapsed.0).map_err(|_| DomainError::InvalidInput)?;
            let best = record_battle(state, index, damage, consume_ms, req.win);
            state.total_rank_ratio = ctx
                .catalog
                .boss_rush_rank_ratio(season, state.best_total_score);
            // The client names its own spot and monsters here and expects them back when the next
            // team enters: `DungeonSystem.InitDungeon`, `MonsterAllNodeController.DoCreateMonster`.
            state.attempt.trigger_id = battle.trigger_id;
            for monster in battle.monsters {
                match state
                    .attempt
                    .monsters
                    .iter_mut()
                    .find(|(id, _)| *id == monster.monster_id)
                {
                    Some(known) => known.1 = monster.remain_hp,
                    None => state
                        .attempt
                        .monsters
                        .push((monster.monster_id, monster.remain_hp)),
                }
            }
            state.attempt.phase = Selected;
            state.attempt.started_tick = None;
            state.battle_start_time = 0;
            if req.win || damage == remaining || state.attempt.ends_at <= now {
                end_challenge(state);
            }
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

/// Sends the reward for the final rank of every season that is over (`string_help` 1005 and mail 25,
/// "本赛季已结束，根据您的排名发放以下奖励。"). A season pays once, and only who scored in it.
pub async fn send_season_rewards_tx(
    tx: &mut (impl CombatDungeonRepository + AccountSocialRepository),
    catalog: &Catalog,
    player: PlayerId,
    now: i64,
) -> Result<(), ServiceError> {
    const SEASON_MAIL: u32 = 25;
    for season in catalog.boss_rush_seasons_ended(now) {
        let state = tx.load_boss_rush_tx(player, season).await?;
        let ratio = known_rank(catalog, &state);
        let (Some(reward), Some(template), Some(window)) = (
            catalog.boss_rush_rank_reward(season, ratio),
            catalog.mail_template(SEASON_MAIL),
            catalog.boss_rush_window(season),
        ) else {
            continue;
        };
        let items = resolve_reward(tx, catalog, player, reward, 1)
            .await?
            .unwrap_or_default();
        let receipt = format!(r#"{{"rank_ratio":{ratio}}}"#);
        if items.is_empty()
            || !tx
                .claim_onboarding_effect(player, 1, &format!("boss_rush_rank:{season}"), &receipt)
                .await?
        {
            continue;
        }
        let mails = tx.list_mails_tx(player).await?;
        // The original server may have paid an imported save already.
        if mails
            .iter()
            .any(|mail| mail.model_id == SEASON_MAIL && mail.send_time >= window.end)
        {
            continue;
        }
        let items = items
            .into_iter()
            .map(|(id, count)| (id, i64::from(count)))
            .collect();
        send_system_mail_tx(tx, player, &mails, SEASON_MAIL, template, items, now).await?;
    }
    Ok(())
}

/// The stored rank, or the rank of a score that was made before ranks were counted.
fn known_rank(catalog: &Catalog, state: &BossRushStateRow) -> u32 {
    match state.total_rank_ratio {
        0 => catalog.boss_rush_rank_ratio(state.season_id, state.best_total_score),
        known => known,
    }
}

/// Brings a season up to date for a player who looks at its screen: a challenge whose hour is over
/// ends, and an older score gets its rank.
pub async fn refresh_season<S: UnitOfWork>(
    store: &S,
    catalog: &Catalog,
    player: PlayerId,
    season: u32,
    now: i64,
) -> Result<(), ServiceError>
where
    for<'a> S::Transaction<'a>: CombatDungeonRepository,
{
    let mut tx = store.begin().await?;
    let result = async {
        let mut state = tx.load_boss_rush_tx(player, season).await?;
        let idle = state.attempt.phase == BossRushPhase::Idle && state.used_characters.is_empty();
        let overdue = !idle && state.attempt.ends_at <= now;
        if overdue {
            end_challenge(&mut state);
        }
        let rank = known_rank(catalog, &state);
        if overdue || rank != state.total_rank_ratio {
            state.total_rank_ratio = rank;
            tx.save_boss_rush(player, &state).await?;
        }
        Ok(())
    }
    .await;
    finish(tx, result).await
}

/// The characters are free again, and the stage keeps the better of the two results
/// (`string_help` 1005, `Text_BossRush_Tips7`).
fn end_challenge(state: &mut BossRushStateRow) {
    if let Some(previous) = state.attempt.previous.take() {
        let row = stage_row(state, previous.stage_index);
        if previous.best_score > 0 && previous.best_score >= row.total_score {
            *row = BossRushStageRecord {
                best_score: row.best_score.max(previous.best_score),
                is_passed: row.is_passed || previous.is_passed,
                ..previous
            };
        }
    }
    state.attempt = BossRushAttempt::default();
    state.used_characters.clear();
    state.current_stage_index = -1;
    state.battle_start_time = 0;
}

fn stage_row(state: &mut BossRushStateRow, index: i32) -> &mut BossRushStageRecord {
    let at = state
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
    &mut state.stages[at]
}

/// Adds one team's fight to the running challenge. Its score is the damage of all its teams.
fn record_battle(
    state: &mut BossRushStateRow,
    index: i32,
    damage: u64,
    elapsed: i64,
    won: bool,
) -> u64 {
    let characters = std::mem::take(&mut state.attempt.pending_characters);
    state.used_characters.extend(&characters);
    let row = stage_row(state, index);
    row.total_damage_hp = row.total_damage_hp.saturating_add(damage);
    row.total_score = row.total_damage_hp;
    row.total_consume_time = row.total_consume_time.saturating_add(elapsed);
    row.best_score = row.best_score.max(row.total_score);
    row.is_passed |= won;
    row.teams.push(BossRushTeamRecord {
        characters,
        total_damage_hp: damage,
        total_consume_time: elapsed,
    });
    let best = row.best_score;
    state.best_total_score = state
        .stages
        .iter()
        .map(|stage| stage.best_score)
        .fold(0, u64::saturating_add);
    best
}
