//! A request that arrives twice under one key must run once and get the same
//! reply twice, also when other requests ran in between.
use super::batch2_3::{batch2_3_catalog, setup_batch2_3};
use super::batch6::{batch6_catalog, setup_batch6};
use super::*;
use lh_application::{
    boot::{self, Query},
    handlers::{
        character_and_equipment::{CharacterAndEquipment, CharacterEquipmentRepository},
        companions_and_dispatch::{CompanionsAndDispatch, CompanionsRepository},
        economy_and_inventory::{EconomyAndInventory, EconomyRepository, TempPackEntry},
        events_and_activities::{ActivitiesReader, EventsAndActivities},
        fashion_and_appearance::{FashionAndAppearance, FashionAppearanceRepository},
        item_ops::BatchInventoryRepository,
        life_and_crafting::{LifeAndCrafting, LifeProfessionRow, LifeRepository},
        world_and_scene::WorldArchive,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, Repository, SubsystemHandler, UnitOfWork,
    },
};
use serde_json::json;

const PLAYER: PlayerId = PlayerId(42);

struct Bench {
    store: SqliteStore,
    catalog: VerifiedCatalog,
    _dir: tempfile::TempDir,
}

struct FixedClock;

impl lh_application::ports::Clock for FixedClock {
    fn unix_millis(&self) -> i64 {
        1_775_100_000_000
    }
}

impl Bench {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        Self {
            store: setup_batch6(dir.path()).await,
            catalog: batch6_catalog(dir.path()),
            _dir: dir,
        }
    }

    async fn run<H: SubsystemHandler<SqliteStore>>(
        &self,
        handler: H,
        id: MsgId,
        key: &str,
        body: &impl Message,
    ) -> HandlerOutput {
        let ctx = CommandContext {
            store: &self.store,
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
            catalog: &self.catalog.0,
            clock: &FixedClock,
        };
        let payload = body.encode_to_vec();
        let frame = InboundCommand {
            msg_id: id,
            packet_id: 1,
            cs_seq_id: 1,
            payload: &payload,
        };
        handler.handle(&ctx, &frame).await.unwrap()
    }

    async fn balance(&self, item: u32) -> i64 {
        self.store
            .read_test_stackable_balance(PLAYER, item)
            .await
            .unwrap()
    }
}

/// The second delivery answers like the first and announces nothing.
fn assert_repeated(first: &HandlerOutput, again: &HandlerOutput) {
    assert_eq!(first.reply.status, OK);
    assert_eq!(again.reply.status, OK);
    assert_eq!(first.reply.payload, again.reply.payload);
    assert!(again.notices.is_empty());
}

macro_rules! reply {
    ($ty:ident, $out:expr) => {
        pb::$ty::decode($out.reply.payload.as_slice()).unwrap()
    };
}

#[tokio::test]
async fn temp_pack_drop_and_sort_run_once() {
    let bench = Bench::new().await;
    let entries: Vec<_> = [104, 102, 101]
        .into_iter()
        .zip(0..)
        .map(|(item_id, slot_index)| TempPackEntry {
            slot_index,
            item_id,
            item_tag: 9,
            count: 1,
            gear_category: None,
            level: 0,
            rank: 0,
            main_stats: json!({}),
            sub_stats: json!({}),
        })
        .collect();
    let mut tx = bench.store.begin().await.unwrap();
    tx.replace_temp_pack(PLAYER, &entries).await.unwrap();
    tx.commit().await.unwrap();

    let drop = pb::TempPackItemDropReq { index: 0 };
    let sort = pb::TempPackSortReq {};
    let bag = || EconomyAndInventory;
    let dropped = bench
        .run(bag(), cmd::TEMP_PACK_ITEM_DROP_REQ, "drop", &drop)
        .await;
    let sorted = bench
        .run(bag(), cmd::TEMP_PACK_SORT_REQ, "sort", &sort)
        .await;
    // Sorting moved another item into slot 0, the one the drop named.
    let again = bench
        .run(bag(), cmd::TEMP_PACK_ITEM_DROP_REQ, "drop", &drop)
        .await;
    assert_repeated(&dropped, &again);
    let again = bench
        .run(bag(), cmd::TEMP_PACK_SORT_REQ, "sort", &sort)
        .await;
    assert_repeated(&sorted, &again);
    let mut tx = bench.store.begin().await.unwrap();
    let left = EconomyRepository::list_temp_pack(&mut tx, PLAYER)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(
        left.iter().map(|e| e.item_id).collect::<Vec<_>>(),
        [101, 102]
    );
}

