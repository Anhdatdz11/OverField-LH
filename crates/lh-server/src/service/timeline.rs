use super::{Mode, Replies, send};
use anyhow::Result;
use lh_application::{
    handlers::{
        economy_and_inventory::EconomyRepository,
        events_and_activities::{
            ActivitiesRepository, build_activity_change_notice_for, build_activity_gift_notice,
            build_activity_quest_notice, build_activity_regular_notice,
            build_battle_pass_notice_for_tx, build_turntable_data_notice,
            collect_activity_achieves_tx, resolve_active_battle_pass_tx,
        },
        exploration::gather_usage_wire,
        item_ops::{
            BatchInventoryRepository, ITEM_ENERGY, ITEM_GAME_COIN, ITEM_VITALITY, stack_detail,
        },
        life_and_crafting::{build_life_skill_level_up_notice, settle_due_life_skills_tx},
        progression::{DailyTaskState, ProgressionRepository, ensure_daily_tasks_tx},
        world_and_scene::{SceneReader, SceneRepository},
    },
    ports::{Clock, Repository, UnitOfWork},
};
use lh_domain::economy::{cn_day_number, cn_week_number, compute_time_recovery, shop_reset_after};
use lh_net::{Frame, FrameCodec};
use lh_proto::{commands as cmd, pb};
use lh_store_sqlite::SqliteStore;
use lh_types::PlayerId;
use tokio::net::TcpStream;
use tokio_util::codec::Framed;

/// The game day whose Boss Rush tickets were handed out.
const BOSS_RUSH_TICKET_DAY: &str = "boss_rush_ticket_day";
/// From when the wait for the next game coin counts, in Unix seconds.
const GAME_COIN_SINCE: &str = "game_coin_since";

#[derive(Default)]
pub(super) struct Schedule {
    last_checkpoint_ms: i64,
    high_water_ms: i64,
    next_study: Option<i64>,
}

impl Schedule {
    pub(super) async fn advance(
        &mut self,
        store: &SqliteStore,
        mode: &Mode,
        player: PlayerId,
        clock: &mut RequestTime,
    ) -> Result<CatchUp> {
        let changes = advance(store, mode, player, clock).await?;
        self.last_checkpoint_ms = clock.host_ms;
        self.high_water_ms = clock.host_ms;
        self.refresh_study(store, player).await?;
        Ok(changes)
    }

    pub(super) async fn refresh_study(
        &mut self,
        store: &SqliteStore,
        player: PlayerId,
    ) -> Result<()> {
        self.next_study = store.next_study_finish(player).await?;
        Ok(())
    }

    pub(super) fn due(&mut self, clock: &mut RequestTime, request: lh_types::MsgId) -> bool {
        self.high_water_ms = self.high_water_ms.max(clock.host_ms);
        clock.host_ms = self.high_water_ms;
        if request == cmd::PLAYER_SCENE_RECORD_REQ {
            return false;
        }
        // Pings can settle an actual deadline, but never trigger a periodic write.
        if self
            .next_study
            .is_some_and(|end| end <= clock.unix_seconds())
        {
            return true;
        }
        lh_domain::economy::timeline_due(
            self.last_checkpoint_ms,
            clock.host_ms,
            request != cmd::PLAYER_PING_REQ,
        )
    }
}

#[derive(Clone, Copy)]
pub(super) struct RequestTime {
    host_ms: i64,
    inherit_saved_login: bool,
    combat: lh_types::CombatTick,
}

impl RequestTime {
    pub(super) fn new(host_ms: i64, inherit_saved_login: bool) -> Self {
        Self {
            host_ms,
            inherit_saved_login,
            combat: lh_types::CombatTick {
                clock_id: 0,
                millis: host_ms.max(0) as u64,
            },
        }
    }

    pub(super) fn with_combat(mut self, combat: lh_types::CombatTick) -> Self {
        self.combat = combat;
        self
    }
}

impl Clock for RequestTime {
    fn combat_tick(&self) -> lh_types::CombatTick {
        self.combat
    }

    fn unix_millis(&self) -> i64 {
        self.host_ms
    }

