//! Life-skill proficiency comes from the quests of the current level, each up to its limit.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::*;
use lh_application::{
    handlers::{
        economy_and_inventory::EconomyAndInventory,
        item_ops::BatchInventoryRepository,
        life_and_crafting::{LifeAndCrafting, LifeProfessionRow, LifeReader, LifeRepository},
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, Repository, SubsystemHandler, UnitOfWork,
    },
};
use serde_json::json;

const PLAYER: PlayerId = PlayerId(42);
const SURE_FOOD: u32 = 7101;
const FAILING_FOOD: u32 = 7102;
const FISH: u32 = 7201;

struct NoonClock;

impl lh_application::ports::Clock for NoonClock {
    fn unix_millis(&self) -> i64 {
        // A game day lasts 24 real minutes, so 12 minutes after its start is noon.
        1_775_100_000_000 / 86_400_000 * 86_400_000 + 12 * 60_000
    }
}

struct Bench {
    store: SqliteStore,
    catalog: VerifiedCatalog,
    _dir: tempfile::TempDir,
}

impl Bench {
    async fn new() -> Self {
        let (dir, store) = setup_batch4_5().await;
        let quest = |id: u32, proficiency: u32, limit: u32| json!({"achieve_condition_i_d": id, "proficiency": proficiency, "complete_limit": limit});
        let condition = |id: u32, kind: u32, param: &[u32]| json!({"i_d": id, "new_achieve_condition": kind, "param": param, "count_param": 1});
        let recipe = |id: u32, chance: f64| {
            json!({"i_d": id, "cook_level": 1, "need_item_i_d": 11, "need_item_count": 1,
                "cook_food_items": [{"food_item_i_d": 7100, "food_item_count": 1}],
                "successful_probability": chance, "get_item_i_d": id, "new_cook_tool_type": 2})
        };
        let mut big_fish = condition(9305, 31, &[]);
        big_fish["count_param"] = json!(3);
        let catalog = build_exploration_test_catalog(
            dir.path(),
            "life_level_quests",
            vec![
                (
                    "data/Item.json",
                    json!({"item": {"datas": [
                        {"i_d": 11, "new_bag_item_tag": 25},
                        {"i_d": 101, "new_bag_item_tag": 9},
                        {"i_d": 7100, "new_bag_item_tag": 9},
                        {"i_d": SURE_FOOD, "new_bag_item_tag": 10},
                        {"i_d": FAILING_FOOD, "new_bag_item_tag": 10},
                        {"i_d": FISH, "new_bag_item_tag": 9}
                    ]}}),
                ),
                (
                    "data/Achieve.json",
                    json!({"achieve": {"datas": [
                        condition(9101, 22, &[]), condition(9102, 23, &[]),
                        condition(9103, 20, &[SURE_FOOD]), condition(9104, 21, &[2]),
                        condition(9105, 21, &[3]), condition(9106, 24, &[]),
                        condition(9107, 75, &[]), condition(9201, 22, &[]),
                        condition(9301, 26, &[]), condition(9302, 28, &[FISH]),
                        condition(9303, 30, &[1]), condition(9304, 30, &[2]), big_fish
                    ]}}),
                ),
                (
                    "data/Cooking.json",
                    json!({
                        "cook_food": {"datas": [recipe(SURE_FOOD, 1.0), recipe(FAILING_FOOD, 0.0)]},
                        "cook_level": {"datas": [
                            {"i_d": 1, "upgrade_level_by_proficiency": 10_000, "cook_level_quest": [
                                quest(9101, 200, 2), quest(9102, 100, 1), quest(9103, 300, 3),
                                quest(9104, 50, 3), quest(9105, 9_000, 3), quest(9106, 600, 5),
                                quest(9107, 40, 5)
                            ]},
                            {"i_d": 2, "upgrade_level_by_proficiency": 10_000,
                                "cook_level_quest": [quest(9201, 70, 5)]}
                        ]},
                        "cook_spell": {"datas": [{"i_d": 11_001, "cook_spell_items": [
                            {"level": 1, "need_cook_level": 1, "need_time": 3_600,
                                "need_currency_i_d": 101, "need_currency_count": 1}
                        ]}]}
                    }),
                ),
                (
                    "data/Fishing.json",
                    json!({
                        "fishing_info": {"datas": [{"i_d": FISH, "item_i_d": FISH, "need_level": 1,
                            "min_size": 20.0, "max_size": 40.0, "new_size_type": 3}]},
                        "fishing_level": {"datas": [{"i_d": 1, "upgrade_level_by_proficiency": 10_000,
                            "fishing_level_quest": [quest(9301, 100, 1), quest(9302, 200, 1),
                                quest(9303, 30, 1), quest(9304, 9_000, 1), quest(9305, 7, 1)]}]}
                    }),
                ),
            ],
        );
        let mut tx = store.begin().await.unwrap();
        for (item, tab) in [(11, 25), (101, 9), (7100, 9), (SURE_FOOD, 10)] {
            tx.adjust_stackable(PLAYER, item, tab, 50).await.unwrap();
        }
        tx.commit().await.unwrap();
        Self {
            store,
            catalog,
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
            clock: &NoonClock,
        };
        let payload = body.encode_to_vec();
        let frame = InboundCommand {
            msg_id: id,
            packet_id: 1,
            cs_seq_id: 1,
            payload: &payload,
        };
        let out = handler.handle(&ctx, &frame).await.unwrap();
        assert_eq!(out.reply.status, OK, "{key}");
        out
    }