#[tokio::test]
async fn old_equipment_requests_do_not_undo_newer_ones() {
    let bench = Bench::new().await;
    let switch = |preset_index| pb::CharacterEquipPresetSwitchReq {
        char_id: 101,
        preset_index,
    };
    let id = cmd::CHARACTER_EQUIP_PRESET_SWITCH_REQ;
    let first = bench
        .run(CharacterAndEquipment, id, "to-1", &switch(1))
        .await;
    bench
        .run(CharacterAndEquipment, id, "to-2", &switch(2))
        .await;
    let again = bench
        .run(CharacterAndEquipment, id, "to-1", &switch(1))
        .await;
    assert_repeated(&first, &again);

    let equip = |weapon| pb::CharacterEquipUpdateReq {
        char_id: 101,
        equipment_preset: Some(pb::EquipmentPreset {
            preset_index: 2,
            weapon,
            ..Default::default()
        }),
    };
    let id = cmd::CHARACTER_EQUIP_UPDATE_REQ;
    let first = bench
        .run(CharacterAndEquipment, id, "wear", &equip(1001))
        .await;
    bench
        .run(CharacterAndEquipment, id, "bare", &equip(0))
        .await;
    let again = bench
        .run(CharacterAndEquipment, id, "wear", &equip(1001))
        .await;
    assert_repeated(&first, &again);

    let mut tx = bench.store.begin().await.unwrap();
    let character = tx.load_character(PLAYER, 101).await.unwrap().unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(character.in_use_equipment_preset_idx, 2);
    let preset = character
        .equipment
        .iter()
        .find(|p| p.preset_index == 2)
        .unwrap();
    assert_eq!(preset.weapon_instance_id, None);
}