    fn client_millis(&self) -> i64 {
        self.host_ms
    }
}

#[derive(Default)]
pub(super) struct CatchUp {
    /// The miracles in the world change places.
    pub new_miracles: bool,
    pub items: Vec<pb::ItemDetail>,
    pub quests: Vec<u32>,
    pub daily_quests: Vec<pb::Quest>,
    shop_refresh: Vec<u32>,
    daily: Option<DailyTaskState>,
    gathering: Vec<pb::SceneGatherLimit>,
    life_skill_up: Option<pb::LifeSkillLevelUpNotice>,
    pub sign: Option<pb::ActivitySignInDataNotice>,
    pub activity_change: Option<pb::ActivityChangeNotice>,
    pub activity_quest: Option<pb::ActivityQuestDataNotice>,
    pub activity_regular: Option<pb::ActivityRegularDataNotice>,
    pub dessert_achieves: Vec<pb::Achieve>,
    pub activity_turntable: Option<pb::ActivityTurntableDataNotice>,
    pub activity_gift: Option<pb::ActivityGiftDataNotice>,
    pub battle_pass: Option<pb::ActivityBattlePassInfoNotice>,
}

pub(super) async fn advance(
    store: &SqliteStore,
    mode: &Mode,
    player: PlayerId,
    clock: &mut RequestTime,
) -> Result<CatchUp> {
    let catalog = mode.catalog()?;
    #[cfg(test)]
    let has_injected_clock = mode.host_clock.is_some();
    #[cfg(not(test))]
    let has_injected_clock = false;
    if !clock.inherit_saved_login
        && !has_injected_clock
        && catalog.global_config_u32("SystemRefreshTime").is_none()
        && catalog
            .global_config_u32("Player_Energy_Max_Count")
            .is_none()
        && catalog
            .global_config_u32("Player_Vitality_Max_Count")
            .is_none()
    {
        return Ok(CatchUp::default());
    }
    let ticket_day = store
        .archive_value(player, BOSS_RUSH_TICKET_DAY)
        .await?
        .and_then(|day| day.parse::<i64>().ok());
    let coins_since = store
        .archive_value(player, GAME_COIN_SINCE)
        .await?
        .and_then(|since| since.parse::<i64>().ok());
    let mut tx = store.begin().await?;
    let (previous, now) = tx
        .timeline_checkpoint(player, clock.host_ms, clock.inherit_saved_login)
        .await?;
    clock.host_ms = now;
    let previous = previous.div_euclid(1_000);
    let now = clock.unix_seconds();
    let today = cn_day_number(now);
    let day_changed = today > cn_day_number(previous);
    let week_changed = cn_week_number(now) > cn_week_number(previous);
    let mut changes = CatchUp::default();
    if shop_reset_after(previous, 2) != shop_reset_after(now, 2) {
        changes.shop_refresh = catalog
            .rows("Shop", "info")
            .iter()
            .filter_map(|row| u32::try_from(row["i_d"].as_u64()?).ok())
            .collect();
    }
    let mut state = tx.energy_vitality_for_update(player).await?;
    let (level, _) = tx.player_level_and_exp(player).await?;
    let level_row = catalog.row("Level", "player_level", level);
    let cap = |key, fallback| {
        level_row
            .and_then(|row| row[key].as_u64())
            .and_then(|n| i64::try_from(n).ok())
            .filter(|&value| value > 0)
            .or_else(|| catalog.global_config_u32(fallback).map(i64::from))
            .unwrap_or(0)
    };
    let mut changed = false;
    for (item, balance, stamp, bought, buy_day, cap, interval) in [
        (
            ITEM_VITALITY,
            state.vitality,
            &mut state.vitality_updated_at,
            &mut state.vitality_buy_num,
            &mut state.vitality_buy_day,
            cap("player_vitality", "Player_Vitality_Max_Count"),
            catalog
                .global_config_u32("Player_Recover_Vitality_Second")
                .unwrap_or(0),
        ),
        (
            ITEM_ENERGY,
            state.energy,
            &mut state.energy_updated_at,
            &mut state.energy_buy_num,
            &mut state.energy_buy_day,
            cap("player_energy", "Player_Energy_Max_Count"),
            600,
        ),
    ] {
        if *buy_day < today && *bought != 0 {
            *bought = 0;
            *buy_day = today;
            changed = true;
        }
        let (amount, next_stamp) = compute_time_recovery(
            balance,
            cap,
            if *stamp > 0 { *stamp } else { previous },
            now,
            i64::from(interval),
        );
        if amount > balance {
            let tag = catalog
                .item_tag(item)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(0);
            let new_balance = tx
                .adjust_stackable(player, item, tag, amount - balance)
                .await?
                .ok_or_else(|| anyhow::anyhow!("invalid recovered balance"))?;
            changes.items.push(stack_detail(catalog, item, new_balance));
        }
        changed |= next_stamp != *stamp;
        *stamp = next_stamp;
    }
    if changed {
        tx.save_energy_vitality(player, &state).await?;
    }
    // `string_help` 1005: three tickets a day, set back at 5:00. The day is kept so that a new
    // player has them on the first day too. Whoever holds more, as edited saves do, keeps them.
    if let Some((ticket, per_day)) = catalog.boss_rush_daily_ticket()
        && ticket_day.is_none_or(|day| day < today)
    {
        let missing = i64::from(per_day) - tx.stackable_balance(player, ticket).await?;
        if missing > 0 {
            let tag = catalog
                .item_tag(ticket)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(0);
            let balance = tx
                .adjust_stackable(player, ticket, tag, missing)
                .await?
                .ok_or_else(|| anyhow::anyhow!("invalid ticket balance"))?;
            changes.items.push(stack_detail(catalog, ticket, balance));
        }
        tx.set_archive(
            player,
            BOSS_RUSH_TICKET_DAY,
            &today.to_string(),
            clock.host_ms,
        )
        .await?;
    }
    // Item 117: one coin every three hours (`GameCoinTimeRecover`), none at the limit
    // (`GameCoinMax`). A player starts with `GameCoinIni`; saves from before this rule get it once.
    if let (Some(max), Some(interval)) = (
        catalog.global_config_u32("GameCoinMax"),
        catalog.global_config_u32("GameCoinTimeRecover"),
    ) {
        let balance = tx.stackable_balance(player, ITEM_GAME_COIN).await?;
        let (amount, since) = match coins_since {
            Some(since) => compute_time_recovery(balance, max.into(), since, now, interval.into()),
            None => {
                let first = catalog.global_config_u32("GameCoinIni").unwrap_or(0);
                (balance.max(first.into()), now)
            }
        };
        if amount > balance {
            let tag = catalog
                .item_tag(ITEM_GAME_COIN)
                .and_then(|value| u32::try_from(value).ok())
                .unwrap_or(0);
            let balance = tx
                .adjust_stackable(player, ITEM_GAME_COIN, tag, amount - balance)
                .await?
                .ok_or_else(|| anyhow::anyhow!("invalid game coin balance"))?;
            changes
                .items
                .push(stack_detail(catalog, ITEM_GAME_COIN, balance));
        }
        if coins_since != Some(since) {
            tx.set_archive(player, GAME_COIN_SINCE, &since.to_string(), clock.host_ms)
                .await?;
        }
    }
    if day_changed {
        changes.new_miracles = true;
        changes.quests = tx
            .reset_daily_quests(player, |id| {
                catalog
                    .quest_row(id)
                    .and_then(|row| row["new_type"].as_i64())
                    == Some(pb::EQuestType::DailyQuest as i64)
            })
            .await?;
        let is_day0_origin = tx
            .load_onboarding(player)
            .await?
            .is_some_and(|r| r.origin == lh_application::onboarding::ORIGIN_NEW_DAY0);
        let daily_unlocked =
            lh_application::newcomer::daily_tasks_open_tx(&mut tx, catalog, player, is_day0_origin)
                .await?;
        if daily_unlocked {
            let (daily, seeded_quests, _) =
                ensure_daily_tasks_tx(&mut tx, catalog, player, today).await?;
            tx.save_daily_task(player, &daily).await?;
            changes.daily = Some(daily);
            changes.daily_quests = seeded_quests;
        }
        tx.record_login_day_tx(player, today).await?;
        let grown = lh_application::progress_engine::settle_world_progress_tx(
            &mut tx, catalog, player, now,
        )
        .await?;
        let client_sec = clock.client_millis().div_euclid(1_000);
        changes.dessert_achieves =
            collect_activity_achieves_tx(&mut tx, catalog, player, client_sec, now).await?;
        changes.dessert_achieves.extend(grown);
    }
    let completed_life_skills = settle_due_life_skills_tx(&mut tx, player, None, now).await?;
    changes.life_skill_up = build_life_skill_level_up_notice(&completed_life_skills);
    let client_sec = clock.client_millis().div_euclid(1_000);
    if day_changed || week_changed {
        let persisted_ids = tx.battle_pass_ids(player).await?;
        for &id in &persisted_ids {
            let mut pass = tx.load_battle_pass_tx(player, id).await?;
            if week_changed {
                pass.week_exp = 0;
            }
            pass.claimed_quests.retain(|&quest| {
                match catalog
                    .battle_pass_quest(id, quest)
                    .map(|(period, _)| period)
                {
                    Some(1) => !day_changed,
                    Some(2) => !week_changed,
                    _ => true,
                }
            });
            tx.save_battle_pass_tx(player, &pass).await?;
        }
        if let Some(active) =
            resolve_active_battle_pass_tx(&mut tx, catalog, player, client_sec).await?
        {
            changes.battle_pass =
                build_battle_pass_notice_for_tx(&mut tx, catalog, player, &active, now).await?;
        }
    }
    tx.commit().await?;
    if day_changed {
        changes.sign = lh_application::handlers::events_and_activities::build_sign_notice(
            store, catalog, player, client_sec, now,
        )
        .await?;
        let prev_client_sec =
            RequestTime::new(previous.saturating_mul(1_000), clock.inherit_saved_login)
                .client_millis()
                .div_euclid(1_000);
        if catalog.active_activity_ids(prev_client_sec) != catalog.active_activity_ids(client_sec) {
            changes.activity_change =
                build_activity_change_notice_for(store, catalog, player, client_sec).await?;
        }
        changes.activity_regular =
            build_activity_regular_notice(store, catalog, player, client_sec, now).await?;
        changes.activity_turntable =
            build_turntable_data_notice(store, catalog, player, client_sec).await?;
        changes.activity_gift =
            build_activity_gift_notice(store, catalog, player, client_sec, now).await?;
    }
    if day_changed || week_changed {
        changes.activity_quest =
            build_activity_quest_notice(store, catalog, player, client_sec).await?;
    }
    if day_changed {
        for scene in catalog.scenes() {
            let scene_id = scene.id.0;
            let kinds: Vec<_> = (0..6)
                .filter(|&kind| catalog.gather_limit(scene_id, kind).is_some())
                .collect();
            if !kinds.is_empty() {
                let used = store.scene_gather_usage(player, scene_id, today).await?;
                changes.gathering.push(pb::SceneGatherLimit {
                    scene_id,
                    gather_limits: kinds
                        .into_iter()
                        .map(|kind| {
                            gather_usage_wire(kind, used.get(&kind).copied().unwrap_or_default())
                        })
                        .collect(),
                });
            }
        }
    }
    Ok(changes)
}

