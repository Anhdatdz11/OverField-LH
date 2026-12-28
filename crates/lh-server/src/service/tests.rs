use super::{rpc::update_appearance, *};
mod anniversary;
mod batch2_3;
mod batch4_5;
mod batch6;
mod boot;
mod character_achievements;
mod cluster1_a01_a09;
mod cluster2_a10_a15;
mod gear_repair;
mod gift_bags_and_codes;
mod life_level_quests;
mod long_break_login;
mod native_sequence;
mod newcomer_chests;
mod newcomer_event;
mod newcomer_flow;
mod repeated_requests;
mod reward_and_progress_fixes;
mod rift_and_food;
mod star_tree_progress;
mod treasure_and_titles;
mod w3_3;
mod w3_4;
mod w3_5;
mod w4_1;
mod w4_1_1;
mod w4_2;
mod w4_3;
mod w4_5_1_battlepass;
mod w4_5_runtime_fixes;
mod w4_6_runtime_fixes;
mod w4_8_onboarding_and_gacha;
mod w4_multiplayer;
mod w6_1_fixes;
mod w6_2_fixes;
mod wiki_audit_rules;
use crate::fixture::synthetic_canonical;
use lh_application::canonical::{CanonicalImport, import_canonical};
use lh_domain::progress_fact::ProgressEvent;
use tokio::time::{Duration, timeout};

#[test]
fn session_rejects_illegal_stages_and_checks_fresh_control_counters() {
    let id = PlayerId(42);
    assert!(Stage::Connected.verify(0, 0).is_ok());
    assert!(Stage::Connected.login(2, 0, false).is_err());
    assert!(Stage::Connected.main_data(2, 0).is_err());
    assert!(Stage::Connected.active().is_err());
    let verified = Stage::Verified(id);
    assert!(verified.verify(0, 0).is_err());
    assert!(verified.main_data(2, 0).is_err());
    assert!(verified.login(2, 1, false).is_err());
    assert!(verified.login(1, 2, false).is_err());
    assert_eq!(verified.login(2, 0, false).unwrap(), id);
    assert_eq!(Stage::LoggedIn(id).main_data(2, 0).unwrap(), id);
    assert!(Stage::LoggedIn(id).active().is_err());
    assert!(Stage::Active(id).login(2, 0, false).is_err());
    assert!(Stage::Active(id).main_data(2, 0).is_err());
    assert_eq!(Stage::Active(id).active().unwrap(), id);
}

#[test]
fn status_maps_expected_domain_and_store_errors() {
    use pb::StatusCode::{
        BadReq, CfgNotFound, Fail, FurnitureNumLimit, IllegalLen, ItemNotEnough, PlayerNotFound,
        SysErr,
    };
    assert_eq!(status(Ok(())), OK);
    for (error, expected) in [
        (DomainError::SignLength.into(), IllegalLen),
        (DomainError::Placement.into(), BadReq),
        (DomainError::WorldLevelLocked.into(), BadReq),
        (DomainError::WorldEligibilityUnverified.into(), Fail),
        (StoreError::InsufficientFurniture.into(), ItemNotEnough),
        (StoreError::PlacementConflict.into(), BadReq),
        (StoreError::FurnitureLimit.into(), FurnitureNumLimit),
        (StoreError::MissingPlayer.into(), PlayerNotFound),
        (StoreError::MissingConfig.into(), CfgNotFound),
        (StoreError::IdempotencyConflict.into(), SysErr),
    ] {
        assert_eq!(status(Err::<(), _>(error)), expected as i32);
    }
}

async fn setup() -> (tempfile::TempDir, SqliteStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 4)
        .await
        .unwrap();
    let mut save: serde_json::Value =
        serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
    save["profile"]["birthday_redacted"] = false.into();
    save["profile"]["birthday"] = serde_json::json!({"value":"02-29"});
    save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"item_id":100000033,"bag_tab":1,"count":0}));
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    stackables.extend(
        [11, 12]
            .into_iter()
            .map(|id| serde_json::json!({"item_id":id,"bag_tab":1,"count":1})),
    );
    let equipment = save["equipment_and_loadouts"]["instanced_gear"]
        .as_array_mut()
        .unwrap();
    equipment.extend((13..=20).map(
        |id| serde_json::json!({"instance_id":id,"gear_category":"weapon","config_id":800+id}),
    ));
    let from_json = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &from_json,
        &"a".repeat(64),
        "synthetic",
        "2026-12-08T00:00:00Z",
    )
    .await
    .unwrap();
    (dir, store)
}

fn appearance() -> pb::CharacterAppearance {
    pb::CharacterAppearance {
        badge: 11,
        umbrella_id: 12,
        insect_net_instance_id: 13,
        logging_axe_instance_id: 14,
        water_bottle_instance_id: 15,
        mining_hammer_instance_id: 16,
        collection_gloves_instance_id: 17,
        fishing_rod_instance_id: 18,
        vehicle_instance_id: 19,
        shovel_instance_id: 20,
    }
}