#[tokio::test]
async fn life_level_up_charges_the_current_level_once() {
    let bench = Bench::new().await;
    let mut tx = bench.store.begin().await.unwrap();
    tx.save_life_profession(
        PLAYER,
        &LifeProfessionRow {
            life_type: 1,
            level: 1,
            proficiency: 50,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let gold = bench.balance(101).await;
    let req = pb::LifeLeveUpReq { life_type: 1 };
    let id = cmd::LIFE_LEVE_UP_REQ;
    let first = bench.run(LifeAndCrafting, id, "up", &req).await;
    assert_repeated(&first, &bench.run(LifeAndCrafting, id, "up", &req).await);
    let info = reply!(LifeLeveUpRsp, first).life_base_info.unwrap();
    assert_eq!((info.level, info.proficiency_value), (2, 40));
    // 20 is the level 1 row. The level 2 row asks for far more than the player has.
    assert_eq!(bench.balance(101).await, gold - 20);
    let poor = bench.run(LifeAndCrafting, id, "up-again", &req).await;
    assert_eq!(poor.reply.status, pb::StatusCode::ItemNotEnough as i32);

    let mut tx = bench.store.begin().await.unwrap();
    let mut row = tx.load_life_profession(PLAYER, 1).await.unwrap();
    assert_eq!((row.level, row.proficiency), (2, 40));
    row.level = 3;
    tx.save_life_profession(PLAYER, &row).await.unwrap();
    tx.commit().await.unwrap();
    let last = bench.run(LifeAndCrafting, id, "up-last", &req).await;
    assert_ne!(last.reply.status, OK, "the last level has no next one");
}

#[tokio::test]
async fn activity_and_pet_requests_run_once() {
    let bench = Bench::new().await;
    let tickets = bench.balance(6044).await;
    let koi = pb::ActivityKoiUseItemReq {
        num: 2,
        activity_id: 260_326_180,
    };
    let id = cmd::ACTIVITY_KOI_USE_ITEM_REQ;
    let first = bench.run(EventsAndActivities, id, "koi", &koi).await;
    assert_repeated(
        &first,
        &bench.run(EventsAndActivities, id, "koi", &koi).await,
    );
    assert_eq!(reply!(ActivityKoiUseItemRsp, first).codes.len(), 2);
    assert_eq!(bench.balance(6044).await, tickets - 2);

    let hit = pb::ActivitySandbagHitReq {
        activity_id: 701,
        npc_id: 1,
        hit_count: 3,
    };
    let id = cmd::ACTIVITY_SANDBAG_HIT_REQ;
    let first = bench.run(EventsAndActivities, id, "hit", &hit).await;
    assert_eq!(first.notices.len(), 1);
    assert_repeated(
        &first,
        &bench.run(EventsAndActivities, id, "hit", &hit).await,
    );
    let state = bench
        .store
        .load_activity_state(PLAYER, 701, "sandbag")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(state.progress, 3);

    let capture = pb::PetCaptureReq {
        monster_id: 1001,
        catcher_id: 200_100_007,
        ..Default::default()
    };
    let id = cmd::PET_CAPTURE_REQ;
    let first = bench.run(CompanionsAndDispatch, id, "pet", &capture).await;
    assert_repeated(
        &first,
        &bench.run(CompanionsAndDispatch, id, "pet", &capture).await,
    );
    let mut tx = bench.store.begin().await.unwrap();
    assert_eq!(tx.pet_count_tx(PLAYER).await.unwrap(), 1);
    tx.rollback().await.unwrap();
}

#[tokio::test]
async fn a_throw_can_miss_and_only_catchers_can_be_thrown() {
    let bench = Bench::new().await;
    let throw = |catcher_id, hp| pb::PetCaptureReq {
        monster_id: 1001,
        hp,
        max_hp: 100,
        catcher_id,
        catch_area_id: 1,
    };
    let id = cmd::PET_CAPTURE_REQ;
    let pets = async || {
        let mut tx = bench.store.begin().await.unwrap();
        let count = tx.pet_count_tx(PLAYER).await.unwrap();
        tx.rollback().await.unwrap();
        count
    };

    // Nothing, gold and an unknown item are refused and cost nothing.
    let gold = bench.balance(101).await;
    for other in [0, 101, 999] {
        let out = bench
            .run(CompanionsAndDispatch, id, "other", &throw(other, 1))
            .await;
        let rsp = reply!(PetCaptureRsp, out);
        assert_eq!(rsp.status, pb::StatusCode::BadReq as i32);
        assert!(!rsp.success && out.notices.is_empty());
    }
    assert_eq!((bench.balance(101).await, pets().await), (gold, 0));

    // The first catcher reaches at most 15%, so most of 60 throws miss. Each one is used up.
    let (mut caught, mut missed) = (0, None);
    for n in 0..60 {
        let key = format!("throw-{n}");
        let out = bench
            .run(CompanionsAndDispatch, id, &key, &throw(200_100_001, 0))
            .await;
        let rsp = reply!(PetCaptureRsp, out);
        assert_eq!(
            (rsp.status, rsp.items.len()),
            (OK, usize::from(rsp.success))
        );
        assert_eq!(out.notices.len(), 1);
        if rsp.success {
            caught += 1;
        } else {
            missed = Some((key, out));
        }
    }
    assert!((1..30).contains(&caught), "{caught} of 60");
    assert_eq!(
        (bench.balance(200_100_001).await, pets().await),
        (0, caught)
    );

    // A miss that is delivered twice stays the same miss.
    let (key, first) = missed.unwrap();
    let again = bench
        .run(CompanionsAndDispatch, id, &key, &throw(200_100_001, 0))
        .await;
    assert_repeated(&first, &again);
    assert_eq!(pets().await, caught);
}

#[tokio::test]
async fn old_dispatch_requests_do_not_undo_newer_ones() {
    let bench = Bench::new().await;
    let start = pb::ExploreReq {
        explore_id: 901,
        is_activity: true,
    };
    let cancel = pb::ExploreCancelReq {
        explore_id: 901,
        is_activity: true,
    };
    let running = async || {
        let mut tx = bench.store.begin().await.unwrap();
        let row = tx
            .load_explore_dispatch_tx(PLAYER, true, 901)
            .await
            .unwrap()
            .unwrap();
        tx.rollback().await.unwrap();
        row.start_time > 0
    };
    let team = || CompanionsAndDispatch;
    let started = bench.run(team(), cmd::EXPLORE_REQ, "start-1", &start).await;
    let cancelled = bench
        .run(team(), cmd::EXPLORE_CANCEL_REQ, "cancel-1", &cancel)
        .await;
    let again = bench.run(team(), cmd::EXPLORE_REQ, "start-1", &start).await;
    assert_repeated(&started, &again);
    assert!(!running().await);
    bench.run(team(), cmd::EXPLORE_REQ, "start-2", &start).await;
    let again = bench
        .run(team(), cmd::EXPLORE_CANCEL_REQ, "cancel-1", &cancel)
        .await;
    assert_repeated(&cancelled, &again);
    assert!(running().await);
}

fn generic(id: pb::GenericMsgId, value: Option<i64>) -> pb::GenericGameAReq {
    pb::GenericGameAReq {
        generic_msg_id: id as u32,
        params: value
            .map(|int_value| pb::CommonParam {
                int_value,
                ..Default::default()
            })
            .into_iter()
            .collect(),
        ..Default::default()
    }
}

#[tokio::test]
async fn preferred_channel_is_stored_and_never_answered_empty() {
    use pb::GenericMsgId::{
        GetPlayerPreferChannelType as Get, SetPlayerPreferChannelType as Set, WeatherForecast,
    };
    let bench = Bench::new().await;
    let id = cmd::GENERIC_GAME_A_REQ;
    let read = async |key: &str| {
        let out = bench.run(WorldArchive, id, key, &generic(Get, None)).await;
        assert_eq!(out.reply.status, OK);
        reply!(GenericGameARsp, out).params[0].int_value
    };
    assert_eq!(read("get-1").await, 0);
    let first = bench
        .run(WorldArchive, id, "set-1", &generic(Set, Some(1)))
        .await;
    assert_eq!(read("get-2").await, 1);
    bench
        .run(WorldArchive, id, "set-2", &generic(Set, Some(0)))
        .await;
    let again = bench
        .run(WorldArchive, id, "set-1", &generic(Set, Some(1)))
        .await;
    assert_repeated(&first, &again);
    assert_eq!(read("get-3").await, 0);
    for bad in [None, Some(2), Some(-1)] {
        let out = bench
            .run(WorldArchive, id, "set-bad", &generic(Set, bad))
            .await;
        assert_eq!(out.reply.status, pb::StatusCode::BadReq as i32);
    }
    // Not carried out here, so not acknowledged either.
    let out = bench
        .run(WorldArchive, id, "other", &generic(WeatherForecast, None))
        .await;
    assert_eq!(out.reply.status, pb::StatusCode::Fail as i32);
}

#[tokio::test]
async fn dye_slots_are_paid_for_and_kept() {
    use pb::GenericMsgId::PaymentAddDyeScheme as Pay;
    let bench = Bench::new().await;
    let id = cmd::GENERIC_GAME_A_REQ;
    let slots = async || {
        let mut tx = bench.store.begin().await.unwrap();
        let rows = tx.load_dye_schemes(PLAYER, 8001).await.unwrap();
        tx.rollback().await.unwrap();
        rows.iter()
            .filter(|s| s.is_unlocked)
            .map(|s| s.scheme_index)
            .collect::<Vec<_>>()
    };
    let money = bench.balance(102).await;
    let pay = generic(Pay, Some(8001));
    let first = bench.run(WorldArchive, id, "pay-1", &pay).await;
    assert_eq!(first.notices.len(), 1, "new balance and slots");
    assert_repeated(&first, &bench.run(WorldArchive, id, "pay-1", &pay).await);
    assert_eq!(bench.balance(102).await, money - 100);
    assert_eq!(slots().await, [0, 1]);

    // The other request for the same purchase shares the rule and the price.
    let named = |index| pb::OutfitDyeUnlockIndexReq {
        outfit_id: 8001,
        index,
    };
    let unlock = cmd::OUTFIT_DYE_UNLOCK_INDEX_REQ;
    let twice = bench
        .run(FashionAndAppearance, unlock, "named-1", &named(1))
        .await;
    assert_eq!(twice.reply.status, pb::StatusCode::HasUnlocked as i32);
    let second = bench
        .run(FashionAndAppearance, unlock, "named-2", &named(2))
        .await;
    assert_eq!(second.reply.status, OK);
    assert_eq!(bench.balance(102).await, money - 200);
    assert_eq!(slots().await, [0, 1, 2]);

    let full = bench.run(WorldArchive, id, "pay-2", &pay).await;
    assert_eq!(full.reply.status, pb::StatusCode::HasUnlocked as i32);
    let foreign = bench
        .run(WorldArchive, id, "pay-3", &generic(Pay, Some(9999)))
        .await;
    assert_ne!(foreign.reply.status, OK);
    assert_eq!(bench.balance(102).await, money - 200);
}

#[tokio::test]
async fn dye_reset_gives_another_pattern_once() {
    use pb::GenericMsgId::ResetDyeParameter as Reset;
    let bench = Bench::new().await;
    let pattern = async |key: &str| {
        let req = pb::OutfitColorantSelectReq {
            outfit_id: 8001,
            colorant_item_id: 0,
        };
        let out = bench
            .run(
                FashionAndAppearance,
                cmd::OUTFIT_COLORANT_SELECT_REQ,
                key,
                &req,
            )
            .await;
        assert_eq!(out.reply.status, OK);
        reply!(OutfitColorantSelectRsp, out).param.unwrap().params
    };
    let before = pattern("select-1").await;
    assert_eq!(before, pattern("select-2").await);
    let id = cmd::GENERIC_GAME_A_REQ;
    let reset = generic(Reset, Some(8001));
    let first = bench.run(WorldArchive, id, "reset", &reset).await;
    let after = pattern("select-3").await;
    assert_ne!(before, after);
    assert_repeated(&first, &bench.run(WorldArchive, id, "reset", &reset).await);
    assert_eq!(after, pattern("select-4").await);
}

#[tokio::test]
async fn wish_list_is_kept_and_read_back() {
    use pb::{StatusCode, WishListOperateType as Op};
    let bench = Bench::new().await;
    let operate = async |key: &str, op: Op, grid_id| {
        let req = pb::WishListOperateReq {
            operate_type: op as i32,
            shop_id: 900,
            grid_id,
        };
        let out = bench
            .run(EconomyAndInventory, cmd::WISH_LIST_OPERATE_REQ, key, &req)
            .await;
        let rsp = reply!(WishListOperateRsp, out);
        assert_eq!(rsp.status, out.reply.status);
        (rsp.status, rsp.pool_id)
    };
    let list = async |owner| {
        let query = Query::Wish(owner);
        let reply = boot::read(&bench.store, &bench.catalog.0, PLAYER, query)
            .await
            .unwrap();
        let rsp = pb::WishListByFriendIdRsp::decode(reply.encode().as_slice()).unwrap();
        assert_eq!((rsp.status, rsp.player_id), (OK, owner));
        rsp.wish_list
            .iter()
            .map(|w| (w.shop_id, w.grid_id, w.pool_id))
            .collect::<Vec<_>>()
    };
    let code = |status: StatusCode| (status as i32, 0);
    assert!(list(42).await.is_empty());
    assert_eq!(operate("add-1", Op::Add, 1).await, (OK, 9001));
    // Never bought, so the shop shows the first-purchase offer.
    assert_eq!(operate("add-2", Op::Add, 2).await, (OK, 9003));
    assert_eq!(list(42).await, [(900, 1, 9001), (900, 2, 9003)]);
    assert!(list(43).await.is_empty(), "someone else's list");
    assert_eq!(
        operate("add-3", Op::Add, 1).await,
        code(StatusCode::WishListExist)
    );
    assert_eq!(
        operate("add-4", Op::Add, 3).await,
        code(StatusCode::WishListLimit)
    );
    assert_eq!(operate("del-1", Op::Del, 1).await, (OK, 9001));
    assert_eq!(operate("add-1", Op::Add, 1).await, (OK, 9001), "repeated");
    assert_eq!(list(42).await, [(900, 2, 9003)]);
    assert_eq!(
        operate("del-2", Op::Del, 1).await,
        code(StatusCode::WishListNotExist)
    );
    assert_eq!(
        operate("add-5", Op::Add, 77).await,
        code(StatusCode::WishListShopErr)
    );
    assert_eq!(operate("del-3", Op::Del, 2).await, (OK, 9003));
    assert!(list(42).await.is_empty());
}

#[tokio::test]
async fn sign_in_and_collection_reward_run_once() {
    use lh_application::handlers::exploration::{Exploration, ExplorationRepository};

    let bench = Bench::new().await;
    let before = bench.balance(102).await;
    let sign = pb::ActivitySignInReq {
        activity_id: 101,
        day: 1,
    };
    let first = bench
        .run(
            EventsAndActivities,
            cmd::ACTIVITY_SIGN_IN_REQ,
            "sign-1",
            &sign,
        )
        .await;
    let again = bench
        .run(
            EventsAndActivities,
            cmd::ACTIVITY_SIGN_IN_REQ,
            "sign-1",
            &sign,
        )
        .await;
    assert_repeated(&first, &again);
    assert_eq!(bench.balance(102).await, before + 50);

    // Build a minimal catalog containing a book collection item with a reading reward.
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let book_id = 10_351_001_u32;
    let col_catalog = super::batch4_5::build_exploration_test_catalog(
        dir.path(),
        "repeated_col_reward",
        vec![
            (
                "data/Item.json",
                json!({
                    "item": {"datas": [
                        {"i_d": 101, "quality": 2, "new_bag_item_tag": 9},
                        {"i_d": book_id, "text_i_d": book_id, "quality": 2, "new_bag_item_tag": 6}
                    ]},
                    "item_tag": {"datas": [
                        {"i_d": 6, "new_tag": 6, "in_battle_bag": false},
                        {"i_d": 9, "new_tag": 9, "in_battle_bag": false}
                    ]}
                }),
            ),
            (
                "data/CollectionItem.json",
                json!({
                    "collection_item": {"datas": [
                        {"i_d": book_id, "relate_i_d": book_id, "new_collection_type": 3}
                    ]},
                    "collection_item_book": {"datas": [{"i_d": book_id, "reward_i_d": 101}]},
                    "collection_item_file": {"datas": []},
                    "collection_item_data": {"datas": []},
                    "collect_item_photo_item": {"datas": []},
                    "collection_photo_data": {"datas": []}
                }),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": []},
                    "reward_item_pool": {"datas": [
                        {"i_d": 101, "reward_item_pool_group": [{"item_i_d": 101, "item_min_count": 50, "item_max_count": 50}]}
                    ]}
                }),
            ),
        ],
    );
    let col_bench = Bench {
        store,
        catalog: col_catalog,
        _dir: dir,
    };
    {
        let mut tx = col_bench.store.begin().await.unwrap();
        tx.record_collected_item(PLAYER, book_id).await.unwrap();
        tx.commit().await.unwrap();
    }
    let before_gold = col_bench.balance(101).await;
    let claim = pb::CollectionRewardReq { item_id: book_id };
    let first = col_bench
        .run(Exploration, cmd::COLLECTION_REWARD_REQ, "col-rw-1", &claim)
        .await;
    let again = col_bench
        .run(Exploration, cmd::COLLECTION_REWARD_REQ, "col-rw-1", &claim)
        .await;
    assert_repeated(&first, &again);
    assert_eq!(col_bench.balance(101).await, before_gold + 50);
}

