//! Gift bags follow the game's reward groups and their own texts; the redemption codes are
//! the project owner's easter eggs.
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        account_and_social::AccountAndSocial,
        character_and_equipment::{CharacterAndEquipment, CharacterEquipmentRepository},
        economy_and_inventory::EconomyAndInventory,
        item_ops::grant_items,
    },
    ports::{HandlerOutput, Repository, UnitOfWork},
};
use std::collections::BTreeSet;

const PLAYER: PlayerId = PlayerId(42);
const LEVEL: u32 = 50;

fn bags(catalog: &lh_catalog::Catalog) -> Vec<u32> {
    catalog
        .rows("GiftBag", "gift_bag")
        .iter()
        .map(|row| row["i_d"].as_u64().unwrap() as u32)
        .collect()
}

#[test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
fn every_gift_bag_opens_with_the_contents_its_text_lists() {
    let verified = load_cn_catalog();
    let catalog = &verified.0;
    let ids = bags(catalog);
    assert_eq!(ids.len(), 300);
    for &id in &ids {
        let choice = (6_100_000..=6_100_050).contains(&id);
        let opened = catalog.gift_bag_items(id, LEVEL, 0, 7);
        // Without a choice a bag of choice used to hand out everything in it.
        assert_eq!(opened.is_none(), choice, "bag {id}");
    }

    let mut apology = catalog.gift_bag_items(6_000_100, LEVEL, 0, 1).unwrap();
    apology.sort_unstable();
    assert_eq!(
        apology,
        [
            (101, 5000),
            (102, 500),
            (104, 10),
            (170, 3),
            (180, 3),
            (401, 3),
            (1101, 1),
            (1201, 1)
        ]
    );
    let daily = catalog.gift_bag_items(6_010_040, LEVEL, 0, 1).unwrap();
    assert!(daily.contains(&(101, 1000)) && daily.len() == 2);
}

#[test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
fn rolling_bags_give_one_prize_and_choice_bags_the_chosen_one() {
    let verified = load_cn_catalog();
    let catalog = &verified.0;
    let rolls = |id: u32| -> BTreeSet<(u32, u32)> {
        (0..2000)
            .map(|seed| {
                let bag = catalog.gift_bag_items(id, LEVEL, 0, seed * 7919).unwrap();
                assert_eq!(bag.len(), 1, "bag {id}");
                bag[0]
            })
            .collect()
    };
    for (id, prizes) in [
        (6_000_040, 7),
        (6_000_090, 5),
        (6_000_150, 3),
        (6_020_910, 4),
        (6_020_930, 4),
        (6_020_960, 4),
        (6_020_980, 4),
        (6_022_050, 120),
        (6_025_010, 5),
        (6_025_110, 5),
    ] {
        assert_eq!(rolls(id).len(), prizes, "bag {id}");
    }
    assert_eq!(
        rolls(6_020_330),
        [1288, 198, 128, 88, 68, 58, 48, 38]
            .map(|n| (102, n))
            .into()
    );
    // The owner's odds for the supply crate: 70% orange, 30% purple.
    let orange = (0..10_000)
        .filter(|seed| {
            let bag = catalog
                .gift_bag_items(6_022_050, LEVEL, 0, seed * 7919)
                .unwrap();
            catalog.item_quality(bag[0].0) == Some(4)
        })
        .count();
    assert!((6_800..=7_200).contains(&orange), "{orange}");

    // The complete set next to the rolling one still gives all four pieces.
    let set = catalog.gift_bag_items(6_020_830, LEVEL, 0, 3).unwrap();
    assert_eq!(set.len(), 4);

    let pick = |item| catalog.gift_bag_items(6_100_000, LEVEL, item, 5);
    assert_eq!(pick(102), Some(vec![(102, 50)]));
    assert_eq!(pick(101), None);
}

async fn redeem(rig: &Rig, key: &str, code: &str) -> (HandlerOutput, pb::UseRedemptionCodeRsp) {
    let out = rig
        .run(
            AccountAndSocial,
            1,
            cmd::USE_REDEMPTION_CODE_REQ,
            key,
            &pb::UseRedemptionCodeReq { code: code.into() },
        )
        .await;
    let rsp = pb::UseRedemptionCodeRsp::decode(out.reply.payload.as_slice()).unwrap();
    (out, rsp)
}

async fn open(rig: &Rig, key: &str, item_id: u32, num: u32) -> pb::ItemUseRsp {
    let out = rig
        .run(
            EconomyAndInventory,
            1,
            cmd::ITEM_USE_REQ,
            key,
            &pb::ItemUseReq {
                item_id,
                num,
                choose_item_id: 0,
            },
        )
        .await;
    pb::ItemUseRsp::decode(out.reply.payload.as_slice()).unwrap()
}

fn weapon_of(item: &pb::ItemDetail) -> pb::WeaponInstance {
    match item.main_item.as_ref().and_then(|info| info.item.clone()) {
        Some(pb::item_info::Item::Weapon(weapon)) => weapon,
        other => panic!("not a weapon: {other:?}"),
    }
}

async fn balance(rig: &Rig, item_id: u32) -> i64 {
    rig.store
        .read_test_stackable_balance(PLAYER, item_id)
        .await
        .unwrap()
}

