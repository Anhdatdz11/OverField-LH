//! Achievements about one character, against what the original server sent the owner's account.
use super::reward_and_progress_fixes::load_cn_catalog;
use super::*;
use lh_application::{
    handlers::{
        character_and_equipment::{CharacterAndEquipment, CharacterEquipmentRepository},
        combat_and_dungeon::CombatAndDungeon,
        fashion_and_appearance::FashionAppearanceReader,
        item_ops::BatchInventoryRepository,
        progression::ProgressionRepository,
    },
    ports::{CommandContext, InboundCommand, Repository, SubsystemHandler, UnitOfWork},
    progress_engine::{producer_supported, settle_world_progress_tx},
};

pub(super) const PLAYER: PlayerId = PlayerId(8_150_155);
const LEVEL: u64 = 35;
const STAR: u64 = 87;
const BREAK: u64 = 90;

pub(super) struct Account {
    pub(super) store: SqliteStore,
    pub(super) catalog: lh_catalog::Catalog,
    pub(super) clock: SystemClock,
    _dir: tempfile::TempDir,
}

impl Account {
    /// A copy of the owner's account, after the login step that brings its counts up to date.
    pub(super) async fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let copy = dir.path().join("canonical.sqlite3");
        std::fs::copy(std::env::var_os("LH_TEST_CANONICAL_SAVE").unwrap(), &copy).unwrap();
        let account = Self {
            store: SqliteStore::open(&copy, 4).await.unwrap(),
            catalog: load_cn_catalog().0,
            clock: SystemClock,
            _dir: dir,
        };
        let mut tx = account.store.begin().await.unwrap();
        settle_world_progress_tx(&mut tx, &account.catalog, PLAYER, 1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        account
    }

    async fn count(&self, achieve: u32) -> (u64, bool) {
        let mut tx = self.store.begin().await.unwrap();
        let row = tx.get_achieve(PLAYER, achieve).await.unwrap();
        tx.rollback().await.unwrap();
        row.map_or((0, false), |row| (row.count, row.finished))
    }

    pub(super) async fn run<R: Message + Default>(
        &self,
        handler: impl SubsystemHandler<SqliteStore>,
        id: MsgId,
        key: &str,
        body: &impl Message,
    ) -> R {
        let out = self.send(handler, id, key, body).await;
        R::decode(out.reply.payload.as_slice()).unwrap()
    }

