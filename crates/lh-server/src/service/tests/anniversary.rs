//! The anniversary shop 20100 and the two activities that pay its coins, reopened for good on 28/12/2026.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        economy_and_inventory::EconomyAndInventory,
        events_and_activities::{
            EventsAndActivities, build_activity_change_notice, build_activity_regular_notice,
            build_sign_notice,
        },
        item_ops::BatchInventoryRepository,
        progression::ProgressionRepository,
    },
    ports::{Clock, Repository, UnitOfWork},
};
use lh_domain::{economy::cn_day_number, progress_fact::ProgressEvent};

const PLAYER: PlayerId = PlayerId(42);
const COIN: u32 = 134;
const SHOP: u32 = 20100;
const SHOP_DOOR: u32 = 260_326_022;
const HUNT: u32 = 260_326_130;
const SIGN: u32 = 260_326_100;

fn at(time: &str) -> i64 {
    lh_catalog::parse_cn_datetime(time).unwrap()
}

async fn rig_at(time: &str) -> Rig {
    Rig::new(load_cn_catalog(), at(time) * 1_000, 134).await
}

fn go_to(rig: &Rig, time: &str) {
    rig.clock
        .advance(at(time) - rig.clock.unix_millis() / 1_000);
}

async fn coins(rig: &Rig) -> i64 {
    rig.store
        .read_test_stackable_balance(PLAYER, COIN)
        .await
        .unwrap()
}

