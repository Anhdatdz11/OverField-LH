//! Regressions fixed after W6.1.0: the pet bag, the reward of a Gomoku game, game coins, picking
//! single drops, the first find of a gathering item, answers that end a challenge or hide a chest, and
//! dice games.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        exploration::{Exploration, ExplorationRepository, PendingChestItem, TreasureBoxRow},
        item_ops::{BatchInventoryRepository, ITEM_GAME_COIN},
        progression::ProgressionRepository,
    },
    ports::{HandlerOutput, Repository, UnitOfWork},
};

const PLAYER: PlayerId = PlayerId(42);
const FAIR_COIN: u32 = 121;
const BOARD: usize = 15;

fn noon() -> i64 {
    lh_catalog::parse_cn_datetime("2026-12-28 12:00:00").unwrap()
}

async fn new_rig() -> Rig {
    Rig::new(load_cn_catalog(), noon() * 1_000, 621).await
}

async fn balance(store: &SqliteStore, item: u32) -> i64 {
    store
        .read_test_stackable_balance(PLAYER, item)
        .await
        .unwrap()
}

async fn set_balance(store: &SqliteStore, item: u32, wanted: i64) {
    let mut tx = store.begin().await.unwrap();
    let now = tx.stackable_balance(PLAYER, item).await.unwrap();
    tx.adjust_stackable(PLAYER, item, 9, wanted - now)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
}

async fn ask<M: Message + Default>(
    rig: &Rig,
    scene: u32,
    id: MsgId,
    key: &str,
    body: &impl Message,
) -> (M, HandlerOutput) {
    let out = rig.run(Exploration, scene, id, key, body).await;
    (M::decode(out.reply.payload.as_slice()).unwrap(), out)
}

