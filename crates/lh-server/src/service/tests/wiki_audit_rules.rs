//! Rules corrected after comparing the server with the game's wiki and tables.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::*;
use lh_application::{
    ServiceError,
    handlers::{
        account_and_social::{AccountSocialRepository, send_birthday_mail_tx},
        economy_and_inventory::{EconomyAndInventory, EconomyRepository},
        garden_and_housing::{FURNITURE_MAKING, GardenAndHousing},
        life_and_crafting::{LifeRepository, LifeSkillRow},
    },
    layout::GardenAccessContext,
    ports::{
        Clock, CommandContext, HandlerOutput, InboundCommand, Repository, SubsystemHandler,
        UnitOfWork,
    },
};
use lh_domain::economy::{cn_day_number, cn_day_start};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

const PLAYER: PlayerId = PlayerId(42);
/// 06:00 CN time, one hour into a game day.
const MORNING: i64 = 1_775_080_800;
const DAY: i64 = 86_400;

#[derive(Clone)]
struct TestClock(Arc<AtomicI64>);

impl TestClock {
    fn set(&self, secs: i64) {
        self.0.store(secs * 1_000, Ordering::SeqCst);
    }
}

impl Clock for TestClock {
    fn unix_millis(&self) -> i64 {
        self.0.load(Ordering::SeqCst)
    }
}

struct Bench {
    store: SqliteStore,
    catalog: VerifiedCatalog,
    clock: TestClock,
    _dir: tempfile::TempDir,
}

impl Bench {
    async fn new(name: &str) -> Self {
        let (dir, store) = setup_batch4_5().await;
        build_exploration_test_catalog(dir.path(), name, Vec::new());
        // Rows for these rules on top of the shared synthetic tables.
        let extended = |file: &str, table: &str, rows: &[Value]| {
            let path = dir
                .path()
                .join(format!("batch4_5_catalog/data/{file}.json"));
            let mut data: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            let datas = data[table]["datas"].as_array_mut().unwrap();
            datas.retain(|row| {
                rows.iter()
                    .all(|new| new["key"].is_null() || new["key"] != row["key"])
            });
            datas.extend_from_slice(rows);
            data
        };
        let catalog = build_exploration_test_catalog(
            dir.path(),
            name,
            vec![
                (
                    "data/Item.json",
                    extended(
                        "Item",
                        "item",
                        &[json!({"i_d": 4610161, "new_bag_item_tag": 9})],
                    ),
                ),
                (
                    "data/GlobalConfig.json",
                    extended(
                        "GlobalConfig",
                        "config",
                        &[
                            json!({"key": "HomeLikesNum", "values": ["1"]}),
                            json!({"key": "Birthday_Email_Item", "values": ["4610161:1"]}),
                        ],
                    ),
                ),
                (
                    "data/Reward.json",
                    json!({
                        "reward_pool": {"datas": [
                            {"i_d": 101, "reward_pool_group": [{"reward_pool_group_i_d": 101}]}]},
                        "reward_item_pool": {"datas": [
                            {"i_d": 101, "reward_item_pool_group": [{"item_i_d": 102, "item_min_count": 10}]}]}
                    }),
                ),
                (
                    "data/Make.json",
                    json!({"make_spell": {"datas": [{"i_d": 34300, "make_spell_items": [
                        {"level": 1, "new_life_spell_effect_type": 20, "spell_param1": 2.0}
                    ]}]}}),
                ),
                (
                    "data/Mail.json",
                    json!({"mail": {"datas": [
                        {"i_d": 16, "text_i_d": 16, "day": 60, "new_mail_type": 4}]}}),
                ),
                (
                    "data/String_Simplified.json",
                    json!({"string_mail": {"datas": [
                        {"i_d": 16, "text": ["title", "sender", "text"]}]}}),
                ),
            ],
        );
        let clock = TestClock(Arc::new(AtomicI64::new(MORNING * 1_000)));
        Self {
            store,
            catalog,
            clock,
            _dir: dir,
        }
    }

    async fn run<H: SubsystemHandler<SqliteStore>>(
        &self,
        handler: H,
        id: MsgId,
        key: &str,
        body: &impl Message,
    ) -> Result<HandlerOutput, ServiceError> {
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
            garden_access: GardenAccessContext::Own(PLAYER),
            request_key: key,
            dungeon_return: None,
            catalog: &self.catalog.0,
            clock: &self.clock,
        };
        let payload = body.encode_to_vec();
        let frame = InboundCommand {
            msg_id: id,
            packet_id: 1,
            cs_seq_id: 1,
            payload: &payload,
        };
        handler.handle(&ctx, &frame).await
    }

    async fn open_supply_box(&self, key: &str) -> pb::SupplyBoxRewardRsp {
        let req = pb::SupplyBoxRewardReq {};
        let out = self
            .run(EconomyAndInventory, cmd::SUPPLY_BOX_REWARD_REQ, key, &req)
            .await
            .unwrap();
        pb::SupplyBoxRewardRsp::decode(out.reply.payload.as_slice()).unwrap()
    }
}