/// Furniture and utensils in the collection book are put together from fragments, which are used up.
/// Furniture works again with enough fragments; a utensil pays its reward once.
#[tokio::test]
async fn fragments_are_exchanged_for_furniture_and_utensils() {
    use lh_application::handlers::exploration::Exploration;

    const FRAGMENT: u32 = 5_060_001;
    const PIECE: u32 = 5_043_114;
    const UTENSIL: u32 = 5_080_001;
    let dir = tempfile::tempdir().unwrap();
    let store = setup_batch6(dir.path()).await;
    let catalog = super::batch4_5::build_exploration_test_catalog(
        dir.path(),
        "furniture_fragments",
        vec![
            (
                "data/Item.json",
                json!({
                    "item": {"datas": [
                        {"i_d": FRAGMENT, "quality": 2, "new_bag_item_tag": 9},
                        {"i_d": PIECE, "quality": 2, "new_bag_item_tag": 9},
                        {"i_d": UTENSIL, "quality": 2, "new_bag_item_tag": 9}
                    ]},
                    "item_tag": {"datas": [{"i_d": 9, "new_tag": 9, "in_battle_bag": false}]}
                }),
            ),
            (
                "data/Furniture.json",
                json!({"furniture": {"datas": [{
                    "i_d": 1, "item_i_d": PIECE, "collection_i_d": 7,
                    "items": [{"furniture_fragment_i_d": FRAGMENT, "need_item_count": 50}]
                }]}}),
            ),
            (
                "data/Utensil.json",
                json!({"utensil": {"datas": [{
                    "i_d": 1, "item_i_d": UTENSIL, "collection_i_d": 7,
                    "items": [{"furniture_fragment_i_d": FRAGMENT, "need_item_count": 50}]
                }]}}),
            ),
            (
                "data/Reward.json",
                json!({
                    "reward_pool": {"datas": []},
                    "reward_item_pool": {"datas": [{
                        "i_d": 7,
                        "reward_item_pool_group": [
                            {"item_i_d": PIECE, "item_min_count": 1, "item_max_count": 1}
                        ]
                    }]}
                }),
            ),
        ],
    );
    let bench = Bench {
        store,
        catalog,
        _dir: dir,
    };
    let add_fragments = async |count| {
        let mut tx = bench.store.begin().await.unwrap();
        tx.adjust_stackable(PLAYER, FRAGMENT, 1, count)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    };
    let claim = async |key: &'static str, archaeology_type| {
        let req = pb::TreasureIllustrationRewardReq {
            archaeology_type,
            id: 1,
        };
        bench
            .run(
                Exploration,
                cmd::TREASURE_ILLUSTRATION_REWARD_REQ,
                key,
                &req,
            )
            .await
    };

    add_fragments(49).await;
    assert_ne!(claim("early", 3).await.reply.status, OK);
    add_fragments(11).await;
    let first = claim("enough", 3).await;
    assert_eq!(first.reply.status, OK);
    assert_eq!(bench.balance(FRAGMENT).await, 10);
    // The client takes the fragments off its bag when the reply arrives, so the notice behind it
    // has to carry what is left.
    let left = first
        .notices
        .iter()
        .filter(|notice| notice.msg_id == cmd::PACK_NOTICE)
        .flat_map(|notice| {
            pb::PackNotice::decode(notice.payload.as_slice())
                .unwrap()
                .items
        })
        .filter_map(|detail| detail.main_item)
        .find(|item| item.item_id == FRAGMENT)
        .and_then(|item| match item.item {
            Some(pb::item_info::Item::BaseItem(base)) => Some(base.num),
            _ => None,
        });
    assert_eq!(left, Some(10));
    assert_repeated(&first, &claim("enough", 3).await);

    // Owning the piece is not enough for another one.
    assert_ne!(claim("too-few", 3).await.reply.status, OK);
    assert_eq!(bench.balance(PIECE).await, 1);
    add_fragments(140).await;
    assert_eq!(claim("second", 3).await.reply.status, OK);
    assert_eq!(bench.balance(PIECE).await, 2);
    assert_eq!(bench.balance(FRAGMENT).await, 100);

    assert_eq!(claim("utensil", 2).await.reply.status, OK);
    assert_eq!(bench.balance(FRAGMENT).await, 50);
    assert_ne!(claim("utensil-again", 2).await.reply.status, OK);
    assert_eq!(bench.balance(FRAGMENT).await, 50);
}

