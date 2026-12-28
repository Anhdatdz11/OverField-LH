//! Regressions fixed in W6.1.0: spending, crafting, login and pass counts, transformation potions,
//! the price of a new name, story chapters, and the Boss Rush challenge.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        account_and_social::AccountSocialRepository,
        combat_and_dungeon::{
            CombatAndDungeon, CombatDungeonRepository, refresh_season, send_season_rewards_tx,
        },
        economy_and_inventory::EconomyAndInventory,
        events_and_activities::{
            ActivitiesRepository, BattlePassSelectorRow, EventsAndActivities,
            resolve_active_battle_pass_tx,
        },
        exploration::Exploration,
        item_ops::{BatchInventoryRepository, spend_stackable},
        progression::ProgressionRepository,
    },
    ports::{Clock, CommandContext, HandlerOutput, Repository, UnitOfWork},
    progress_engine::{
        AchieveCheckWindow, Delta, consume, effective_achieve_count, pass_scope_for_active,
        settle_world_progress_tx,
    },
};

const PLAYER: PlayerId = PlayerId(42);
/// Season 1008, which runs from 22/12/2026 to 05/01/2027.
const SEASON: u32 = 1008;
const TICKET: u32 = 131;

async fn new_rig() -> Rig {
    let now = lh_catalog::parse_cn_datetime("2026-12-28 12:00:00").unwrap();
    Rig::new(load_cn_catalog(), now * 1_000, 610).await
}

async fn give(rig: &Rig, item: u32, amount: i64) {
    let tag = rig.catalog.0.item_tag(item).unwrap() as u32;
    let mut tx = rig.store.begin().await.unwrap();
    tx.adjust_stackable(PLAYER, item, tag, amount)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
}

async fn balance(rig: &Rig, item: u32) -> i64 {
    rig.store
        .read_test_stackable_balance(PLAYER, item)
        .await
        .unwrap()
}