#[tokio::test]
async fn supply_box_gives_one_or_ten_stones_ten_times_a_day() {
    let bench = Bench::new("supply_box").await;
    let mut tx = bench.store.begin().await.unwrap();
    // The last column is what an older server wrote.
    tx.save_supply_box(PLAYER, "scheduled", MORNING, &MORNING.to_string())
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let tomorrow = cn_day_start(cn_day_number(MORNING) + 1);
    let mut now = MORNING;
    for round in 1..=10 {
        bench.clock.set(now);
        let rsp = bench.open_supply_box(&format!("box{round}")).await;
        assert_eq!(rsp.status, OK, "box {round}");
        let Some(pb::item_info::Item::BaseItem(stones)) =
            &rsp.items[0].main_item.as_ref().unwrap().item
        else {
            panic!("not a stack");
        };
        assert_eq!(stones.item_id, 102);
        assert!(matches!(stones.num, 1 | 10), "{} stones", stones.num);
        if round < 10 {
            assert!((600..=1_800).contains(&(rsp.next_reward_time - now)));
        } else {
            assert_eq!(rsp.next_reward_time, tomorrow);
        }
        now = rsp.next_reward_time;
    }
    bench.clock.set(tomorrow - 1);
    assert_ne!(bench.open_supply_box("early").await.status, OK);
    bench.clock.set(tomorrow);
    let rsp = bench.open_supply_box("next day").await;
    assert_eq!(rsp.status, OK);
    assert!(rsp.next_reward_time <= tomorrow + 1_800);
}

#[tokio::test]
async fn furniture_skill_adds_garden_likes() {
    let bench = Bench::new("garden_likes").await;
    let mut left = Vec::new();
    for round in 0..5 {
        if round == 1 {
            let mut tx = bench.store.begin().await.unwrap();
            let skill = LifeSkillRow {
                life_type: FURNITURE_MAKING,
                skill_id: 34300,
                level: 1,
                start_study_time: 0,
                studying_level: 0,
                study_finish_time: 0,
            };
            tx.upsert_life_skill(PLAYER, &skill).await.unwrap();
            tx.commit().await.unwrap();
        }
        let req = pb::DoLikesReq {};
        let key = format!("like{round}");
        let out = bench
            .run(GardenAndHousing, cmd::DO_LIKES_REQ, &key, &req)
            .await
            .unwrap();
        let rsp = pb::DoLikesRsp::decode(out.reply.payload.as_slice()).unwrap();
        left.push((rsp.status == OK).then_some(rsp.left_like_nums));
    }
    assert_eq!(left, [Some(0), Some(1), Some(0), None, None]);
}

#[tokio::test]
async fn birthday_mail_arrives_once_and_survives_reading() {
    let bench = Bench::new("birthday_mail").await;
    let send = async |birthday: &str, now: i64| {
        let mut tx = bench.store.begin().await.unwrap();
        let sent = send_birthday_mail_tx(&mut tx, &bench.catalog.0, PLAYER, birthday, now)
            .await
            .unwrap();
        let mails = tx.list_mails_tx(PLAYER).await.unwrap();
        tx.commit().await.unwrap();
        (sent, mails)
    };
    let (_, month, day) = lh_domain::economy::cn_date(MORNING);
    let birthday = format!("2000-{month:02}-{day:02}");

    assert!(!send(&birthday, MORNING - DAY).await.0);
    assert!(!send("", MORNING).await.0);
    let (sent, mails) = send(&birthday, MORNING).await;
    assert!(sent);
    let mail = mails.iter().find(|mail| mail.model_id == 16).unwrap();
    assert_eq!(
        (mail.title.as_str(), mail.sender.as_str(), mail.overdue_day),
        ("title", "sender", 60)
    );
    assert_eq!(mail.rewards, [(4610161, 1)]);
    assert!(!send(&birthday, MORNING + 60).await.0);
    assert!(!send(&birthday, MORNING + 365 * DAY).await.0);

    // Reading the mail and clearing the read ones must not throw the present away.
    let operate = async |operate_type: i32, key: &str| {
        let req = pb::OperateMailsReq {
            operate_type,
            mail_id: mail.mail_id,
        };
        let out = bench
            .run(
                lh_application::handlers::account_and_social::AccountAndSocial,
                cmd::OPERATE_MAILS_REQ,
                key,
                &req,
            )
            .await
            .unwrap();
        out.reply.status
    };
    assert_eq!(operate(1, "read").await, OK);
    assert_eq!(operate(3, "clear").await, OK);
    assert_eq!(operate(5, "claim").await, OK);
    let owned = bench
        .store
        .read_test_stackable_balance(PLAYER, 4610161)
        .await
        .unwrap();
    assert_eq!(owned, 1);
}

#[tokio::test]
async fn login_on_the_birthday_brings_the_mail() {
    let bench = Bench::new("birthday_login").await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = bench.store.shared();
        let mode = Mode {
            credential: Some(credential()),
            catalog: Some(bench.catalog),
            host_clock: Some(Arc::new(bench.clock.clone())),
            ..Default::default()
        };
        let shutdown = shutdown.clone();
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let (_, month, day) = lh_domain::economy::cn_date(MORNING + DAY);
    // The day before, the player sets the birthday. The day itself brings one mail, on the first login.
    bench.clock.set(MORNING);
    let (mut client, ..) = boot_client(address).await;
    let named: pb::ChangeNickNameRsp = client
        .rpc(
            cmd::CHANGE_NICK_NAME_REQ,
            cmd::CHANGE_NICK_NAME_RSP,
            pb::ChangeNickNameReq {
                nick_name: "Tester".into(),
                birthday: format!("2000-{month:02}-{day:02}"),
            },
        )
        .await;
    assert_eq!(named.status, OK);
    drop(client);
    bench.clock.set(MORNING + DAY);
    for _ in 0..2 {
        let (mut client, ..) = boot_client(address).await;
        let rsp: pb::GetMailsRsp = client
            .rpc(cmd::GET_MAILS_REQ, cmd::GET_MAILS_RSP, pb::GetMailsReq {})
            .await;
        assert_eq!(rsp.status, OK);
        assert_eq!(rsp.mails.len(), 1);
        assert_eq!((rsp.mails[0].model_id, rsp.mails[0].mail_state), (16, 0));
        assert_eq!(rsp.mails[0].items[0].item_id, 4610161);
    }
    shutdown.cancel();
    task.await.unwrap();
}