#[tokio::test]
async fn appearance_deltas_validate_ownership_preserve_zeros_and_survive_reopen() {
    let (dir, store) = setup().await;
    let catalog = verified_catalog(dir.path(), &[100_000_032]);
    let player = PlayerId(42);
    let delta = pb::CharacterAppearance {
        badge: 11,
        ..Default::default()
    };
    let (response, changed) = update_appearance(
        &store,
        &catalog.0,
        player,
        pb::UpdateCharacterAppearanceReq {
            char_id: 101,
            appearance: Some(delta),
        },
    )
    .await;
    assert_eq!(
        response,
        pb::UpdateCharacterAppearanceRsp {
            status: OK,
            char_id: 101,
            appearance: Some(delta)
        }
    );
    assert_eq!(changed, [ProgressEvent::CaptainLookChanged]);
    let snap = store.snapshot(player).await.unwrap();
    assert_eq!(
        snap.characters[0]
            .appearance
            .as_ref()
            .unwrap()
            .shovel_instance_id,
        900
    );
    assert_eq!(snap.characters[0].appearance.as_ref().unwrap().badge, 11);
    let invalid = pb::UpdateCharacterAppearanceReq {
        char_id: 101,
        appearance: Some(pb::CharacterAppearance {
            umbrella_id: 12,
            water_bottle_instance_id: 13,
            ..Default::default()
        }),
    };
    assert_eq!(
        update_appearance(&store, &catalog.0, player, invalid)
            .await
            .0
            .status,
        pb::StatusCode::BadReq as i32
    );
    assert_eq!(
        store.snapshot(player).await.unwrap().characters[0]
            .appearance
            .as_ref()
            .unwrap()
            .umbrella_id,
        0
    );
    let multi = pb::CharacterAppearance {
        umbrella_id: 12,
        insect_net_instance_id: 13,
        ..Default::default()
    };
    let (response, changed) = update_appearance(
        &store,
        &catalog.0,
        player,
        pb::UpdateCharacterAppearanceReq {
            char_id: 101,
            appearance: Some(multi),
        },
    )
    .await;
    assert_eq!(response.appearance, Some(multi));
    assert_eq!(changed, [ProgressEvent::UmbrellaChanged]);
    let zeros = pb::CharacterAppearance::default();
    assert_eq!(
        update_appearance(
            &store,
            &catalog.0,
            player,
            pb::UpdateCharacterAppearanceReq {
                char_id: 101,
                appearance: Some(zeros)
            }
        )
        .await
        .0
        .appearance,
        Some(zeros)
    );
    let (rejected, changed) = update_appearance(
        &store,
        &catalog.0,
        player,
        pb::UpdateCharacterAppearanceReq {
            char_id: 999,
            appearance: Some(appearance()),
        },
    )
    .await;
    assert_eq!(rejected.status, pb::StatusCode::CfgNotFound as i32);
    assert!(rejected.appearance.is_none() && changed.is_empty());
    store.close().await;
    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 1)
        .await
        .unwrap();
    let state = reopened
        .snapshot(player)
        .await
        .unwrap()
        .characters
        .remove(0)
        .appearance
        .unwrap();
    assert_eq!(
        (
            state.badge,
            state.umbrella_id,
            state.insect_net_instance_id,
            state.shovel_instance_id
        ),
        (11, 12, 13, 900)
    );
    reopened.close().await;
}

struct Client {
    socket: tokio_util::codec::Framed<TcpStream, lh_net::FrameCodec>,
    counters: fixture::RequestCounters,
    response_sequence: u32,
    posters: Vec<pb::PosterInstance>,
    pet_limit: u32,
}

