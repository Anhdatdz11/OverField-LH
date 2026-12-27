//! Finding rifts and the effects of eaten food, on the real catalog.
use super::character_achievements::{Account, PLAYER};
use super::reward_and_progress_fixes::load_cn_catalog;
use super::*;
use lh_application::{
    handlers::{
        companions_and_dispatch::{
            CompanionsAndDispatch, CompanionsRepository, ExploreDispatchRow, IntervalStateRow,
            discover_rift_tx,
        },
        economy_and_inventory::EconomyAndInventory,
        item_ops::BatchInventoryRepository,
        life_and_crafting::{LifeRepository, LifeSkillRow},
    },
    ports::{Repository, UnitOfWork},
};

const FOOD_TAG: i32 = 10;
const FOOD_TIME_SKILL: u32 = 30_300;
const STAMINA: u32 = 10;
const DAY_MS: i64 = 86_400_000;

#[test]
#[ignore = "requires LH_TEST_CN_CATALOG"]
fn every_food_has_an_effect_and_every_area_a_rift() {
    let catalog = load_cn_catalog().0;
    let foods: Vec<_> = catalog
        .rows("Item", "item")
        .iter()
        .filter_map(|row| u32::try_from(row["i_d"].as_u64()?).ok())
        .filter(|&id| catalog.item_tag(id) == Some(FOOD_TAG))
        .collect();
    assert_eq!(foods.len(), 77);
    for id in foods {
        let food = catalog.food_effect(id).unwrap();
        assert!([1, 2, 3, 5].contains(&food.group), "{id}");
        assert!([60, 900].contains(&food.seconds), "{id}");
    }
    let rifts = [10_101, 10_102, 10_201, 10_202, 10_301].map(|area| {
        let difficulty = catalog.explore_area_config(area).unwrap().difficulty;
        lh_domain::companions::rift_of_difficulty(difficulty)
    });
    assert_eq!(rifts, [101, 101, 102, 102, 103]);
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn a_rift_must_be_found_before_it_is_opened() {
    let account = Account::open().await;
    let open = async |key: &str| -> pb::IntervalStartRsp {
        account
            .run(
                CompanionsAndDispatch,
                cmd::INTERVAL_START_REQ,
                key,
                &pb::IntervalStartReq {},
            )
            .await
    };
    let now = account.clock.unix_millis();
    let mut tx = account.store.begin().await.unwrap();
    let before = tx.stackable_balance(PLAYER, STAMINA).await.unwrap();
    tx.adjust_stackable(PLAYER, STAMINA, 0, 100).await.unwrap();
    tx.commit().await.unwrap();
    assert_ne!(open("nothing-found").await.status, OK);

    let mut tx = account.store.begin().await.unwrap();
    let mut find = async |difficulty, at, chance, entropy| {
        discover_rift_tx(
            &mut tx,
            &account.catalog,
            PLAYER,
            difficulty,
            at,
            chance,
            entropy,
        )
        .await
        .unwrap()
    };
    assert_eq!(find(1, now, 30, 30).await, 0, "the roll missed");
    assert_eq!(find(0, now - 3 * DAY_MS, 30, 29).await, 101);
    assert_eq!(find(1, now, 30, 0).await, 102, "the older one has closed");
    assert_eq!(find(2, now, 100, 0).await, 0, "one rift at a time");
    assert_eq!(
        tx.load_interval_tx(PLAYER).await.unwrap(),
        IntervalStateRow::found(102, now, 2 * DAY_MS)
    );
    tx.commit().await.unwrap();

    let opened = open("found").await;
    assert_eq!((opened.status, opened.explore_id), (OK, 102));
    assert!(opened.finish_time >= now + 21_600_000);
    let mut tx = account.store.begin().await.unwrap();
    let after = tx.stackable_balance(PLAYER, STAMINA).await.unwrap();
    assert_eq!(after, before + 100 - 25);
    tx.rollback().await.unwrap();
    assert_ne!(open("twice").await.status, OK);
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn finished_expeditions_find_a_rift_sooner_or_later() {
    const AREA: u32 = 10_201;
    let account = Account::open().await;
    // At 25% the chance of 200 misses in a row is below 10^-24.
    for run in 0..200 {
        let mut tx = account.store.begin().await.unwrap();
        tx.save_explore_dispatch_tx(
            PLAYER,
            &ExploreDispatchRow {
                is_activity: false,
                explore_id: AREA,
                times: 0,
                start_time: 1,
                is_quick_finish: true,
                collect_items: Vec::new(),
                collect_reward: false,
            },
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let out = account
            .send(
                CompanionsAndDispatch,
                cmd::EXPLORE_REWARD_REQ,
                &format!("run-{run}"),
                &pb::ExploreRewardReq {
                    explore_id: AREA,
                    is_activity: false,
                },
            )
            .await;
        let rsp = pb::ExploreRewardRsp::decode(out.reply.payload.as_slice()).unwrap();
        assert_eq!(rsp.status, OK);
        let told = out
            .notices
            .iter()
            .any(|notice| notice.msg_id == cmd::INTERVAL_CHANGE_NOTICE);
        assert_eq!(told, rsp.interval_id != 0);
        let mut tx = account.store.begin().await.unwrap();
        let rift = tx.load_interval_tx(PLAYER).await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(rift.interval_id, rsp.interval_id);
        if rsp.interval_id != 0 {
            assert_eq!(
                rsp.interval_id, 102,
                "a middle area leads to the middle rift"
            );
            assert!(rift.can_open(account.clock.unix_millis()));
            return;
        }
    }
    panic!("no expedition found a rift");
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn eating_starts_the_effect_and_replaces_its_group() {
    let account = Account::open().await;
    // 5013001 to 5013004 cover the groups; find two foods of one group and one of another.
    let foods: Vec<_> = (5_013_001..5_013_080)
        .filter_map(|id| {
            let food = account.catalog.food_effect(id)?;
            Some((id, food.buff_id, food.group))
        })
        .collect();
    let first = foods[0];
    let same = *foods[1..].iter().find(|food| food.2 == first.2).unwrap();
    let other = *foods.iter().find(|food| food.2 != first.2).unwrap();

    let mut tx = account.store.begin().await.unwrap();
    for food in [first, same, other] {
        tx.adjust_stackable(PLAYER, food.0, 0, 5).await.unwrap();
    }
    tx.upsert_life_skill(
        PLAYER,
        &LifeSkillRow {
            life_type: 1,
            skill_id: FOOD_TIME_SKILL,
            level: 10,
            start_study_time: 0,
            studying_level: 0,
            study_finish_time: 0,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let eat = async |key: &str, item_id: u32| -> Vec<(u32, i64)> {
        let out = account
            .send(
                EconomyAndInventory,
                cmd::ITEM_USE_REQ,
                key,
                &pb::ItemUseReq {
                    item_id,
                    num: 1,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(out.reply.status, OK);
        let notice = out
            .notices
            .iter()
            .find(|notice| notice.msg_id == cmd::PLAYER_BUFF_NOTICE)
            .unwrap();
        let notice = pb::PlayerBuffNotice::decode(notice.payload.as_slice()).unwrap();
        assert_eq!(notice.player_buffs.len(), 1);
        assert_eq!(notice.player_buffs[0].system_type, 2);
        notice.player_buffs[0]
            .buff_lst
            .iter()
            .map(|buff| (buff.buff_id, buff.end_time))
            .collect()
    };
    let now = account.clock.unix_seconds();
    // 900 seconds and 55% more at the skill's last level.
    let full = now + 1_395..=now + 1_425;

    let sent = eat("first", first.0).await;
    assert_eq!(sent.len(), 1);
    assert!(
        sent[0].0 == first.1 && full.contains(&sent[0].1),
        "{sent:?}"
    );
    assert_eq!(eat("other", other.0).await.len(), 1);
    let sent = eat("same", same.0).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].0 == first.1 && sent[0].1 <= now + 30);
    assert!(sent[1].0 == same.1 && full.contains(&sent[1].1));

    let running = async |at| {
        let effects = account.store.food_effects(PLAYER, at).await.unwrap();
        effects
            .iter()
            .map(|effect| effect.buff_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(running(now).await, [other.1, same.1]);
    assert!(running(now + 1_500).await.is_empty());
}