async fn count(rig: &Rig, achieve: u32) -> u64 {
    let mut tx = rig.store.begin().await.unwrap();
    let window = AchieveCheckWindow::Permanent;
    let count = effective_achieve_count(&mut tx, &rig.catalog.0, PLAYER, achieve, window)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn pass_count(rig: &Rig, quest: u32) -> u64 {
    let now = rig.clock.unix_seconds();
    let catalog = &rig.catalog.0;
    let mut tx = rig.store.begin().await.unwrap();
    let active = resolve_active_battle_pass_tx(&mut tx, catalog, PLAYER, now)
        .await
        .unwrap()
        .unwrap();
    let (scope, _) = pass_scope_for_active(catalog, &active, quest, now).unwrap();
    let count = tx.bp_progress(PLAYER, scope, quest).await.unwrap();
    tx.rollback().await.unwrap();
    count
}

/// Seasons 10000 and 10010 are the ones with these quests; the player can pick any season.
async fn pick_pass(rig: &Rig, pass: u32) {
    let row = BattlePassSelectorRow {
        selected_bp_id: Some(pass),
        rotation_mode: "manual".into(),
        ..Default::default()
    };
    let mut tx = rig.store.begin().await.unwrap();
    tx.save_bp_selector_tx(PLAYER, &row).await.unwrap();
    tx.commit().await.unwrap();
}

/// Spends `price` and tells the counters about it and `events`, as one request does.
async fn act(rig: &Rig, key: &str, price: &[(u32, i64)], events: Vec<ProgressEvent>) -> Delta {
    let ctx = CommandContext {
        store: &rig.store,
        player: PLAYER,
        room: lh_domain::scene::SceneRoom {
            scene_id: 1,
            channel_id: 1,
            channel_label: 1,
            garden_owner: None,
        },
        scene_entered_at: None,
        garden_access: lh_application::layout::GardenAccessContext::Outside,
        request_key: key,
        dungeon_return: None,
        catalog: &rig.catalog.0,
        clock: &rig.clock,
    };
    let mut tx = rig.store.begin().await.unwrap();
    for &(item, amount) in price {
        spend_stackable(&mut tx, PLAYER, item, amount)
            .await
            .unwrap();
    }
    let delta = consume(&mut tx, &ctx, key, events).await.unwrap();
    tx.commit().await.unwrap();
    delta
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn spent_vitality_energy_and_gold_count_whatever_they_paid_for() {
    let rig = new_rig().await;
    // Item, page achievement, weekly pass quest.
    for (item, page, pass) in [
        (10, 60_000_168, 80_200_200),
        (11, 60_000_169, 80_200_201),
        (101, 60_000_173, 80_200_202),
    ] {
        give(&rig, item, 100).await;
        assert_eq!(
            (count(&rig, page).await, pass_count(&rig, pass).await),
            (0, 0),
            "receiving {item} is not spending"
        );
        act(&rig, &format!("pay-{item}"), &[(item, 30)], Vec::new()).await;
        assert_eq!(count(&rig, page).await, 30, "{item}");
        assert_eq!(pass_count(&rig, pass).await, 30, "{item}");
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn failed_cooking_falls_beachcombing_and_furniture_count_by_their_own_action() {
    use ProgressEvent::*;
    let rig = new_rig().await;
    let gathered = |tool| Gathered {
        scene_id: 1,
        tool,
        items: vec![(2001, 4)],
    };
    let table = ItemCrafted {
        profession: 3,
        recipe_id: 1,
        item_id: 1,
        quantity: 1,
    };
    for (at, (achieve, event, added)) in [
        (60_020_051, CookingFailed, 1),
        // Falling in a fight: 131.
        (60_000_219, CharacterDied, 1),
        // "赶海" is work with the picking tool, not picking up what a monster drops.
        (60_000_164, gathered(5), 1),
        (60_000_164, gathered(0), 0),
        (60_000_164, FloorDropPickedUp { count: 2 }, 0),
        // "家具加工" is making furniture, not taking it in hand.
        (60_000_138, table, 1),
    ]
    .into_iter()
    .enumerate()
    {
        let before = count(&rig, achieve).await;
        act(&rig, &format!("event-{at}"), &[], vec![event.clone()]).await;
        assert_eq!(count(&rig, achieve).await, before + added, "{event:?}");
    }

    let falls = count(&rig, 60_000_219).await;
    let out = rig
        .run(
            CombatAndDungeon,
            1,
            cmd::CHARACTER_DEAD_REQ,
            "fall",
            &pb::CharacterDeadReq { character_id: 101 },
        )
        .await;
    assert_eq!(out.reply.status, OK);
    assert_eq!(count(&rig, 60_000_219).await, falls + 1);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn login_days_reach_the_achievement_page() {
    let rig = new_rig().await;
    let today = lh_domain::economy::cn_day_number(rig.clock.unix_seconds());
    let mut tx = rig.store.begin().await.unwrap();
    // Two days in a row, a gap, and one day told twice.
    for day in [today - 5, today - 4, today, today] {
        tx.record_login_day_tx(PLAYER, day).await.unwrap();
    }
    let grown = settle_world_progress_tx(&mut tx, &rig.catalog.0, PLAYER, 1)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for id in [60_010_021, 60_020_021] {
        assert_eq!(count(&rig, id).await, 3, "{id}");
        assert!(
            grown
                .iter()
                .any(|row| (row.achieve_id, row.count) == (id, 3)),
            "{id} is not told to the client"
        );
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn the_pass_counts_abyss_clears_and_explored_worlds() {
    let rig = new_rig().await;
    let cleared = |abyss_season_id| ProgressEvent::DungeonCleared {
        dungeon_id: 220_101,
        abyss_season_id,
        run_id: "run".into(),
        duration: lh_types::DurationMs(1),
        stars: 1,
    };
    pick_pass(&rig, 10_000).await;
    act(&rig, "plain", &[], vec![cleared(None)]).await;
    assert_eq!(pass_count(&rig, 80_200_303).await, 0);
    act(&rig, "abyss", &[], vec![cleared(Some(1))]).await;
    assert_eq!(pass_count(&rig, 80_200_303).await, 1);

    pick_pass(&rig, 10_010).await;
    let total = rig.catalog.0.scene_progress_total(1002).unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    for point in 0..total.div_ceil(2) {
        tx.claim_onboarding_effect(PLAYER, 2, &format!("exp:1002:test-{point}"), "{}")
            .await
            .unwrap();
    }
    settle_world_progress_tx(&mut tx, &rig.catalog.0, PLAYER, rig.clock.unix_seconds())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(pass_count(&rig, 80_200_407).await, 3_000, "goal reached");
    assert!((5_000..6_000).contains(&pass_count(&rig, 80_200_408).await));
}

fn global_buffs(out: &HandlerOutput) -> Vec<(u32, i64)> {
    let notice = out
        .notices
        .iter()
        .find(|notice| notice.msg_id == cmd::PLAYER_BUFF_NOTICE)
        .unwrap();
    pb::PlayerBuffNotice::decode(notice.payload.as_slice())
        .unwrap()
        .player_buffs
        .iter()
        .filter(|row| row.system_type == pb::player_buff::BuffSystemType::Global as i32)
        .flat_map(|row| &row.buff_lst)
        .map(|buff| (buff.buff_id, buff.end_time))
        .collect()
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn potions_work_for_as_long_as_their_name_says() {
    let rig = new_rig().await;
    let now = rig.clock.unix_seconds();
    for item in [471, 481, 482, 491] {
        give(&rig, item, 2).await;
    }
    let drink = async |key: &str, item_id: u32| {
        let body = pb::ItemUseReq {
            item_id,
            num: 1,
            ..Default::default()
        };
        let out = rig
            .run(EconomyAndInventory, 1, cmd::ITEM_USE_REQ, key, &body)
            .await;
        assert_eq!(out.reply.status, OK, "{item_id}");
        global_buffs(&out)
    };
    assert!(drink("short", 471).await.contains(&(471, now + 600)));
    assert_eq!(balance(&rig, 471).await, 1);
    assert!(drink("day", 481).await.contains(&(481, now + 86_400)));
    // Three more days of the same look, and another potion beside it.
    assert!(drink("days", 482).await.contains(&(481, now + 4 * 86_400)));
    assert!(drink("hide", 491).await.contains(&(491, now + 86_400)));

    // A repeated request drinks nothing.
    let left = balance(&rig, 481).await;
    drink_again(&rig, "day", 481).await;
    assert_eq!(balance(&rig, 481).await, left);

    // The next login still has them, until they run out.
    let kept = rig.store.potion_effects(PLAYER, now + 700).await.unwrap();
    let mut ids: Vec<_> = kept.iter().map(|effect| effect.buff_id).collect();
    ids.sort_unstable();
    assert_eq!(ids, [481, 491]);
    let later = now + 5 * 86_400;
    assert!(
        rig.store
            .potion_effects(PLAYER, later)
            .await
            .unwrap()
            .is_empty()
    );
}

async fn drink_again(rig: &Rig, key: &str, item_id: u32) {
    let body = pb::ItemUseReq {
        item_id,
        num: 1,
        ..Default::default()
    };
    rig.run(EconomyAndInventory, 1, cmd::ITEM_USE_REQ, key, &body)
        .await;
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_new_name_costs_ten_crystals_and_the_same_name_nothing() {
    use lh_application::state::rename;
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    give(&rig, 102, 25).await;
    let before = balance(&rig, 102).await;
    let set = async |name: &str| {
        rename(&rig.store, catalog, PLAYER, name.into(), None)
            .await
            .map(|paid| paid.is_some())
    };
    assert!(set("First").await.unwrap());
    assert_eq!(balance(&rig, 102).await, before - 10);
    assert!(!set("First").await.unwrap());
    assert_eq!(balance(&rig, 102).await, before - 10);

    give(&rig, 102, -(before - 10 - 9)).await;
    assert!(set("Second").await.is_err(), "nine are not enough");
    assert_eq!(balance(&rig, 102).await, 9);
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn chapters_ask_for_the_chapter_before_and_an_explored_world() {
    let catalog = load_cn_catalog().0;
    let rules = |story| catalog.story_chapter_requirements(story).unwrap();
    let first = rules(1_000_001);
    assert!(first.earlier.is_empty() && first.explored.is_none());
    let second = rules(1_000_101);
    assert!(second.earlier.contains(&1_000_009), "{second:?}");
    assert_eq!(second.explored, Some((1, 10)));
    assert_eq!(rules(1_000_301).explored, Some((2, 20)));
}

struct Rush<'a> {
    rig: &'a Rig,
    step: std::cell::Cell<u32>,
}

impl Rush<'_> {
    async fn send<R: Message + Default>(&self, id: MsgId, body: &impl Message) -> (i32, R) {
        self.step.set(self.step.get() + 1);
        let key = format!("rush-{}", self.step.get());
        let out = self.rig.run(CombatAndDungeon, 1, id, &key, body).await;
        (
            out.reply.status,
            R::decode(out.reply.payload.as_slice()).unwrap(),
        )
    }

    async fn select(&self, stage_index: i32) -> i32 {
        let body = pb::BossRushStartChallengeReq {
            season_id: SEASON,
            stage_index,
        };
        self.send::<pb::BossRushStartChallengeRsp>(cmd::BOSS_RUSH_START_CHALLENGE_REQ, &body)
            .await
            .0
    }

    async fn enter(&self, characters: &[u32]) -> Option<pb::BossRushStageBattleInfo> {
        let body = pb::BossRushEnterStageReq {
            season_id: SEASON,
            characters: characters.to_vec(),
        };
        let (status, rsp) = self
            .send::<pb::BossRushEnterStageRsp>(cmd::BOSS_RUSH_ENTER_STAGE_REQ, &body)
            .await;
        (status == OK).then(|| rsp.battle_info.unwrap())
    }

    async fn start(&self) -> i64 {
        let body = pb::BossRushStartBattleReq { season_id: SEASON };
        let (status, rsp) = self
            .send::<pb::BossRushStartBattleRsp>(cmd::BOSS_RUSH_START_BATTLE_REQ, &body)
            .await;
        assert_eq!(status, OK);
        self.rig.clock.pass(60_000);
        rsp.battle_start_time
    }

    async fn leave(&self, damage: u64, win: bool) -> pb::BossRushLeaveStageRsp {
        let body = pb::BossRushLeaveStageReq {
            season_id: SEASON,
            total_damage_hp: damage,
            win,
            battle_info: Some(pb::BossRushStageBattleInfo {
                stage_index: 0,
                // The client's own numbers, which are in no table.
                trigger_id: 7,
                monsters: vec![pb::MonsterInfo {
                    monster_id: 1,
                    remain_hp: 5_000,
                }],
            }),
        };
        let (status, rsp) = self.send(cmd::BOSS_RUSH_LEAVE_STAGE_REQ, &body).await;
        assert_eq!(status, OK);
        rsp
    }

    async fn stop(&self) {
        let body = pb::BossRushTerminateChallengeReq { season_id: SEASON };
        let (status, _) = self
            .send::<pb::BossRushTerminateChallengeRsp>(
                cmd::BOSS_RUSH_TERMINATE_CHALLENGE_REQ,
                &body,
            )
            .await;
        assert_eq!(status, OK);
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn one_ticket_buys_an_hour_against_the_boss_with_several_teams() {
    let rig = new_rig().await;
    let rush = Rush {
        rig: &rig,
        step: Default::default(),
    };
    assert_ne!(rush.select(0).await, OK, "no ticket, no challenge");
    give(&rig, TICKET, 3).await;
    assert!(rush.enter(&[101]).await.is_none(), "nothing is chosen yet");

    assert_eq!(rush.select(0).await, OK);
    assert_eq!(balance(&rig, TICKET).await, 2);
    assert_ne!(rush.select(1).await, OK, "one challenge at a time");
    assert_eq!(balance(&rig, TICKET).await, 2);

    // The client reads the season in milliseconds and the end of the challenge in seconds.
    let query = lh_application::boot::Query::BossRush(SEASON);
    let info = lh_application::boot::read(&rig.store, &rig.catalog.0, PLAYER, query).await;
    let Ok(lh_application::boot::Reply::BossRushInfoRsp(info)) = info else {
        panic!("no season info");
    };
    let info = info.info.unwrap();
    let at = |text| lh_catalog::parse_cn_datetime(text).unwrap();
    assert_eq!(info.start_time, at("2026-12-22 08:00:00") * 1_000);
    assert_eq!(info.end_time, at("2027-01-05 22:00:00") * 1_000);
    assert_eq!(info.challenge_end_time, at("2026-12-28 13:00:00"));

    let first = rush.enter(&[101]).await.unwrap();
    assert!(
        (first.trigger_id, first.monsters.len()) == (0, 0),
        "{first:?}"
    );
    let started = rush.start().await;
    assert_eq!(started, rig.clock.client_millis() - 60_000, "milliseconds");
    assert_eq!(
        rush.leave(1_000_000, false).await.stage_best_score,
        1_000_000
    );

    // The boss keeps its wounds, and the first team cannot come back.
    assert!(rush.enter(&[101]).await.is_none());
    let second = rush.enter(&[102]).await.unwrap();
    assert_eq!(
        (second.trigger_id, second.monsters[0].remain_hp),
        (7, 5_000)
    );
    rush.start().await;
    // Sums of the client's float damage may pass what was left; a win is worth exactly the rest.
    assert_eq!(
        rush.leave(99_000_000, true).await.stage_best_score,
        25_000_000
    );
    assert_eq!(balance(&rig, TICKET).await, 2, "teams cost nothing");

    // A new challenge frees everyone, and giving up on it keeps the better result.
    assert_eq!(rush.select(0).await, OK);
    assert_eq!(balance(&rig, TICKET).await, 1);
    rush.enter(&[101]).await.unwrap();
    rush.start().await;
    rush.leave(2_000_000, false).await;
    rush.stop().await;
    let saved = rush_state(&rig).await;
    assert_eq!((saved.0, saved.1, saved.2), (25_000_000, 2, true));

    // The hour runs out while nobody is fighting.
    assert_eq!(rush.select(0).await, OK);
    rush.enter(&[101]).await.unwrap();
    rush.start().await;
    rush.leave(3_000_000, false).await;
    let now = rig.clock.unix_seconds();
    refresh_season(&rig.store, &rig.catalog.0, PLAYER, SEASON, now)
        .await
        .unwrap();
    assert_eq!(rush_state(&rig).await.3, 1, "still running");
    rig.clock.pass(3_600_000);
    assert!(rush.enter(&[102]).await.is_none());
    refresh_season(&rig.store, &rig.catalog.0, PLAYER, SEASON, now + 3_600)
        .await
        .unwrap();
    assert_eq!(rush_state(&rig).await, (25_000_000, 2, true, 0));
    assert_eq!(balance(&rig, TICKET).await, 0);
    assert_ne!(rush.select(0).await, OK, "the tickets are gone");
}

/// Between two seasons the client still needs the last one, to say when the next starts.
#[test]
#[ignore = "requires pinned CN catalog"]
fn the_current_season_is_the_last_one_that_started() {
    let catalog = &load_cn_catalog().0;
    for (at, season) in [
        ("2025-08-01 00:00:00", None),
        ("2026-12-21 12:00:00", Some(1_007)),
        ("2026-12-28 12:00:00", Some(1_008)),
        ("2027-01-10 12:00:00", Some(1_008)),
        ("2030-01-01 00:00:00", Some(1_014)),
    ] {
        let now = lh_catalog::parse_cn_datetime(at).unwrap();
        assert_eq!(catalog.boss_rush_current_season(now), season, "{at}");
    }
}

/// The scores to beat are the 2,505 the data adds to season 1008.
#[test]
#[ignore = "requires pinned CN catalog"]
fn a_score_ranks_among_the_scores_of_the_season() {
    let catalog = &load_cn_catalog().0;
    let rank = |score| catalog.boss_rush_rank_ratio(SEASON, score);
    assert_eq!(rank(0), 0, "no score, no rank");
    assert_eq!(rank(1), 9_999, "the last tier ends before 10,000");
    // The client reads 0 as "no rank" and shows the lowest tier.
    assert!((1..100).contains(&rank(u64::MAX)));
    let ratios: Vec<u32> = (0..80).map(|step| rank(step * 100_000 + 1)).collect();
    assert!(ratios.is_sorted_by(|worse, better| worse >= better));
    let rewards: std::collections::BTreeSet<u32> = ratios
        .iter()
        .map(|&ratio| catalog.boss_rush_rank_reward(SEASON, ratio).unwrap())
        .collect();
    assert_eq!(rewards.len(), 7, "every tier can be reached");
    assert_eq!(catalog.boss_rush_rank_reward(SEASON, 0), None);
    assert_eq!(rank_of_unknown_season(catalog), 0);
}

fn rank_of_unknown_season(catalog: &lh_catalog::Catalog) -> u32 {
    catalog.boss_rush_rank_ratio(9_999, 1_000_000)
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_boss_rush_season_pays_its_rank_once_by_mail() {
    let rig = new_rig().await;
    let rush = Rush {
        rig: &rig,
        step: Default::default(),
    };
    give(&rig, TICKET, 1).await;
    assert_eq!(rush.select(0).await, OK);
    rush.enter(&[101]).await.unwrap();
    rush.start().await;
    let result = rush.leave(3_000_000, false).await;
    let ratio = rig.catalog.0.boss_rush_rank_ratio(SEASON, 3_000_000);
    assert_eq!(result.total_rank_ratio, ratio);
    assert!((1_000..2_000).contains(&ratio), "{ratio}");
    rush.stop().await;

    let end = rig.catalog.0.boss_rush_window(SEASON).unwrap().end;
    let mails = async |now| {
        let mut tx = rig.store.begin().await.unwrap();
        send_season_rewards_tx(&mut tx, &rig.catalog.0, PLAYER, now)
            .await
            .unwrap();
        let mails = tx.list_mails_tx(PLAYER).await.unwrap();
        tx.commit().await.unwrap();
        mails
            .into_iter()
            .filter(|mail| mail.model_id == 25)
            .collect::<Vec<_>>()
    };
    assert!(mails(end).await.is_empty(), "the season still runs");
    let sent = mails(end + 1).await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].items.contains(&(6_022_010, 60)), "{:?}", sent[0]);
    assert_eq!(mails(end + 86_400).await.len(), 1, "once");
}

/// A score from before ranks were counted.
#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn an_older_boss_rush_score_gets_its_rank_on_the_screen() {
    let rig = new_rig().await;
    let mut tx = rig.store.begin().await.unwrap();
    let mut state = tx.load_boss_rush_tx(PLAYER, SEASON).await.unwrap();
    state.best_total_score = 3_000_000;
    tx.save_boss_rush(PLAYER, &state).await.unwrap();
    tx.commit().await.unwrap();
    let now = rig.clock.unix_seconds();
    refresh_season(&rig.store, &rig.catalog.0, PLAYER, SEASON, now)
        .await
        .unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    let state = tx.load_boss_rush_tx(PLAYER, SEASON).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        state.total_rank_ratio,
        rig.catalog.0.boss_rush_rank_ratio(SEASON, 3_000_000)
    );
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn daily_tasks_are_the_wish_tasks_of_the_pass() {
    const PASS_TASK: u32 = 80_200_105;
    let rig = new_rig().await;
    pick_pass(&rig, 10_001).await;
    let daily = rig.catalog.0.random_event_quest_ids()[0];
    let done = |quest_id| vec![ProgressEvent::QuestClaimed { quest_id }];
    act(&rig, "story", &[], done(100_001)).await;
    assert_eq!(pass_count(&rig, PASS_TASK).await, 0);
    act(&rig, "daily", &[], done(daily)).await;
    assert_eq!(pass_count(&rig, PASS_TASK).await, 1);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn each_wish_task_brings_fifty_fragments_once_a_day() {
    const FRAGMENTS: u32 = 124;
    let rig = new_rig().await;
    let kill = || {
        vec![ProgressEvent::MonsterKilled {
            scene_id: 1,
            dungeon_id: None,
            monster_id: 1,
        }]
    };
    let told = |delta: &Delta| -> Vec<(u32, i64)> {
        delta
            .wish_fragments
            .iter()
            .map(|notice| {
                let item = notice.rewards[0].main_item.as_ref().unwrap();
                assert_eq!(item.item_id, FRAGMENTS);
                let Some(pb::item_info::Item::BaseItem(base)) = &item.item else {
                    panic!("{item:?}");
                };
                (notice.id, base.num)
            })
            .collect()
    };
    let owned = balance(&rig, FRAGMENTS).await;
    let first = act(&rig, "kill-1", &[], kill()).await;
    assert_eq!(told(&first), [(1_101, 50)]);
    assert!(told(&act(&rig, "kill-2", &[], kill()).await).is_empty());
    assert_eq!(balance(&rig, FRAGMENTS).await, owned + 50);

    // Thirty points of vitality, whatever they pay for.
    give(&rig, 10, 60).await;
    assert!(told(&act(&rig, "vit-1", &[(10, 29)], Vec::new()).await).is_empty());
    let spent = act(&rig, "vit-2", &[(10, 1)], Vec::new()).await;
    assert_eq!(told(&spent)[0].0, 1_103);
    assert_eq!(balance(&rig, FRAGMENTS).await, owned + 100);

    // Making furniture is two tasks, and the game has a usable text for only one of them.
    let made = vec![ProgressEvent::ItemCrafted {
        profession: 3,
        recipe_id: 0,
        item_id: 0,
        quantity: 1,
    }];
    let made = act(&rig, "furniture", &[], made).await;
    assert_eq!(told(&made), [(1_113, 50), (1_113, 50)]);
    assert_eq!(balance(&rig, FRAGMENTS).await, owned + 200);

    rig.clock.pass(86_400_000);
    assert_eq!(told(&act(&rig, "kill-3", &[], kill()).await).len(), 1);
    assert_eq!(balance(&rig, FRAGMENTS).await, owned + 250);
}

/// Best score, teams and win of the first stage, and how many characters are locked.
async fn rush_state(rig: &Rig) -> (u64, usize, bool, usize) {
    let mut tx = rig.store.begin().await.unwrap();
    let state = tx.load_boss_rush_tx(PLAYER, SEASON).await.unwrap();
    tx.rollback().await.unwrap();
    let stage = &state.stages[0];
    (
        stage.best_score,
        stage.teams.len(),
        stage.is_passed,
        state.used_characters.len(),
    )
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn tickets_come_back_to_three_each_game_day_and_never_go_down() {
    use super::super::timeline::{RequestTime, advance};
    let rig = new_rig().await;
    let mode = Mode {
        catalog: Some(load_cn_catalog()),
        ..Default::default()
    };
    // 04:59 and 05:01 in China.
    let morning = lh_catalog::parse_cn_datetime("2026-12-29 05:00:00").unwrap();
    let at = async |seconds: i64| {
        let mut time = RequestTime::new(seconds * 1_000, false);
        advance(&rig.store, &mode, PLAYER, &mut time).await.unwrap();
        balance(&rig, TICKET).await
    };
    assert_eq!(at(morning - 3_600).await, 3, "the first day has them too");
    give(&rig, TICKET, -2).await;
    assert_eq!(at(morning - 60).await, 1);
    assert_eq!(at(morning + 60).await, 3);
    give(&rig, TICKET, 96).await;
    assert_eq!(at(morning + 86_400).await, 99, "more than three stays");
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn the_four_hidden_capsule_machines_give_everything_they_hold() {
    let rig = new_rig().await;
    give(&rig, 108, 100).await;
    give(&rig, 126, 1_000).await;
    // Starlight, sunflower, maid and dragon boat festival, each in its latest run.
    for activity_id in [260_715_017, 260_715_012, 260_715_013, 260_514_013] {
        let rule = rig.catalog.0.turntable_rule(activity_id).unwrap();
        let stock: u32 = rule.slots.iter().map(|slot| slot.limit_num).sum();
        let mut won = std::collections::BTreeMap::<u32, u32>::new();
        for draw in 0..stock {
            let body = pb::ActivityTurntableDrawReq {
                activity_id,
                draw_times: 1,
            };
            let key = format!("draw-{activity_id}-{draw}");
            let id = cmd::ACTIVITY_TURNTABLE_DRAW_REQ;
            let out = rig.run(EventsAndActivities, 1, id, &key, &body).await;
            assert_eq!(out.reply.status, OK, "{key}");
            let rsp = pb::ActivityTurntableDrawRsp::decode(out.reply.payload.as_slice()).unwrap();
            for index in rsp.reward_indexes {
                *won.entry(index).or_default() += 1;
            }
            if won.values().sum::<u32>() == stock {
                break;
            }
        }
        for slot in &rule.slots {
            assert_eq!(won.get(&slot.index), Some(&slot.limit_num), "{slot:?}");
        }
    }
}

/// The miracles a scene shows, as (id, touched).
async fn miracles(rig: &Rig, scene_id: u32, key: &str) -> Vec<(u32, bool)> {
    let body = pb::GetCollectMoonInfoReq { scene_id };
    let id = cmd::GET_COLLECT_MOON_INFO_REQ;
    let out = rig.run(Exploration, scene_id, id, key, &body).await;
    let rsp = pb::GetCollectMoonInfoRsp::decode(out.reply.payload.as_slice()).unwrap();
    rsp.emotion_moons
        .iter()
        .map(|moon| (moon.moon_id, moon.interacted))
        .collect()
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn three_passing_miracles_a_day_stand_in_each_scene() {
    use super::super::timeline::{RequestTime, advance};
    let rig = new_rig().await;
    let home = 1;
    let mut tx = rig.store.begin().await.unwrap();
    tx.set_player_scene_pose(PLAYER, home, 1, 1, [0.0; 3], 0.0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for (scene, all) in [
        (1, 17),
        (2, 20),
        (3, 14),
        (4, 20),
        (5, 15),
        (1000, 0),
        (1001, 10),
        (1002, 9),
        (1003, 0),
    ] {
        assert_eq!(rig.catalog.0.passing_miracles(scene, 1).len(), all);
        let shown = miracles(&rig, scene, "look").await;
        assert_eq!(shown.len(), all.min(3), "scene {scene}");
        assert!(
            shown
                .iter()
                .all(|&(id, touched)| id / 100_000 == 112 && !touched)
        );
        assert_eq!(
            shown,
            miracles(&rig, scene, "again").await,
            "the same all day"
        );
    }

    let first = miracles(&rig, home, "first").await;
    let touch = pb::EmotionMoonInteractReq {
        emotion_moon_id: first[0].0,
    };
    let id = cmd::EMOTION_MOON_INTERACT_REQ;
    for key in ["touch", "touch-again"] {
        let out = rig.run(Exploration, home, id, key, &touch).await;
        assert_eq!(out.reply.status, OK);
        assert!(out.notices.is_empty(), "its small moons pay, not the touch");
    }
    let after = miracles(&rig, home, "after").await;
    assert_eq!(after.len(), 3, "touching one does not bring a fourth");
    assert!(after.contains(&(first[0].0, true)));
    assert!(first[1..].iter().all(|moon| after.contains(moon)));

    // The next day has three new ones; the touched one stays for the small moons left behind.
    rig.clock.pass(86_400_000);
    let next = miracles(&rig, home, "next").await;
    assert_eq!(next.len(), 4);
    assert!(next.contains(&(first[0].0, true)));
    assert_ne!(
        next.iter().filter(|moon| !moon.1).collect::<Vec<_>>(),
        first.iter().collect::<Vec<_>>()
    );

    // A player who is in the game at 05:00 in China is told to ask again.
    let mode = Mode {
        catalog: Some(load_cn_catalog()),
        ..Default::default()
    };
    let morning = lh_catalog::parse_cn_datetime("2026-12-30 05:00:00").unwrap();
    for (seconds, told) in [(-120, false), (-60, false), (60, true), (120, false)] {
        let mut time = RequestTime::new((morning + seconds) * 1_000, false);
        let changes = advance(&rig.store, &mode, PLAYER, &mut time).await.unwrap();
        assert_eq!(changes.new_miracles, told, "{seconds}");
    }
}