async fn gomoku(rig: &Rig, key: &str, wins: bool, coins: bool) -> pb::GomokuSinglePlayerRewardRsp {
    let mut board = vec![0; BOARD * BOARD];
    board[..if wins { 5 } else { 4 }].fill(1);
    let body = pb::GomokuSinglePlayerRewardReq {
        board,
        self_: 1,
        last_row: 0,
        last_col: 0,
        is_use_game_coin: coins,
    };
    let id = cmd::GOMOKU_SINGLE_PLAYER_REWARD_REQ;
    ask(rig, 9999, id, key, &body).await.0
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_gomoku_game_pays_once_for_each_coin_up_to_three() {
    let rig = new_rig().await;
    set_balance(&rig.store, ITEM_GAME_COIN, 5).await;
    set_balance(&rig.store, FAIR_COIN, 0).await;
    // Pool 6003 holds 1500 for a win, pool 6002 holds 1200 for a loss.
    let mut fair = 0;
    for (key, wins, left, paid) in [
        ("s-1", true, 2, 3 * 1500),
        ("s-1", true, 2, 0),
        ("s-2", false, 0, 2 * 1200),
    ] {
        let rsp = gomoku(&rig, key, wins, true).await;
        assert_eq!((rsp.status, rsp.is_self_win), (OK, wins));
        assert_eq!(rsp.items.len(), 1);
        fair += paid;
        assert_eq!(balance(&rig.store, ITEM_GAME_COIN).await, left);
        assert_eq!(balance(&rig.store, FAIR_COIN).await, fair);
    }
    assert_ne!(gomoku(&rig, "s-3", true, true).await.status, OK);
    let unpaid = gomoku(&rig, "s-4", true, false).await;
    assert_eq!((unpaid.status, unpaid.items.len()), (OK, 0));
    assert_eq!(balance(&rig.store, FAIR_COIN).await, fair);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn game_coins_come_back_one_every_three_hours() {
    const HOUR: i64 = 3_600;
    let rig = new_rig().await;
    let mode = Mode {
        catalog: Some(load_cn_catalog()),
        ..Default::default()
    };
    let at = async |hours: i64, secs: i64| {
        let ms = (noon() + hours * HOUR + secs) * 1_000;
        let mut time = timeline::RequestTime::new(ms, false);
        let mut schedule = timeline::Schedule::default();
        schedule
            .advance(&rig.store, &mode, PLAYER, &mut time)
            .await
            .unwrap();
        balance(&rig.store, ITEM_GAME_COIN).await
    };
    set_balance(&rig.store, ITEM_GAME_COIN, 1).await;
    // The first time brings the starting coins, once.
    assert_eq!(at(0, 0).await, 6);
    set_balance(&rig.store, ITEM_GAME_COIN, 1).await;
    assert_eq!(at(0, 0).await, 1);
    assert_eq!(at(3, -1).await, 1);
    assert_eq!(at(3, 0).await, 2);
    // Half a wait is not lost.
    assert_eq!(at(7, HOUR / 2).await, 3);
    assert_eq!(at(9, 0).await, 4);
    assert_eq!(at(40, 0).await, 6);
    // More than the limit, as from a supply pack, stays.
    set_balance(&rig.store, ITEM_GAME_COIN, 20).await;
    assert_eq!(at(60, 0).await, 20);
}

fn drop_item(item_id: u32) -> Option<PendingChestItem> {
    Some(PendingChestItem {
        item_id,
        count: 1,
        gear: None,
    })
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn single_picks_count_only_the_items_still_on_the_ground() {
    let rig = new_rig().await;
    let items = [101, 102, 111, 124];
    let mut tx = rig.store.begin().await.unwrap();
    // The empty place is what older versions left behind.
    let slots = [
        drop_item(items[0]),
        None,
        drop_item(items[1]),
        drop_item(items[2]),
        drop_item(items[3]),
    ];
    let index = tx
        .insert_floor_drop(PLAYER, "scene:1:1", 7, 1205, &slots)
        .await
        .unwrap()
        .unwrap();
    tx.commit().await.unwrap();
    let pick = async |key: &str, pick_index: i32| {
        let body = pb::PickupReq {
            drop_item_index: index,
            pick_index,
        };
        let (rsp, _) = ask::<pb::PickupRsp>(&rig, 1, cmd::PICKUP_REQ, key, &body).await;
        let ids: Vec<u32> = rsp
            .items
            .iter()
            .map(|item| item.main_item.as_ref().unwrap().item_id)
            .collect();
        (rsp.status, ids)
    };
    assert_eq!(pick("s-1", 1).await, (OK, vec![items[1]]));
    assert_eq!(pick("s-2", 0).await, (OK, vec![items[0]]));
    assert_eq!(pick("s-3", 2).await.0, pb::StatusCode::BadReq as i32);
    assert_eq!(pick("s-4", 0).await, (OK, vec![items[2]]));
    assert_eq!(pick("s-5", -1).await, (OK, vec![items[3]]));
    for (key, at) in [("s-6", 0), ("s-7", -1)] {
        let gone = pb::StatusCode::AlreadyGotReward as i32;
        assert_eq!(pick(key, at).await.0, gone);
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn only_the_first_find_opens_the_reward_window() {
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    let (index, reward) = (298_531_613, 100_100_003);
    let scene = catalog
        .scenes()
        .iter()
        .map(|scene| scene.id.0)
        .find(|&scene| catalog.scene_gather_indices(scene).contains(&index))
        .unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    tx.set_player_scene_pose(PLAYER, scene, 1, 1, [0.0; 3], 0.0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let body = pb::GatherReq {
        gather_item: Some(pb::GatherItem {
            index,
            reward,
            is_lucky: false,
        }),
    };
    for (key, level) in [("s-1", 1), ("s-2", 0), ("s-3", 0)] {
        let (rsp, _) = ask::<pb::GatherRsp>(&rig, scene, cmd::GATHER_REQ, key, &body).await;
        assert_eq!((rsp.status, rsp.item_level), (OK, level), "{key}");
    }
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn refused_challenges_and_empty_chests_say_so() {
    let rig = new_rig().await;
    // Finishing without a start, with no time.
    let body = pb::ChallengeStateUpdateReq {
        challenge_id: 400_001,
        battle_state: lh_domain::combat::BATTLE_STATE_FINISH,
        ..Default::default()
    };
    let id = cmd::CHALLENGE_STATE_UPDATE_REQ;
    let (rsp, _) = ask::<pb::ChallengeStateUpdateRsp>(&rig, 1, id, "s-1", &body).await;
    assert_ne!(rsp.status, OK);
    assert_eq!(rsp.challenge_data.unwrap().challenge_id, 400_001);

    let mut tx = rig.store.begin().await.unwrap();
    let (scope_id, box_index) = (1, 7);
    let row = TreasureBoxRow {
        scope_id,
        box_index,
        opened: true,
        ..Default::default()
    };
    tx.upsert_treasure_box(PLAYER, &row).await.unwrap();
    tx.commit().await.unwrap();
    let body = pb::TreasureBoxOpenReq {
        treasure_box_index: box_index,
        ..Default::default()
    };
    let id = cmd::TREASURE_BOX_OPEN_REQ;
    let (rsp, _) = ask::<pb::TreasureBoxOpenRsp>(&rig, scope_id, id, "s-2", &body).await;
    assert_eq!(rsp.status, pb::StatusCode::TreasureBoxNotExist as i32);
}

#[tokio::test]
async fn the_login_tells_the_pet_limit_and_whole_drop_rates() {
    let (dir, store) = setup_batch4_5().await;
    let config = serde_json::json!({"config": {"datas": [
        {"key": "PetBagOriginal", "values": ["120"]}
    ]}});
    let files = vec![("data/GlobalConfig.json", config)];
    let catalog = build_exploration_test_catalog(dir.path(), "pet_limit", files);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            credential: Some(credential()),
            catalog: Some(catalog),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (client, _, data, _, _) = boot_client(addr).await;
    let rates = data.player_drop_rate_info.unwrap();
    assert_eq!((rates.kill_drop_rate, rates.treasure_drop_rate), (100, 100));
    assert_eq!(client.pet_limit, 120);
    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[tokio::test]
async fn two_players_who_throw_together_both_see_who_won() {
    use pb::throw_dice_result::DiceWonResult::{Loss, Win};
    let (dir, store) = setup().await;
    let catalog = verified_catalog(dir.path(), &[]);
    let visitor = seed_visitor(&store, &catalog).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        let mode = Mode {
            local_accounts: vec![visitor],
            credential: Some(credential()),
            catalog: Some(catalog),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (mut owner, ..) = boot_client(addr).await;
    let mut visitor = visit_owner(addr).await;
    // The second die lies 5 metres away, given in centimetres.
    for (client, x, pips) in [(&mut owner, 0, 3), (&mut visitor, 500, 5)] {
        // Notices about the other player come first.
        client.drain().await;
        let rsp: pb::ThrowDiceRsp = client
            .rpc(
                cmd::THROW_DICE_REQ,
                cmd::THROW_DICE_RSP,
                pb::ThrowDiceReq {
                    dice_id: 7,
                    position: Some(pb::Vector3 {
                        x,
                        decimal_places: 2,
                        ..Default::default()
                    }),
                    pips,
                },
            )
            .await;
        assert_eq!(rsp.status, OK);
    }
    for client in [&mut owner, &mut visitor] {
        let wait = super::super::dice::GAME_LENGTH + Duration::from_secs(10);
        let result = timeout(wait, async {
            loop {
                let frame = client.next().await;
                if frame.msg_id() == cmd::THROW_DICE_RESULT_NOTICE {
                    break frame.decode_message::<pb::ThrowDiceResultNotice>().unwrap();
                }
            }
        })
        .await
        .expect("no dice result");
        assert_eq!((result.status, result.zone_result_lst.len()), (OK, 1));
        let dice = &result.zone_result_lst[0].result_lst;
        assert!(dice.iter().all(|die| !die.player_name.is_empty()));
        let rows: Vec<_> = dice
            .iter()
            .map(|die| (die.player_id, die.dice_id, die.pips, die.won_result()))
            .collect();
        assert_eq!(rows, [(42, 7, 3, Loss), (91, 7, 5, Win)]);
    }
    drop((owner, visitor));
    shutdown.cancel();
    task.await.unwrap();
}