    pub(super) async fn send(
        &self,
        handler: impl SubsystemHandler<SqliteStore>,
        id: MsgId,
        key: &str,
        body: &impl Message,
    ) -> lh_application::ports::HandlerOutput {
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
            catalog: &self.catalog,
            clock: &self.clock,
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
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG, LH_TEST_CANONICAL_SAVE and the capture beside it"]
async fn growth_counts_match_the_original_server() {
    let account = Account::open().await;
    let kind = |id: u32| {
        account.catalog.achieve_row(id).unwrap()["new_achieve_condition"]
            .as_u64()
            .unwrap()
    };

    let capture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../OverField-LocalPlay/artifacts/beta1-world-parity3/lh-server.capture.json");
    let capture: serde_json::Value =
        serde_json::from_slice(&std::fs::read(capture).unwrap()).unwrap();
    let mut compared = [0, 0];
    for sent in capture["character_achievements"].as_array().unwrap() {
        let id = sent["achieve_id"].as_u64().unwrap() as u32;
        assert!(producer_supported(kind(id) as u32), "{id}");
        if [LEVEL, STAR, BREAK].contains(&kind(id)) {
            let count = sent["count"].as_u64().unwrap();
            let finished = sent["status"].as_u64().unwrap() >= 2;
            assert_eq!(account.count(id).await, (count, finished), "{id}");
            compared[0] += 1;
        }
    }

    let mut tx = account.store.begin().await.unwrap();
    let groups = tx
        .read_retained_section(PLAYER, "m1_boot_v1_2.achievement_groups")
        .await
        .unwrap()
        .unwrap();
    tx.rollback().await.unwrap();
    let groups: serde_json::Value = serde_json::from_str(&groups).unwrap();
    for group in groups["groups"].as_object().unwrap().values() {
        for sent in group["currentGroupAchieveInfo"]["achieveLst"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let id = sent["achieveId"].as_u64().unwrap() as u32;
            if kind(id) == BREAK {
                let count = sent["count"].as_u64().unwrap();
                assert_eq!(account.count(id).await.0, count, "{id}");
                compared[1] += 1;
            }
        }
    }
    assert_eq!(compared, [90, 150]);
    // The account already had every portrait its characters earned.
    assert_eq!(
        account.store.unlocked_heads(PLAYER).await.unwrap().len(),
        55
    );
    account.store.close().await;
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG and LH_TEST_CANONICAL_SAVE"]
async fn a_character_earns_its_achievements() {
    const CHARACTER: u32 = 401_005;
    const PORTRAIT: u32 = 44_105;
    let (level_20, together, leading) = (44_010_050, 44_010_053, 44_010_056);
    let account = Account::open().await;
    assert_eq!(account.count(level_20).await, (1, false));

    // Not reached yet, so there is nothing to claim.
    let badge = pb::GetCharacterAchievementBadgeAwardReq {
        character_id: CHARACTER,
        achievement_id: level_20,
    };
    let claim = |key: &'static str| {
        account.run::<pb::GetCharacterAchievementBadgeAwardRsp>(
            CharacterAndEquipment,
            cmd::GET_CHARACTER_ACHIEVEMENT_BADGE_AWARD_REQ,
            key,
            &badge,
        )
    };
    assert_ne!(claim("too-early").await.status, OK);
    assert!(
        !account
            .store
            .unlocked_heads(PLAYER)
            .await
            .unwrap()
            .contains(&PORTRAIT)
    );

    let mut tx = account.store.begin().await.unwrap();
    tx.adjust_stackable(PLAYER, 192, 1, 500).await.unwrap();
    tx.adjust_stackable(PLAYER, 101, 1, 10_000_000)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let raised: pb::CharacterLevelUpRsp = account
        .run(
            CharacterAndEquipment,
            cmd::CHARACTER_LEVEL_UP_REQ,
            "level",
            &pb::CharacterLevelUpReq {
                char_id: CHARACTER,
                nums: vec![0, 0, 500],
            },
        )
        .await;
    assert_eq!((raised.status, raised.level), (OK, 20));
    assert_eq!(account.count(level_20).await, (20, true));
    assert!(
        account
            .store
            .unlocked_heads(PLAYER)
            .await
            .unwrap()
            .contains(&PORTRAIT)
    );
    let paid = claim("claim").await;
    assert_eq!(paid.status, OK);
    assert_eq!(paid.update_items.len(), 1);
    assert_ne!(claim("again").await.status, OK);

    // Fights: everyone in the team, and the captain once more as captain.
    for (key, team, encounter) in [
        ("lead", [CHARACTER, 401_004], 1_001),
        ("follow", [401_004, CHARACTER], 1_002),
    ] {
        let mut tx = account.store.begin().await.unwrap();
        tx.save_active_team(PLAYER, &team).await.unwrap();
        tx.commit().await.unwrap();
        let request = pb::BattleEncounterStateUpdateReq {
            encounter_id: encounter,
            battle_state: 1,
        };
        for _ in 0..2 {
            // The second one is the client repeating itself.
            let won: pb::BattleEncounterStateUpdateRsp = account
                .run(
                    CombatAndDungeon,
                    cmd::BATTLE_ENCOUNTER_STATE_UPDATE_REQ,
                    key,
                    &request,
                )
                .await;
            assert_eq!(won.status, OK, "{key}");
        }
    }
    assert_eq!(account.count(together).await, (2, false));
    assert_eq!(account.count(leading).await, (1, false));

    // Map missions: defeating enemies is a fight, gathering is not.
    for (battle_id, mission_type, fights) in [(510_060, 0, 3), (160_050, 6, 3)] {
        let done: pb::FlagBattleStateUpdateRsp = account
            .run(
                CombatAndDungeon,
                cmd::FLAG_BATTLE_STATE_UPDATE_REQ,
                &format!("mission-{battle_id}"),
                &pb::FlagBattleStateUpdateReq {
                    battle_id,
                    mission_type,
                    battle_state: 1,
                },
            )
            .await;
        assert_eq!(done.status, OK, "{battle_id}");
        assert_eq!(account.count(together).await.0, fights, "{battle_id}");
    }

    // A dungeon counts for the team that went in, not for the team of the open world.
    let entered: pb::DungeonEnterRsp = account
        .run(
            CombatAndDungeon,
            cmd::DUNGEON_ENTER_REQ,
            "enter",
            &pb::DungeonEnterReq {
                dungeon_id: 100,
                char1: CHARACTER,
                char2: 401_003,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(entered.status, OK);
    let cleared: pb::DungeonFinishRsp = account
        .run(
            CombatAndDungeon,
            cmd::DUNGEON_FINISH_REQ,
            "finish",
            &pb::DungeonFinishReq {},
        )
        .await;
    assert_eq!(cleared.status, OK);
    assert_eq!(account.count(together).await.0, 4);
    assert_eq!(account.count(leading).await.0, 2);

    let listed: pb::GetCharacterAchievementListRsp = account
        .run(
            CharacterAndEquipment,
            cmd::GET_CHARACTER_ACHIEVEMENT_LIST_REQ,
            "list",
            &pb::GetCharacterAchievementListReq {
                character_id: CHARACTER,
            },
        )
        .await;
    let shown = |id: u32| {
        listed
            .character_achievement_lst
            .iter()
            .find(|row| row.achieve_id == id)
            .map(|row| row.count)
    };
    assert_eq!((shown(level_20), shown(together)), (Some(20), Some(4)));
    assert_eq!(listed.rewarded_id_lst, [level_20]);
    account.store.close().await;
}