async fn kill(rig: &Rig, key: &str, monster_id: u32) {
    let mut tx = rig.store.begin().await.unwrap();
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
    let event = ProgressEvent::MonsterKilled {
        scene_id: 1,
        dungeon_id: None,
        monster_id,
    };
    lh_application::progress_engine::consume(&mut tx, &ctx, key, vec![event])
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// What the page of the daily hunt shows: the task and whether its reward was taken.
async fn hunt_page(rig: &Rig) -> pb::PlayerActivityRegular {
    let now = rig.clock.unix_millis() / 1_000;
    build_activity_regular_notice(&rig.store, &rig.catalog.0, PLAYER, now, now)
        .await
        .unwrap()
        .unwrap()
        .info
        .into_iter()
        .find(|info| info.activity_id == HUNT)
        .expect("the hunt is open")
}

async fn claim_hunt(rig: &Rig, key: &str, achieve: u32) -> i32 {
    let body = pb::ActivityRegularRewardReq {
        activity_id: HUNT,
        param: achieve,
        pool_type: 4,
    };
    let id = cmd::ACTIVITY_REGULAR_REWARD_REQ;
    rig.run(EventsAndActivities, 1, id, key, &body)
        .await
        .reply
        .status
}

async fn sign_in(rig: &Rig, key: &str, day: u32) -> i32 {
    let body = pb::ActivitySignInReq {
        activity_id: SIGN,
        day,
    };
    rig.run(
        EventsAndActivities,
        1,
        cmd::ACTIVITY_SIGN_IN_REQ,
        key,
        &body,
    )
    .await
    .reply
    .status
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn one_monster_a_day_pays_ten_anniversary_coins() {
    let rig = rig_at("2026-12-28 12:00:00").await;
    // 277 days after 2026-03-26: day 6 of the eighteenth round of sixteen.
    let (today, monster, tomorrow) = (80_509_106, 1103, 80_509_107);
    let page = hunt_page(&rig).await;
    let shown = |page: &pb::PlayerActivityRegular| -> Vec<(u32, bool)> {
        page.daily_refresh_achieve
            .iter()
            .map(|a| (a.achieve_id, a.is_reward))
            .collect()
    };
    assert_eq!(shown(&page), [(today, false)]);
    assert_eq!(page.close_time, at("2028-12-31 23:59:59") * 1_000);

    assert_ne!(claim_hunt(&rig, "early", today).await, OK);
    kill(&rig, "kill-1", monster).await;
    kill(&rig, "kill-2", 1204).await;
    assert_ne!(claim_hunt(&rig, "other-day", 80_509_101).await, OK);
    assert_eq!(coins(&rig).await, 0);
    assert_eq!(claim_hunt(&rig, "claim", today).await, OK);
    assert_ne!(claim_hunt(&rig, "again", today).await, OK);
    assert_eq!(coins(&rig).await, 10);
    assert_eq!(shown(&hunt_page(&rig).await), [(today, true)]);

    // The day changes at 05:00, not at midnight.
    go_to(&rig, "2026-12-29 04:59:59");
    assert_eq!(shown(&hunt_page(&rig).await), [(today, true)]);
    go_to(&rig, "2026-12-29 05:00:00");
    assert_eq!(shown(&hunt_page(&rig).await), [(tomorrow, false)]);
    // The same monster is back sixteen days later and pays again.
    go_to(&rig, "2027-01-13 12:00:00");
    assert_eq!(shown(&hunt_page(&rig).await), [(today, false)]);
    assert_ne!(claim_hunt(&rig, "next-early", today).await, OK);
    kill(&rig, "kill-3", monster).await;
    assert_eq!(claim_hunt(&rig, "next", today).await, OK);
    assert_eq!(coins(&rig).await, 20);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn every_monster_of_the_hunt_gets_its_original_day() {
    let catalog = load_cn_catalog().0;
    let days: Vec<_> = (0..17)
        .map(|day| catalog.activity_regular_refresh_achieve(HUNT, day))
        .collect();
    let mut expected: Vec<_> = (80_509_101..=80_509_116).map(Some).collect();
    expected.push(Some(80_509_101));
    assert_eq!(days, expected);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn an_old_player_starts_the_anniversary_sign_in_from_day_one() {
    let rig = rig_at("2026-12-28 12:00:00").await;
    let now = at("2026-12-28 12:00:00");
    let mut tx = rig.store.begin().await.unwrap();
    for day in 0..60 {
        tx.record_login_day_tx(PLAYER, cn_day_number(now) - day)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    let page = async |now: i64| {
        build_sign_notice(&rig.store, &rig.catalog.0, PLAYER, now, now)
            .await
            .unwrap()
            .unwrap()
            .info
            .into_iter()
            .find(|info| info.activity_id == SIGN)
            .expect("the sign-in is open")
    };
    assert_eq!(page(now).await.login_day, 1);
    assert_eq!(sign_in(&rig, "one", 1).await, OK);
    assert_ne!(sign_in(&rig, "one-again", 1).await, OK);
    assert_ne!(sign_in(&rig, "four-early", 4).await, OK);

    // A day without a login does not count, and no login day is lost by coming back a year later.
    for day in ["2026-12-30", "2027-05-01", "2028-01-02"] {
        let time = format!("{day} 12:00:00");
        go_to(&rig, &time);
        let now = at(&time);
        let mut tx = rig.store.begin().await.unwrap();
        tx.record_login_day_tx(PLAYER, cn_day_number(now))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    assert_eq!(page(at("2028-01-02 12:00:00")).await.login_day, 4);
    assert_eq!(coins(&rig).await, 0);
    assert_eq!(sign_in(&rig, "four", 4).await, OK);
    assert_eq!(coins(&rig).await, 16);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn both_anniversary_outfits_can_be_bought_once_for_coins() {
    let rig = rig_at("2026-12-28 12:00:00").await;
    let mut tx = rig.store.begin().await.unwrap();
    tx.adjust_stackable(PLAYER, COIN, 9, 799)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let list = rig
        .run(
            EconomyAndInventory,
            1,
            cmd::SHOP_INFO_REQ,
            "list",
            &pb::ShopInfoReq { shop_id: SHOP },
        )
        .await;
    let list = pb::ShopInfoRsp::decode(list.reply.payload.as_slice()).unwrap();
    assert_eq!((list.status, list.grids.len()), (OK, 11));

    let buy = async |key: &str, grid_id: u32| {
        let body = pb::ShopBuyReq {
            shop_id: SHOP,
            grid_id,
            item_id: 0,
            buy_times: 1,
        };
        let out = rig
            .run(EconomyAndInventory, 1, cmd::SHOP_BUY_REQ, key, &body)
            .await;
        pb::ShopBuyRsp::decode(out.reply.payload.as_slice()).unwrap()
    };
    // 200 coins, then one coin short of the 600 of the other outfit.
    let first = buy("first", 6).await;
    assert_eq!(first.status, OK);
    assert!(!first.items.is_empty());
    assert_eq!(coins(&rig).await, 599);
    assert_ne!(buy("first-again", 6).await.status, OK);
    assert_ne!(buy("short", 7).await.status, OK);
    assert_eq!(coins(&rig).await, 599);
    let mut tx = rig.store.begin().await.unwrap();
    tx.adjust_stackable(PLAYER, COIN, 9, 1)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(buy("second", 7).await.status, OK);
    assert_eq!(coins(&rig).await, 0);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn only_the_chosen_activities_stay_open() {
    let catalog = load_cn_catalog().0;
    let open = |time: &str| catalog.active_activity_ids(at(time));
    for time in ["2026-12-28 12:00:00", "2028-12-31 23:59:59"] {
        let ids = open(time);
        for id in [SHOP_DOOR, HUNT, SIGN] {
            assert!(ids.contains(&id), "{id} at {time}");
        }
        // The packs for real money, the top-up reward and the lottery of the same event stay closed.
        for id in [260_326_021, 260_326_023, 260_326_180] {
            assert!(!ids.contains(&id), "{id} at {time}");
        }
        let notice = build_activity_change_notice(&catalog, at(time)).unwrap();
        assert!(notice.activity_id.contains(&SHOP_DOOR));
    }
    let after = open("2029-01-01 00:00:00");
    assert!([SHOP_DOOR, HUNT, SIGN].iter().all(|id| !after.contains(id)));
    assert!(!open("2026-12-28 04:59:59").contains(&SIGN));
}