/// The codes are secret, so the test reads them from the owner's list outside the repository.
#[tokio::test]
#[ignore = "requires pinned CN catalog and the private code list via LH_TEST_EASTER_CODES"]
async fn easter_egg_codes_pay_once_and_the_apology_bag_opens() {
    let list = std::env::var_os("LH_TEST_EASTER_CODES").unwrap();
    let book: std::collections::BTreeMap<String, serde_json::Value> =
        serde_json::from_slice(&std::fs::read(list).unwrap()).unwrap();
    assert_eq!(book.len(), 6);
    let rig = Rig::new(load_cn_catalog(), 1_798_300_000_000, 1).await;
    let mut weapons = Vec::new();
    for (index, (code, gift)) in book.iter().enumerate() {
        let items: Vec<(u32, i64)> = gift.get("items").map_or_else(Vec::new, |items| {
            serde_json::from_value(items.clone()).unwrap()
        });
        let mut before = Vec::new();
        for &(id, _) in &items {
            assert!(rig.catalog.0.item_exists(id), "{id}");
            before.push(balance(&rig, id).await);
        }
        // Players may type spaces and small letters.
        let typed = format!(" {} ", code.to_lowercase());
        let (_, first) = redeem(&rig, &format!("code-{index}"), &typed).await;
        assert_eq!(first.status, OK, "code {index}");
        let weapon = gift.get("weapon");
        assert_eq!(
            first.rewards.len(),
            items.len() + usize::from(weapon.is_some()),
            "code {index}"
        );
        if let Some(wanted) = weapon {
            weapons.push((first.rewards.last().cloned().unwrap(), wanted.clone()));
        }
        let (_, again) = redeem(&rig, &format!("again-{index}"), code).await;
        assert_eq!(again.status, pb::StatusCode::RedemptionCodeUsed as i32);
        for (&(id, count), before) in items.iter().zip(before) {
            assert_eq!(balance(&rig, id).await, before + count, "code {index} {id}");
        }
    }

    assert_eq!(weapons.len(), 1);
    let (reward, wanted) = &weapons[0];
    let given = weapon_of(reward);
    let shown = serde_json::json!({
        "id": given.weapon_id,
        "level": given.level,
        "attack": given.attack,
        "critical_ratio": given.critical_ratio,
        "lines": given.random_property.iter()
            .map(|line| (line.property_type, line.value)).collect::<Vec<_>>(),
    });
    assert_eq!(&shown, wanted);
    assert_eq!(rig.catalog.0.item_quality(given.weapon_id), Some(4));

    // Strengthening raises the level only: the client adds the bonus to the base by itself.
    for level in 1..=5 {
        let costs = rig
            .catalog
            .0
            .weapon_strengthen_step(given.weapon_id, given.level, level)
            .unwrap();
        let mut tx = rig.store.begin().await.unwrap();
        grant_items(&mut tx, &rig.catalog.0, PLAYER, &costs)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let out = rig
            .run(
                CharacterAndEquipment,
                1,
                cmd::WEAPON_STRENGTH_REQ,
                &format!("strength-{level}"),
                &pb::WeaponStrengthReq {
                    weapon_instance_id: given.instance_id,
                },
            )
            .await;
        assert_eq!(out.reply.status, OK);
    }
    let mut tx = rig.store.begin().await.unwrap();
    let gear = tx.load_all_gear_map(PLAYER).await.unwrap();
    tx.rollback().await.unwrap();
    let stored = &gear[&given.instance_id].main_stats;
    assert_eq!(stored["strength_level"], 5);
    assert_eq!(stored["attack"], given.attack);

    for old in ["OVERFIELD2026", "LOCALPLAY"] {
        let (_, gone) = redeem(&rig, old, old).await;
        assert_eq!(gone.status, pb::StatusCode::RedemptionCodeNotExist as i32);
    }

    let stars = balance(&rig, 102).await;
    let opened = open(&rig, "bag", 6_000_100, 1).await;
    assert_eq!((opened.status, opened.items.len()), (OK, 8));
    assert_eq!(balance(&rig, 102).await, stars + 500);
    assert_eq!(balance(&rig, 6_000_100).await, 0);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog via LH_TEST_CN_CATALOG"]
async fn a_supply_crate_gives_one_module_of_the_current_level() {
    let rig = Rig::new(load_cn_catalog(), 1_798_300_000_000, 1).await;
    let mut tx = rig.store.begin().await.unwrap();
    grant_items(&mut tx, &rig.catalog.0, PLAYER, &[(6_022_010, 40)])
        .await
        .unwrap();
    let world = lh_application::handlers::exploration::ExplorationRepository::player_world_level(
        &mut tx, PLAYER,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let (min, max) = rig.catalog.0.world_level_gear_range(world);

    assert_eq!(open(&rig, "outer", 6_022_010, 40).await.status, OK);
    assert_eq!(balance(&rig, 6_022_050).await, 40);
    let opened = open(&rig, "inner", 6_022_050, 40).await;
    assert_eq!((opened.status, opened.items.len()), (OK, 40));
    assert_eq!(balance(&rig, 6_022_050).await, 0);
    let mut kinds = BTreeSet::new();
    for item in &opened.items {
        let info = item.main_item.as_ref().unwrap();
        let Some(pb::item_info::Item::Armor(armor)) = &info.item else {
            panic!("not a module: {info:?}");
        };
        assert!((min..=max).contains(&armor.level), "level {}", armor.level);
        kinds.insert(info.item_id);
    }
    // Every crate rolls for itself.
    assert!(kinds.len() > 10, "{kinds:?}");
}