    async fn cook(&self, food_id: u32, key: &str) -> HandlerOutput {
        let req = pb::CookingFoodReq {
            food_id,
            ..Default::default()
        };
        self.run(LifeAndCrafting, cmd::COOKING_FOOD_REQ, key, &req)
            .await
    }

    async fn profession(&self, life_type: u32) -> LifeProfessionRow {
        let mut tx = self.store.begin().await.unwrap();
        let row = tx.load_life_profession(PLAYER, life_type).await.unwrap();
        tx.rollback().await.unwrap();
        row
    }

    async fn paid(&self, life_type: u32, condition: u32) -> Option<(u32, bool)> {
        self.store
            .list_life_achieves(PLAYER, life_type)
            .await
            .unwrap()
            .into_iter()
            .find(|row| row.achieve_id == condition)
            .map(|row| (row.count, row.rewarded))
    }

    async fn set_level(&self, life_type: u32, level: u32) {
        let mut tx = self.store.begin().await.unwrap();
        let row = LifeProfessionRow {
            life_type,
            level,
            proficiency: 0,
        };
        tx.save_life_profession(PLAYER, &row).await.unwrap();
        tx.commit().await.unwrap();
    }
}

/// Proficiency and quest state announced by one action.
fn announced(out: &HandlerOutput) -> Option<(u32, pb::LifeAchieve)> {
    let find = |id| out.notices.iter().find(|notice| notice.msg_id == id);
    let value =
        pb::LifeProficiencyNotice::decode(find(cmd::LIFE_PROFICIENCY_NOTICE)?.payload.as_slice())
            .unwrap();
    let achieves =
        pb::LifeAchieveNotice::decode(find(cmd::LIFE_ACHIEVE_NOTICE)?.payload.as_slice()).unwrap();
    Some((
        value.life_proficiency.unwrap().proficiency_value,
        achieves.life_achieves.into_iter().next().unwrap(),
    ))
}

#[tokio::test]
async fn cooking_pays_each_quest_of_the_level_up_to_its_limit() {
    let bench = Bench::new().await;
    bench.set_level(1, 1).await;

    // Success 200, this dish 300, this tool 50. The other tool does not count.
    let (value, state) = announced(&bench.cook(SURE_FOOD, "a").await).unwrap();
    assert_eq!(value, 550);
    assert!(
        state
            .life_achieve
            .iter()
            .any(|a| (a.achieve_id, a.count) == (9101, 1))
    );
    assert!(state.rewarded_life_achieve_id_lst.is_empty());
    assert_eq!(bench.paid(1, 9105).await, None);

    // The same request again pays nothing.
    assert!(bench.cook(SURE_FOOD, "a").await.notices.is_empty());
    assert_eq!(bench.profession(1).await.proficiency, 550);

    // The success quest is used up by the second dish; the client keeps seeing count 1.
    let (value, state) = announced(&bench.cook(SURE_FOOD, "b").await).unwrap();
    assert_eq!(value, 1_100);
    assert_eq!(bench.paid(1, 9101).await, Some((2, true)));
    assert!(
        state
            .life_achieve
            .iter()
            .any(|a| (a.achieve_id, a.count) == (9101, 1))
    );
    assert_eq!(state.rewarded_life_achieve_id_lst, [9101]);

    bench.cook(SURE_FOOD, "c").await;
    assert_eq!(bench.profession(1).await.proficiency, 1_450);

    // A failed dish has its own quest, then falls back to the small base amount, as does success.
    bench.cook(FAILING_FOOD, "d").await;
    assert_eq!(bench.profession(1).await.proficiency, 1_550);
    bench.cook(FAILING_FOOD, "e").await;
    assert_eq!(bench.profession(1).await.proficiency, 1_552);
    bench.cook(SURE_FOOD, "f").await;
    assert_eq!(bench.profession(1).await.proficiency, 1_562);

    // The next level has its own quests.
    bench.set_level(1, 2).await;
    bench.cook(SURE_FOOD, "g").await;
    assert_eq!(bench.profession(1).await.proficiency, 70);
}

#[tokio::test]
async fn studying_eating_and_fishing_pay_their_quests() {
    let bench = Bench::new().await;
    bench.set_level(1, 1).await;
    bench.set_level(2, 1).await;

    let study = |force| pb::LifeSkillLevelUpReq {
        life_type: 1,
        skill_id: 11_001,
        is_force_study: force,
    };
    let id = cmd::LIFE_SKILL_LEVEL_UP_REQ;
    let out = bench.run(LifeAndCrafting, id, "study", &study(false)).await;
    assert_eq!(announced(&out).unwrap().0, 600);

    let eat = pb::ItemUseReq {
        item_id: SURE_FOOD,
        num: 7,
        ..Default::default()
    };
    let out = bench
        .run(EconomyAndInventory, cmd::ITEM_USE_REQ, "eat", &eat)
        .await;
    assert_eq!(announced(&out).unwrap().0, 600 + 5 * 40);
    assert_eq!(bench.paid(1, 9107).await, Some((5, true)));
    let out = bench
        .run(EconomyAndInventory, cmd::ITEM_USE_REQ, "eat-more", &eat)
        .await;
    assert!(announced(&out).is_none());

    // Any catch 100, this fish 200, by day 30, large 7. Night does not count.
    let cast = pb::FishingReq::default();
    let out = bench
        .run(LifeAndCrafting, cmd::FISHING_REQ, "cast", &cast)
        .await;
    assert_eq!(announced(&out).unwrap().0, 337);
    assert_eq!(bench.paid(2, 9304).await, None);
    bench
        .run(LifeAndCrafting, cmd::FISHING_REQ, "cast-2", &cast)
        .await;
    assert_eq!(bench.profession(2).await.proficiency, 342);
}