impl Client {
    async fn next(&mut self) -> Frame {
        let frame = timeout(Duration::from_secs(5), self.socket.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        self.response_sequence += 1;
        assert_eq!(frame.head.seq_id, self.response_sequence);
        assert_eq!(frame.head.total_pack_count, 0);
        assert!(
            frame.body.len() <= lh_net::BODY_CAP && frame.head.body_len <= lh_net::BODY_CAP as u32
        );
        frame
    }

    async fn pack_notice(&mut self) -> pb::PackNotice {
        let frame = self.next().await;
        assert_eq!(frame.msg_id(), cmd::PACK_NOTICE);
        frame.decode_message().unwrap()
    }

    async fn boot_notices(&mut self) -> (Vec<pb::PackNotice>, pb::SceneData) {
        let mut frame = self.next().await;
        let mut packs = Vec::new();
        while frame.msg_id() == cmd::PACK_NOTICE {
            let pack: pb::PackNotice = frame.decode_message().unwrap();
            assert_eq!(
                (
                    pack.status,
                    pack.temp_pack_max_size,
                    pack.is_clear_temp_pack
                ),
                (OK, 0, false)
            );
            assert!(pack.encoded_len() <= 32_768);
            assert!(
                pack.items
                    .iter()
                    .filter_map(|item| item.main_item.as_ref())
                    .all(|item| item.item_tag != pb::EBagItemTag::Poster as i32),
                "posters in a PackNotice freeze the client"
            );
            packs.push(pack);
            frame = self.next().await;
        }
        self.posters.clear();
        while frame.msg_id() == cmd::GET_POSTER_RSP {
            let page: pb::GetPosterRsp = frame.decode_message().unwrap();
            assert_eq!(page.status, OK);
            assert!(page.encoded_len() <= 32_768);
            self.posters.extend(page.posters);
            assert_eq!(page.end_index as usize, self.posters.len());
            assert!(page.end_index <= page.total_num);
            frame = self.next().await;
            if frame.msg_id() != cmd::GET_POSTER_RSP {
                assert_eq!(page.end_index, page.total_num);
            }
        }
        assert!(!packs.is_empty());
        assert_eq!(frame.msg_id(), cmd::SCENE_DATA_NOTICE);
        let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
        assert_eq!(notice.status, OK);
        let scene = notice.data.unwrap();
        if !scene.players.is_empty() {
            let sync = self.next().await;
            assert_eq!(sync.msg_id(), cmd::SERVER_SCENE_SYNC_DATA_NOTICE);
            let sync: pb::ServerSceneSyncDataNotice = sync.decode_message().unwrap();
            assert_eq!(sync.status, OK);
            assert_eq!(sync.data[0].player_id, scene.players[0].player_id);
        }
        if scene.scene_id == lh_domain::GardenChannel::SCENE.0 {
            let weather = self.next().await;
            assert_eq!(weather.msg_id(), cmd::SCENE_WEATHER_CHANGE_NOTICE);
        }
        let pets = self.next().await;
        assert_eq!(pets.msg_id(), cmd::PET_WAREHOUSE_LIMIT_NOTICE);
        let pets: pb::PetWarehouseLimitNotice = pets.decode_message().unwrap();
        assert_eq!(pets.status, OK);
        self.pet_limit = pets.warehouse_limit;
        (packs, scene)
    }

    /// Collects every notice the server had queued for this client. The ping is answered only
    /// after earlier work on this connection, so a busy machine cannot end the wait early. The
    /// short idle wait afterwards catches scene broadcasts, which are delivered after the ping.
    async fn drain(&mut self) -> Vec<Frame> {
        let (packet, seq) = self.counters.next(cmd::PLAYER_PING_REQ);
        self.socket
            .send(Frame::message(
                cmd::PLAYER_PING_REQ,
                packet,
                seq,
                &pb::PlayerPingReq::default(),
            ))
            .await
            .unwrap();
        let mut frames = Vec::new();
        loop {
            let frame = self.next().await;
            if frame.msg_id() == cmd::PLAYER_PING_RSP {
                break;
            }
            frames.push(frame);
        }
        while let Ok(Some(Ok(frame))) = timeout(Duration::from_millis(80), self.socket.next()).await
        {
            self.response_sequence += 1;
            assert_eq!(frame.head.seq_id, self.response_sequence);
            frames.push(frame);
        }
        frames
    }

    async fn rpc<R: Message + Default>(&mut self, req: MsgId, rsp: MsgId, body: impl Message) -> R {
        let (packet, cs_seq_id) = self.counters.next(req);
        self.socket
            .send(Frame::message(req, packet, cs_seq_id, &body))
            .await
            .unwrap();
        loop {
            let reply = self.next().await;
            if reply.msg_id() == cmd::MODULE_CLOSE_NOTICE {
                let notice: pb::ModuleCloseNotice = reply.decode_message().unwrap();
                assert!(notice.data.iter().all(|d| !d.event_id.is_empty()));
                continue;
            }
            if reply.head.packet_id == 0
                && matches!(
                    reply.msg_id(),
                    cmd::BLESS_TREE_NOTICE
                        | cmd::SCENE_WEATHER_CHANGE_NOTICE
                        | cmd::ACTIVITY_TURNTABLE_DATA_NOTICE
                        | cmd::ACTIVITY_GIFT_DATA_NOTICE
                        | cmd::GM_RECOMMEND_CHANNEL_NOTICE
                )
            {
                continue;
            }
            assert_eq!(
                (reply.msg_id(), reply.head.packet_id, reply.head.seq_id),
                (rsp, packet, self.response_sequence)
            );
            return reply.decode_message().unwrap();
        }
    }
}

fn assert_pack_balance(notice: &pb::PackNotice, item_id: u32, expected: i64) {
    let balances: Vec<_> = notice
        .items
        .iter()
        .filter_map(|detail| match detail.main_item.as_ref()?.item.as_ref()? {
            pb::item_info::Item::BaseItem(stack) if stack.item_id == item_id => Some(stack.num),
            _ => None,
        })
        .collect();
    assert_eq!(balances, [expected], "item {item_id}");
}

async fn seed_visitor(store: &SqliteStore, catalog: &VerifiedCatalog) -> Credential {
    use lh_application::{
        handlers::garden_and_housing::GardenRepository,
        ports::{Repository, UnitOfWork},
    };
    lh_application::canonical::seed_profile(
        store,
        &catalog.0,
        &mut fixture::FixtureRandom(5),
        ProvisionPlayer {
            account_type: 0,
            sdk_uid: "visitor".into(),
            player: PlayerId(91),
            name: "Visitor".into(),
            tier: UidTier::Standard,
            world_level: 0.try_into().unwrap(),
            scene: GardenChannel::SCENE,
            utc: store.utc_now().await.unwrap(),
        },
    )
    .await
    .unwrap();
    let mut tx = store.begin().await.unwrap();
    tx.set_garden_access(PlayerId(42), true, "", 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    Credential::new(0, "visitor".into(), "test-visitor").unwrap()
}

async fn visit_owner(address: std::net::SocketAddr) -> Client {
    let mut peer = w4_multiplayer::join_local(address, "visitor").await;
    let joined: pb::ChangeSceneChannelRsp = peer
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                target_player_label: 8150155,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(joined.status, OK);
    let scene: pb::SceneDataNotice = peer.next().await.decode_message().unwrap();
    let players = scene.data.unwrap().players;
    assert!(players.iter().any(|p| p.player_id == 42));
    assert!(players.iter().any(|p| p.player_id == 91));
    assert_eq!(
        peer.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    assert_eq!(peer.next().await.msg_id(), cmd::SCENE_WEATHER_CHANGE_NOTICE);
    peer
}

#[tokio::test]
async fn loopback_boot_mutations_and_appearance_echo_use_sqlite() {
    let (dir, store) = setup().await;
    let catalog = verified_catalog(dir.path(), &[100_000_032, 100_000_033]);
    let visitor = seed_visitor(&store, &catalog).await;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    local_accounts: vec![visitor],
                    credential: Some(
                        Credential::new(0, "canonical-42".into(), "synthetic-fixture-token")
                            .unwrap(),
                    ),
                    catalog: Some(catalog),
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
    };
    let wrong: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: "another-account".into(),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(wrong.status, pb::StatusCode::InvalidToken as i32);
    let verify: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: "canonical-42".into(),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        (verify.status, verify.user_id, verify.is_server_open),
        (OK, 42, true)
    );
    let login: pb::PlayerLoginRsp = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    assert_eq!(
        (login.status, login.scene_id, login.channel_id),
        (OK, 9999, 8150155)
    );
    assert!(login.server_time_ms > 0);
    assert_eq!((login.server_time_zone, login.tags), (28_800, 0));
    let data: pb::PlayerMainDataRsp = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    assert_eq!((data.status, data.player_id, data.world_level), (OK, 42, 4));
    assert_eq!(data.unlock_functions, vec![100_000_032]);
    assert_eq!((data.player_time_offset, data.channel_label), (0, 8150155));
    assert!(data.team.is_some() && data.questionnaire_info.is_some());
    assert_eq!(data.birthday, "02-29");
    let (packs, scene) = client.boot_notices().await;
    assert!(
        packs
            .iter()
            .flat_map(|notice| &notice.items)
            .all(|entry| entry.main_item.as_ref().unwrap().item_id != 100_000_033)
    );
    assert_eq!(
        (scene.scene_id, scene.channel_id, scene.channel_label),
        (9999, 8150155, 8150155)
    );
    assert!(scene.scene_garden_data.is_some());
    assert!(
        scene.players[0]
            .team
            .as_ref()
            .unwrap()
            .char1
            .as_ref()
            .unwrap()
            .outfit_preset
            .as_ref()
            .unwrap()
            .hide_info
            .is_some()
    );
    assert_eq!(data.characters[0].outfit_presets.len(), 3);
    assert!(
        data.characters[0]
            .outfit_presets
            .iter()
            .all(|p| p.outfit_hide_info.is_some())
    );
    let ping: pb::PlayerPingRsp = client
        .rpc(
            cmd::PLAYER_PING_REQ,
            cmd::PLAYER_PING_RSP,
            pb::PlayerPingReq {
                client_time_ms: 91234,
            },
        )
        .await;
    assert_eq!((ping.status, ping.client_time_ms), (OK, 91234));
    assert!(ping.server_time_ms >= login.server_time_ms);
    let unlocked: pb::UnlockWorldLevelRsp = client
        .rpc(
            cmd::UNLOCK_WORLD_LEVEL_REQ,
            cmd::UNLOCK_WORLD_LEVEL_RSP,
            pb::UnlockWorldLevelReq { world_level: 5 },
        )
        .await;
    assert_eq!(unlocked.status, pb::StatusCode::Fail as i32);
    let changed: pb::ChangeWorldLevelRsp = client
        .rpc(
            cmd::CHANGE_WORLD_LEVEL_REQ,
            cmd::CHANGE_WORLD_LEVEL_RSP,
            pb::ChangeWorldLevelReq { world_level: 3 },
        )
        .await;
    assert_eq!((changed.status, changed.world_level), (OK, 3));
    let switched: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                target_player_label: 8150155,
                fg_info: vec![10, 20, 30],
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        (switched.status, switched.channel_label, switched.channel_id),
        (OK, 8150155, 8150155)
    );
    let switched_notice = client.next().await;
    assert_eq!(switched_notice.msg_id(), cmd::SCENE_DATA_NOTICE);
    let switched_notice: pb::SceneDataNotice = switched_notice.decode_message().unwrap();
    assert_eq!(switched_notice.status, OK);
    assert!(switched_notice.data.unwrap().scene_garden_data.is_some());
    let spawn = client.next().await;
    assert_eq!(spawn.msg_id(), cmd::SERVER_SCENE_SYNC_DATA_NOTICE);
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SCENE_WEATHER_CHANGE_NOTICE
    );
    let mut peer = visit_owner(address).await;
    assert_eq!(
        client.next().await.msg_id(),
        cmd::SERVER_SCENE_SYNC_DATA_NOTICE
    );
    let synced: pb::PlayerSceneRecordRsp = client
        .rpc(
            cmd::PLAYER_SCENE_RECORD_REQ,
            cmd::PLAYER_SCENE_RECORD_RSP,
            pb::PlayerSceneRecordReq {
                data: Some(pb::PlayerRecorderData::default()),
            },
        )
        .await;
    assert_eq!(synced.status, OK);
    let peer_movement = peer.next().await;
    assert_eq!(peer_movement.msg_id(), cmd::PLAYER_SCENE_SYNC_DATA_NOTICE);
    let movement: pb::PlayerSceneSyncDataNotice = peer_movement.decode_message().unwrap();
    assert_eq!(movement.data[0].player_id, 42);
    let renamed: pb::ChangeNickNameRsp = client
        .rpc(
            cmd::CHANGE_NICK_NAME_REQ,
            cmd::CHANGE_NICK_NAME_RSP,
            pb::ChangeNickNameReq {
                nick_name: "Synthetic nickname".into(),
                birthday: String::new(),
            },
        )
        .await;
    assert_eq!(
        (renamed.status, renamed.nick_name.as_str()),
        (OK, "Synthetic nickname")
    );
    assert_eq!(store.player(PlayerId(42)).await.unwrap().birthday, "02-29");
    let invalid_date: pb::ChangeNickNameRsp = client
        .rpc(
            cmd::CHANGE_NICK_NAME_REQ,
            cmd::CHANGE_NICK_NAME_RSP,
            pb::ChangeNickNameReq {
                nick_name: "Invalid".into(),
                birthday: "2026-02-29".into(),
            },
        )
        .await;
    assert_eq!(invalid_date.status, pb::StatusCode::IllegalChar as i32);
    let with_date: pb::ChangeNickNameRsp = client
        .rpc(
            cmd::CHANGE_NICK_NAME_REQ,
            cmd::CHANGE_NICK_NAME_RSP,
            pb::ChangeNickNameReq {
                nick_name: "Synthetic nickname".into(),
                birthday: "2000-02-29".into(),
            },
        )
        .await;
    assert_eq!(with_date.status, OK);
    for (hide_type, expected) in [(1, 1), (2, 3), (4, 7), (2, 5)] {
        let hidden: pb::ChangeHideTypeRsp = client
            .rpc(
                cmd::CHANGE_HIDE_TYPE_REQ,
                cmd::CHANGE_HIDE_TYPE_RSP,
                pb::ChangeHideTypeReq { hide_type },
            )
            .await;
        assert_eq!((hidden.status, hidden.hide_value), (OK, expected));
    }
    let sign: pb::ChangeSignRsp = client
        .rpc(
            cmd::CHANGE_SIGN_REQ,
            cmd::CHANGE_SIGN_RSP,
            pb::ChangeSignReq {
                sign: "synthetic sign".into(),
            },
        )
        .await;
    assert_eq!(sign.status, OK);
    let head: pb::ChangeHeadRsp = client
        .rpc(
            cmd::CHANGE_HEAD_REQ,
            cmd::CHANGE_HEAD_RSP,
            pb::ChangeHeadReq { head: 500 },
        )
        .await;
    assert_eq!((head.status, head.head), (OK, 500));
    let background: pb::ChangePhoneBackgroundRsp = client
        .rpc(
            cmd::CHANGE_PHONE_BACKGROUND_REQ,
            cmd::CHANGE_PHONE_BACKGROUND_RSP,
            pb::ChangePhoneBackgroundReq {
                phone_background: 501,
            },
        )
        .await;
    assert_eq!((background.status, background.phone_background), (OK, 501));
    let case: pb::ChangePhoneCaseRsp = client
        .rpc(
            cmd::CHANGE_PHONE_CASE_REQ,
            cmd::CHANGE_PHONE_CASE_RSP,
            pb::ChangePhoneCaseReq { phone_case: 502 },
        )
        .await;
    assert_eq!((case.status, case.phone_case), (OK, 502));
    let outfit: pb::OutfitPresetUpdateRsp = client
        .rpc(
            cmd::OUTFIT_PRESET_UPDATE_REQ,
            cmd::OUTFIT_PRESET_UPDATE_RSP,
            pb::OutfitPresetUpdateReq {
                char_id: 101,
                preset: Some(pb::OutfitPreset {
                    hat: 33,
                    ..Default::default()
                }),
            },
        )
        .await;
    let outfit = outfit.preset.unwrap();
    assert_eq!(outfit.hat, 33);
    assert_eq!(outfit.outfit_hide_info, Some(pb::OutfitHideInfo::default()));
    let switched_outfit: pb::OutfitPresetSwitchRsp = client
        .rpc(
            cmd::OUTFIT_PRESET_SWITCH_REQ,
            cmd::OUTFIT_PRESET_SWITCH_RSP,
            pb::OutfitPresetSwitchReq {
                char_id: 101,
                use_preset_index: 1,
            },
        )
        .await;
    assert_eq!(switched_outfit.status, OK);
    let hide = pb::OutfitHideInfo {
        hide_orn: true,
        hide_braid: true,
    };
    let hide_rsp: pb::OutfitHideSwitchRsp = client
        .rpc(
            cmd::OUTFIT_HIDE_SWITCH_REQ,
            cmd::OUTFIT_HIDE_SWITCH_RSP,
            pb::OutfitHideSwitchReq {
                char_id: 101,
                hide_info: Some(hide),
            },
        )
        .await;
    assert_eq!((hide_rsp.status, hide_rsp.hide_info), (OK, Some(hide)));
    let echo: pb::UpdateCharacterAppearanceRsp = client
        .rpc(
            cmd::UPDATE_CHARACTER_APPEARANCE_REQ,
            cmd::UPDATE_CHARACTER_APPEARANCE_RSP,
            pb::UpdateCharacterAppearanceReq {
                char_id: 101,
                appearance: Some(appearance()),
            },
        )
        .await;
    assert_eq!(
        echo,
        pb::UpdateCharacterAppearanceRsp {
            status: OK,
            char_id: 101,
            appearance: Some(appearance())
        }
    );
    let notice = peer.next().await;
    assert_eq!(notice.msg_id(), cmd::CHARACTER_APPEARANCE_UPDATE_NOTICE);
    assert_eq!(notice.head.packet_id, 0);
    assert_eq!(
        notice
            .decode_message::<pb::CharacterAppearanceUpdateNotice>()
            .unwrap(),
        pb::CharacterAppearanceUpdateNotice {
            status: OK,
            appearance: Some(appearance())
        }
    );
    let garden: pb::GetGardenInfoRsp = client
        .rpc(
            cmd::GET_GARDEN_INFO_REQ,
            cmd::GET_GARDEN_INFO_RSP,
            pb::GetGardenInfoReq {},
        )
        .await;
    assert_eq!(garden.garden_info.unwrap().furniture_num, 1);
    let placed: pb::PlaceFurnitureRsp = client
        .rpc(
            cmd::PLACE_FURNITURE_REQ,
            cmd::PLACE_FURNITURE_RSP,
            pb::PlaceFurnitureReq {
                furniture_item_id: 31000,
                furniture_id: 4,
                pos: Some(pb::Vector3 {
                    x: 125,
                    y: -40,
                    z: 620,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await;
    let details = placed.furniture_details_info.unwrap();
    assert_eq!(
        (details.furniture_id, details.furniture_item_id),
        (4, 31000)
    );
    assert!(details.pos.is_some() && details.rotation.is_some());
    let saved = store.garden(PlayerId(42)).await.unwrap().unwrap();
    let placement = saved
        .furniture
        .iter()
        .find(|entry| entry.id().0 == 4)
        .unwrap();
    assert_eq!(placement.position(), [1.25, -0.4, 6.2]);
    let changed = client.next().await;
    assert_eq!(changed.msg_id(), cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE);
    assert_eq!(
        changed
            .decode_message::<pb::SceneGardenFurnitureUpdateNotice>()
            .unwrap()
            .furniture_info,
        placed.furniture_details_info
    );
    let removed: pb::TakeOutFurnitureRsp = client
        .rpc(
            cmd::TAKE_OUT_FURNITURE_REQ,
            cmd::TAKE_OUT_FURNITURE_RSP,
            pb::TakeOutFurnitureReq {
                furniture_id: 4,
                is_put_in_package: true,
            },
        )
        .await;
    assert_eq!((removed.status, removed.furniture_id), (OK, 4));
    let removed_notice = client.next().await;
    assert_eq!(
        removed_notice.msg_id(),
        cmd::SCENE_GARDEN_FURNITURE_REMOVE_NOTICE
    );
    assert_eq!(
        removed_notice
            .decode_message::<pb::SceneGardenFurnitureRemoveNotice>()
            .unwrap()
            .status,
        OK
    );
    let stock = client.next().await;
    assert_eq!(stock.msg_id(), cmd::FURNITURE_ITEM_CHANGE_NOTICE);
    assert_eq!(
        stock
            .decode_message::<pb::FurnitureItemChangeNotice>()
            .unwrap()
            .furniture_item_info,
        Some(pb::BaseItem {
            item_id: 31_000,
            num: 1
        })
    );
    let snapshot = store.snapshot(PlayerId(42)).await.unwrap();
    let p = snapshot.player;
    assert_eq!(
        (
            p.world.current.get(),
            p.head_id,
            p.phone_background_id,
            p.phone_case_id
        ),
        (4, 500, 501, 502)
    );
    assert_eq!(p.sign, "synthetic sign");
    assert_eq!((p.world.unlocked.get(), p.hide_value.bits()), (5, 5));
    assert_eq!(
        (p.name.as_str(), p.birthday.as_str()),
        ("Synthetic nickname", "2000-02-29")
    );
    assert_eq!(
        snapshot.characters[0].appearance,
        Some(m1::appearance_from_wire(appearance()))
    );
    assert_eq!(snapshot.characters[0].outfits[0].hat, 33);
    assert_eq!(snapshot.characters[0].in_use_outfit_preset_idx, 1);
    assert!(snapshot.characters[0].outfits[1].visibility.hide_braid);
    assert_eq!(snapshot.garden.unwrap().furniture.len(), 1);
    assert_eq!(
        store
            .inventory(PlayerId(42))
            .await
            .unwrap()
            .stackables
            .iter()
            .find(|item| item.item_id == 31000)
            .unwrap()
            .count,
        99, // 100 owned, one of them placed
    );
    drop(client);
    drop(peer);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}

fn credential() -> Credential {
    Credential::new(0, "canonical-42".into(), "synthetic-fixture-token").unwrap()
}

fn verified_catalog(root: &std::path::Path, unlocks: &[u32]) -> VerifiedCatalog {
    let path = root.join("catalog");
    let pin = fixture::write_catalog_with_unlocks(&path, unlocks).unwrap();
    VerifiedCatalog(Catalog::load(&path, &pin, "m0_synthetic").unwrap())
}

async fn boot_client(
    address: std::net::SocketAddr,
) -> (
    Client,
    pb::PlayerLoginRsp,
    pb::PlayerMainDataRsp,
    Vec<pb::PackNotice>,
    pb::SceneData,
) {
    let mut client = Client {
        socket: framed(TcpStream::connect(address).await.unwrap()).unwrap(),
        counters: fixture::RequestCounters::default(),
        response_sequence: 0,
        posters: Vec::new(),
        pet_limit: 0,
    };
    let verified: pb::VerifyLoginTokenRsp = client
        .rpc(
            cmd::VERIFY_LOGIN_TOKEN_REQ,
            cmd::VERIFY_LOGIN_TOKEN_RSP,
            pb::VerifyLoginTokenReq {
                sdk_uid: "canonical-42".into(),
                login_token: "synthetic-fixture-token".into(),
                ..Default::default()
            },
        )
        .await;
    assert_eq!(
        (verified.status, verified.user_id, verified.is_server_open),
        (OK, 42, true)
    );
    let login = client
        .rpc(
            cmd::PLAYER_LOGIN_REQ,
            cmd::PLAYER_LOGIN_RSP,
            pb::PlayerLoginReq::default(),
        )
        .await;
    let data = client
        .rpc(
            cmd::PLAYER_MAIN_DATA_REQ,
            cmd::PLAYER_MAIN_DATA_RSP,
            pb::PlayerMainDataReq {},
        )
        .await;
    let (packs, scene) = client.boot_notices().await;
    (client, login, data, packs, scene)
}

#[tokio::test]
async fn owner_scale_inventory_preserves_every_identity_and_replays_illustrations() {
    use crate::m1::pack_measurement::UNLOCK_IDS;
    use pb::item_info::Item;
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("owner-scale.sqlite3"), 4)
        .await
        .unwrap();
    let catalog = verified_catalog(dir.path(), &UNLOCK_IDS);
    let mut save: serde_json::Value =
        serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
    save["profile"]["tags"] = serde_json::json!({"value":4});
    let gear = save["equipment_and_loadouts"]["instanced_gear"]
        .as_array_mut()
        .unwrap();
    gear.extend((10_000..13_349).map(|instance| serde_json::json!({
        "instance_id": instance, "gear_category": "poster", "config_id": 54_000_000 + instance % 192, "rank": 4
    })));
    let stackables = save["inventory_and_currencies"]["stackable_items"]
        .as_array_mut()
        .unwrap();
    let owned: Vec<_> = UNLOCK_IDS.iter().copied().step_by(2).collect();
    stackables.push(serde_json::json!({"item_id":124,"bag_tab":1,"count":73}));
    stackables.push(serde_json::json!({"item_id":101000004,"bag_tab":1,"count":5}));
    stackables.extend(
        owned
            .iter()
            .enumerate()
            .map(|(i, &id)| serde_json::json!({"item_id": id, "bag_tab":1, "count":i+1})),
    );
    let rows = CanonicalImport::parse(&serde_json::to_vec(&save).unwrap()).unwrap();
    import_canonical(
        &store,
        &rows,
        catalog.0.manifest_sha256(),
        "synthetic",
        "2026-12-08T00:00:00Z",
    )
    .await
    .unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    ..Mode::default()
                },
                shutdown,
            )
            .await
        }
    });
    let (mut client, login, data, packs, _) = boot_client(address).await;
    assert_eq!(login.tags, 4);
    let expected_unlocks: BTreeSet<_> = owned.iter().copied().chain([100_000_032]).collect();
    assert_eq!(
        data.unlock_functions,
        expected_unlocks.into_iter().collect::<Vec<_>>()
    );
    assert_eq!(
        client.posters,
        (10_000..13_349)
            .map(|id| pb::PosterInstance {
                poster_id: 54_000_000 + id % 192,
                instance_id: id,
                star: 4,
                wearer_id: 0,
            })
            .collect::<Vec<_>>()
    );
    let first = &packs[0].items;
    assert_eq!(
        first
            .iter()
            .take(owned.len() + 1)
            .map(|entry| entry.main_item.as_ref().unwrap().item_id)
            .collect::<Vec<_>>(),
        std::iter::once(124)
            .chain(owned.iter().copied())
            .collect::<Vec<_>>()
    );
    let received: Vec<_> = packs
        .into_iter()
        .flat_map(|pack| pack.items)
        .map(|item| {
            let item = item.main_item.unwrap();
            (item.item_id, item.item_tag, item.item.unwrap())
        })
        .collect();
    let base = |id, tag, n| {
        (
            id,
            tag,
            Item::BaseItem(pb::BaseItem {
                item_id: id,
                num: n,
            }),
        )
    };
    let mut expected = vec![base(124, 9, 73)];
    expected.extend(
        owned
            .iter()
            .enumerate()
            .map(|(i, &id)| base(id, 22, i as i64 + 1)),
    );
    expected.push(base(31_000, 34, 100));
    expected.push(base(101_000_004, 9, 5));
    expected.push((
        678,
        2,
        Item::Weapon(pb::WeaponInstance {
            weapon_id: 678,
            instance_id: 1001,
            wearer_id: 101,
            level: 15,
            star: 2,
            is_lock: true,
            attack: 111,
            ..Default::default()
        }),
    ));
    expected.push((
        679,
        3,
        Item::Armor(pb::ArmorInstance {
            armor_id: 679,
            instance_id: 1002,
            wearer_id: 101,
            level: 15,
            is_lock: true,
            ..Default::default()
        }),
    ));
    expected.push((
        12,
        pb::EBagItemTag::Fashion as i32,
        Item::Outfit(pb::Outfit {
            outfit_id: 12,
            dye_schemes: vec![pb::OutfitDyeScheme {
                scheme_index: 0,
                is_un_lock: true,
                colors: Vec::new(),
            }],
        }),
    ));
    assert_eq!(received.len(), expected.len());
    for (actual, expected) in received.iter().zip(&expected) {
        assert_eq!(actual, expected);
    }
    for _ in 0..3 {
        let response: pb::PosterIllustrationListRsp = client
            .rpc(
                cmd::POSTER_ILLUSTRATION_LIST_REQ,
                cmd::POSTER_ILLUSTRATION_LIST_RSP,
                pb::PosterIllustrationListReq {},
            )
            .await;
        assert_eq!(response.status, OK);
        assert_eq!(
            response.poster_illustrations,
            (54_000_000..54_000_192)
                .map(|poster_illustration_id| pb::PosterIllustration {
                    poster_illustration_id,
                    status: pb::RewardStatus::Reward as i32
                })
                .collect::<Vec<_>>()
        );
    }
    shutdown.cancel();
    task.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