/// Tells the client what a new day or week changed. `GameRefreshNotice` is not part of this: client
/// 1.1.12.0 answers it only with `Tip_Config_NoSuit_Text`, "the game was updated, log in again".
pub(super) async fn notify(
    socket: &mut Framed<TcpStream, FrameCodec>,
    sc: &mut u32,
    changes: CatchUp,
) -> Result<()> {
    let mut reply = Replies { packet: 0, seq: sc };
    let ok = pb::StatusCode::Ok as i32;
    let mut frames: Vec<Frame> = Vec::new();
    if !changes.items.is_empty() {
        frames.push(reply.message(
            cmd::PACK_NOTICE,
            ok,
            &pb::PackNotice {
                status: ok,
                items: changes.items,
                ..Default::default()
            },
            false,
        ));
    }
    if !changes.quests.is_empty() || !changes.daily_quests.is_empty() {
        let mut quests = changes.daily_quests;
        let seen: std::collections::BTreeSet<u32> =
            quests.iter().map(|quest| quest.quest_id).collect();
        for quest_id in changes.quests {
            if !seen.contains(&quest_id) {
                quests.push(pb::Quest {
                    quest_id,
                    ..Default::default()
                });
            }
        }
        frames.push(reply.message(
            cmd::QUEST_NOTICE,
            ok,
            &pb::QuestNotice {
                status: ok,
                quests,
                ..Default::default()
            },
            false,
        ));
    }
    if let Some(daily) = changes.daily {
        frames.push(reply.message(
            cmd::DAILY_TASK_UPDATE_NOTICE,
            ok,
            &pb::DailyTaskUpdateNotice {
                status: ok,
                tasks: daily.tasks,
                today_converted: daily.today_converted,
                exchange_times_left: daily.exchange_times_left,
                progress: daily.progress,
            },
            false,
        ));
    }
    if !changes.shop_refresh.is_empty() {
        frames.push(reply.message(
            cmd::SHOP_REFRESH_NOTICE,
            ok,
            &pb::ShopRefreshNotice {
                status: ok,
                shop_id: changes.shop_refresh,
            },
            false,
        ));
    }
    if let Some(life_skill_up) = changes.life_skill_up {
        frames.push(reply.message(cmd::LIFE_SKILL_LEVEL_UP_NOTICE, ok, &life_skill_up, false));
    }
    if let Some(sign) = changes.sign {
        frames.push(reply.message(cmd::ACTIVITY_SIGN_IN_DATA_NOTICE, ok, &sign, false));
    }
    if let Some(activity_change) = changes.activity_change {
        frames.push(reply.message(cmd::ACTIVITY_CHANGE_NOTICE, ok, &activity_change, false));
    }
    // Counts first, claimed marks after, as at login.
    if !changes.dessert_achieves.is_empty() {
        frames.push(reply.message(
            cmd::ACHIEVE_NOTICE,
            ok,
            &pb::AchieveNotice {
                status: ok,
                achieves: changes.dessert_achieves,
            },
            false,
        ));
    }
    if let Some(activity_quest) = changes.activity_quest {
        frames.push(reply.message(cmd::ACTIVITY_QUEST_DATA_NOTICE, ok, &activity_quest, false));
    }
    if let Some(activity_regular) = changes.activity_regular {
        frames.push(reply.message(
            cmd::ACTIVITY_REGULAR_DATA_NOTICE,
            ok,
            &activity_regular,
            false,
        ));
    }
    if let Some(activity_turntable) = changes.activity_turntable {
        frames.push(reply.message(
            cmd::ACTIVITY_TURNTABLE_DATA_NOTICE,
            ok,
            &activity_turntable,
            false,
        ));
    }
    if let Some(activity_gift) = changes.activity_gift {
        frames.push(reply.message(cmd::ACTIVITY_GIFT_DATA_NOTICE, ok, &activity_gift, false));
    }
    if let Some(battle_pass) = changes.battle_pass {
        frames.push(reply.message(
            cmd::ACTIVITY_BATTLE_PASS_INFO_NOTICE,
            ok,
            &battle_pass,
            false,
        ));
    }
    if changes.new_miracles {
        // The client drops its list and asks for the scene it stands in again.
        frames.push(reply.message(
            cmd::COLLECT_MOON_INFO_UPDATE_NOTICE,
            ok,
            &pb::CollectMoonInfoUpdateNotice { status: ok },
            false,
        ));
    }
    if !changes.gathering.is_empty() {
        frames.push(reply.message(
            cmd::GATHER_SCENE_LIMIT_RECOVERY_NOTICE,
            ok,
            &pb::GatherSceneLimitRecoveryNotice {
                status: ok,
                scene_gather_limits: changes.gathering,
            },
            false,
        ));
    }
    for frame in frames {
        send(socket, frame).await?;
    }
    Ok(())
}