/// Inscriptions are single pieces, not a stack: a granted one can be attached,
/// moves between weapons, and comes off when another one replaces it.
#[tokio::test]
async fn inscriptions_attach_move_and_swap() {
    let (dir, store, ids) = setup_batch2_3().await;
    let catalog = batch2_3_catalog(dir.path());
    let mut tx = store.begin().await.unwrap();
    // The fixture keeps two of 7001 as a stack, as older saves do.
    tx.adjust_stackable(PLAYER, 7001, 1, -1).await.unwrap();
    tx.grant_inscription(PLAYER, 7002).await.unwrap();
    let mut gear = tx.load_all_gear_map(PLAYER).await.unwrap();
    let second = ids.weapon_wrong_sys;
    let mut weapon = gear.remove(&second).unwrap();
    weapon.main_stats["strength_level"] = serde_json::json!(2);
    tx.update_gear_stats_and_rank(PLAYER, second, 5, false, &weapon.main_stats)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let bench = Bench {
        store,
        catalog,
        _dir: dir,
    };
    let first = ids.weapon_ok;
    let attach = async |key: &'static str, weapon_instance_id, inscription_id| {
        bench
            .run(
                CharacterAndEquipment,
                cmd::WEAPON_INSCRIPTION_INLAID_REQ,
                key,
                &pb::WeaponInscriptionInlaidReq {
                    weapon_instance_id,
                    inscription_id,
                },
            )
            .await
    };
    let weapons = |rsp: &pb::WeaponInscriptionInlaidRsp| {
        rsp.weapon_instances
            .iter()
            .map(|w| (w.instance_id, w.inscription1))
            .collect::<Vec<_>>()
    };
    let places = |rsp: &pb::WeaponInscriptionInlaidRsp| {
        rsp.inscriptions
            .iter()
            .map(|i| (i.inscription_id, i.weapon_instance_id))
            .collect::<Vec<_>>()
    };

    // One that was granted, never stacked.
    let out = attach("granted", first, 7002).await;
    let rsp = reply!(WeaponInscriptionInlaidRsp, out);
    assert_eq!(rsp.status, OK);
    assert_eq!(weapons(&rsp), [(first, 7002)]);

    // Stars are the strengthening level; the rank of the row does not count.
    assert_ne!(attach("two-stars", second, 7002).await.reply.status, OK);
    let mut tx = bench.store.begin().await.unwrap();
    weapon.main_stats["strength_level"] = serde_json::json!(3);
    tx.update_gear_stats_and_rank(PLAYER, second, 0, false, &weapon.main_stats)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // Moving it takes it off the first weapon.
    let moved = attach("move", second, 7002).await;
    let rsp = reply!(WeaponInscriptionInlaidRsp, moved);
    assert_eq!(rsp.status, OK);
    assert_eq!(weapons(&rsp), [(second, 7002), (first, 0)]);
    assert_eq!(places(&rsp), [(7002, second)]);

    // One from an old save's stack replaces it, for the change price.
    let gold = bench.balance(101).await;
    let swapped = attach("swap", second, 7001).await;
    let rsp = reply!(WeaponInscriptionInlaidRsp, swapped);
    assert_eq!(rsp.status, OK);
    assert_eq!(weapons(&rsp), [(second, 7001)]);
    assert_eq!(places(&rsp), [(7001, second), (7002, 0)]);
    assert_eq!(bench.balance(101).await, gold - 500);
    assert_eq!(bench.balance(7001).await, 0);

    // The client keeps inscriptions apart from stacks, so none is announced as one.
    for out in [&out, &moved, &swapped] {
        for notice in &out.notices {
            if notice.msg_id == cmd::PACK_NOTICE {
                let pack = pb::PackNotice::decode(notice.payload.as_slice()).unwrap();
                assert!(pack.items.iter().all(|detail| {
                    detail
                        .main_item
                        .as_ref()
                        .is_none_or(|info| ![7001, 7002].contains(&info.item_id))
                }));
            }
        }
    }

    // The swapped one is still owned, and an old request changes nothing.
    assert_repeated(&moved, &attach("move", second, 7002).await);
    let back = attach("back", first, 7002).await;
    assert_eq!(back.reply.status, OK);
    assert_eq!(bench.balance(101).await, gold - 500);

    // One that is not owned stays refused.
    assert_ne!(attach("unknown", first, 7003).await.reply.status, OK);
}