async fn control_shutdown_stops_intake_drains_a_blocked_write_and_checkpoints() {
    use lh_application::ports::{Repository, UnitOfWork};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (dir, store) = setup().await;
    let catalog = verified_catalog(dir.path(), &[100_000_032]);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let control = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let control_address = control.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let (starts, mut started) = tokio::sync::mpsc::unbounded_channel();
    let task = tokio::spawn({
        let (store, shutdown) = (store.shared(), shutdown.clone());
        async move {
            crate::runtime::run_local_with_control_policy(
                listener,
                Some(control),
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    started_requests: Some(starts),
                    ..Mode::default()
                },
                shutdown,
                crate::control::ControlAuthPolicy::Token("shutdown-test-token".to_owned()),
            )
            .await
        }
    });
    async fn control_request(address: std::net::SocketAddr, request: &[u8]) -> String {
        let mut socket = TcpStream::connect(address).await.unwrap();
        socket.write_all(request).await.unwrap();
        let mut response = String::new();
        timeout(Duration::from_secs(4), socket.read_to_string(&mut response))
            .await
            .unwrap()
            .unwrap();
        response
    }
    assert!(
        control_request(
            control_address,
            b"GET /health HTTP/1.1\r\nHost: localhost\r\n\r\n"
        )
        .await
        .contains("200 OK")
    );
    assert!(control_request(control_address, b"POST /shutdown HTTP/1.1\r\nHost: localhost\r\nOrigin: https://example.invalid\r\n\r\n").await.contains("400 Bad Request"));
    assert!(!shutdown.is_cancelled());
    assert!(
        control_request(
            control_address,
            b"POST /shutdown HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n"
        )
        .await
        .contains("401 Unauthorized")
    );
    assert!(!shutdown.is_cancelled());
    let (mut client, _, _, _, _) = boot_client(address).await;
    let blocking = store.begin().await.unwrap();
    client
        .socket
        .send(Frame::message(
            cmd::CHANGE_SIGN_REQ,
            3,
            3,
            &pb::ChangeSignReq {
                sign: "committed while draining".into(),
            },
        ))
        .await
        .unwrap();
    timeout(Duration::from_secs(4), async {
        while started.recv().await.unwrap() != cmd::CHANGE_SIGN_REQ {}
    })
    .await
    .unwrap();
    let response = control_request(
        control_address,
        b"POST /shutdown HTTP/1.1\r\nHost: localhost\r\nX-LH-Control-Token: shutdown-test-token\r\nContent-Length: 0\r\n\r\n",
    )
    .await;
    assert!(response.contains("202 Accepted"));
    timeout(Duration::from_secs(4), shutdown.cancelled())
        .await
        .unwrap();
    assert!(!task.is_finished());
    timeout(Duration::from_secs(4), async {
        while TcpStream::connect(address).await.is_ok() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    client
        .socket
        .send(Frame::message(
            cmd::CHANGE_HEAD_REQ,
            4,
            4,
            &pb::ChangeHeadReq { head: 777 },
        ))
        .await
        .unwrap();
    blocking.commit().await.unwrap();
    let response = client.next().await;
    assert_eq!(response.msg_id(), cmd::CHANGE_SIGN_RSP);
    assert_eq!(
        response
            .decode_message::<pb::ChangeSignRsp>()
            .unwrap()
            .status,
        OK
    );
    drop(client);
    timeout(Duration::from_secs(6), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert!(!dir.path().join("synthetic.sqlite3-wal").exists());
    assert!(!dir.path().join("synthetic.sqlite3-shm").exists());
    let reopened = SqliteStore::open(&dir.path().join("synthetic.sqlite3"), 1)
        .await
        .unwrap();
    reopened.check_integrity().await.unwrap();
    let player = reopened.player(PlayerId(42)).await.unwrap();
    assert_eq!(player.sign, "committed while draining");
    assert_eq!(player.head_id, 0);
    reopened.close().await;
}
