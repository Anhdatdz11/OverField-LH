use super::*;
use lh_application::boot::{self, Query, ReadError, Reason, Reply, SUPPLY_TOKEN};
use serde_json::{Value, json};
use std::fs;

pub(super) fn projections(populated: bool) -> serde_json::Map<String, Value> {
    let list = |value| if populated { vec![value] } else { Vec::new() };
    let lives: serde_json::Map<String,Value> = (1..=6).map(|selector| (selector.to_string(),json!({
        "lifeBaseInfo":{"lifeType":selector,"proficiencyValue":selector*10,"level":selector},
        "lifeSkill":{"lifeType":selector,"lifeSkillInfo":list(json!({"skillId":selector,"lv":1,"startStudyTime":1000+selector}))},
        "lifeAchieve":{"lifeType":selector,"lifeAchieve":list(json!({"achieveId":88,"count":selector})),"rewardedLifeAchieveIdLst":[]}
    }))).collect();
    let group = json!({"currentGroupAchieveInfo":{"groupId":7001,"rewardedAchieveIdLst":list(json!(88)),
        "achieveLst":list(json!({"achieveId":88,"count":55})),
        "finishAchieveLst":list(json!({"achieveId":88,"finishTime":2000}))},"isReward":populated});
    let mail = json!({"mail_id":17,"model_id":0,"mail_state":0,"sender":"Synthetic",
        "send_time":1700000000,"content_type":0,"title":"Fixture","content":"Synthetic payload","overdueDay":7,
        "reward":[{"mainItem":{"itemId":124,"itemTag":9,"isNew":false,"tempPackIndex":0,
            "baseItem":{"itemId":124,"num":9}},"transformedItem":[],"extras":[],"packType":0,"extraQuality":0}],
        "items":[{"itemId":124,"num":9}],"is_questionnaire":false,"collect_status":false,"is_gem_duel":false});
    let dispatch = |id| json!({"exploreId":id,"times":2,"startTime":1700000000,"isQuickFinish":false,"collectItemId":[124],"collectReward":true});
    let rows = [
        ("ability_nodes", json!({"state":"known"})),
        (
            "life_professions",
            json!({"state":"known","professions":lives}),
        ),
        (
            "scene_process",
            json!({"state":"known","sceneProcessList":list(json!({"sceneId":9999,"process":317}))}),
        ),
        ("mails", json!({"state":"known","mails":list(mail)})),
        (
            "achievement_groups",
            json!({"state":"known","groups":{"7001":group}}),
        ),
        (
            "explore_dispatch",
            json!({"state":"known","explore":list(dispatch(61)),"activityExplore":list(dispatch(62))}),
        ),
        (
            "scene_collections",
            json!({"state":"known","collection_ids":list(json!(9_007_199_254_740_993_i64))}),
        ),
        (
            "collected_items",
            json!({"state":"known","itemIds":list(json!(124))}),
        ),
        (
            "manual_flags",
            json!({"state":"known","flags":if populated {json!([
            {"flagId":7,"status":0},{"flagId":8,"status":1,"dungeonTaskFinishNum":0},
            {"flagId":9,"status":1,"dungeonTaskFinishNum":27}
        ])} else {json!([])}}),
        ),
        (
            "supply_box",
            if populated {
                json!({"state":"known","box_state":"scheduled","nextRewardTime":1_900_000_000_i64})
            } else {
                json!({"state":"known","box_state":"disabled"})
            },
        ),
        (
            "ability_badges",
            json!({"state":"known","abilityBadgePages":list(json!({"page":1,"isReward":true,"activeBoxIds":[11]})),
            "abilityBadgeAchieves":list(json!({"achieveId":22,"count":4})),"abilityBadgeRewardAchieveIds":list(json!(22))}),
        ),
        (
            "treasure_illustration",
            json!({"state":"known","utensil_reward":list(json!(3)),"book_reward":list(json!(1)),
            "achieves":list(json!({"achieve_type":0,"treasure_achieve":[{"achieveId":55,"count":7}],
                "rewarded_treasure_achieve_id_lst":[55]})),"treasure_reward":list(json!(2)),"shovel_reward":list(json!(4))}),
        ),
    ];
    rows.into_iter()
        .map(|(key, body)| (format!("m1_boot_v1_2.{key}"), body))
        .collect()
}

pub(super) async fn seed(
    path: &std::path::Path,
    catalog: &VerifiedCatalog,
    values: serde_json::Map<String, Value>,
    populated: bool,
    unlocked: bool,
) -> SqliteStore {
    let store = SqliteStore::open(path, 4).await.unwrap();
    let mut save: Value = serde_json::from_slice(&synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
    save["boot_projections"] = Value::Object(values);
    if !populated {
        save["teams_and_abilities"]["ability_nodes"] = json!([]);
    }
    if unlocked {
        save["inventory_and_currencies"]["stackable_items"]
            .as_array_mut()
            .unwrap()
            .push(json!({"item_id":SUPPLY_TOKEN,"bag_tab":1,"count":1}));
    }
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
    store
}

#[tokio::test]
async fn complete_read_only_boot_replay_preserves_saved_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(dir.path(), &[100_000_032, SUPPLY_TOKEN]);
    let path = dir.path().join("synthetic.sqlite3");
    let mut rows = projections(true);
    rows.insert(
        Query::WorldAchievements.section().into(),
        json!({"state":"known","achieves":[{"achieveId":88,"count":2}]}),
    );
    rows.insert("m1_boot_v1_1.gacha".into(),json!({"state":"known","gachas":[{
        "gachaId":1,"gachaTimes":8,"hasFullPick":false,"isFree":false,"optionalUpItem":0,"optionalValue":0,"guarantee":0,"choose_pool_id":0
    }]}));
    let store = seed(&path, &catalog, rows, true, true).await;
    lh_application::handlers::gacha::reconcile_gacha(&store, &catalog.0, PlayerId(42))
        .await
        .unwrap();
    // The first login stores the star tree counts of an import. Every later one must write nothing.
    {
        use lh_application::ports::{Repository, UnitOfWork};
        let mut tx = store.begin().await.unwrap();
        lh_application::progress_engine::settle_world_progress_tx(
            &mut tx,
            &catalog.0,
            PlayerId(42),
            1,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }
    store.checkpoint_for_publication().await.unwrap();
    let original = fs::read(&path).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let task = tokio::spawn({
        let (store, stop) = (store.shared(), stop.clone());
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    ..Mode::default()
                },
                stop,
            )
            .await
        }
    });
    let (mut client, _, main, _, scene) = boot_client(address).await;
    assert_eq!(scene.scene_id, 9999);
    assert!(main.unlock_functions.contains(&SUPPLY_TOKEN));
    assert_eq!(
        main.characters[0].equipment_presets[0].armors[0],
        pb::ArmorInfo {
            equip_type: 3,
            armor_id: 1002
        }
    );
    macro_rules! rpc {
        ($req:ident,$r:ident,$reply:ident,$body:expr) => {{
            let reply: pb::$reply = client.rpc(cmd::$req, cmd::$r, $body).await;
            assert_eq!(reply.status, OK);
            reply
        }};
    }
    rpc!(
        PLAYER_PING_REQ,
        PLAYER_PING_RSP,
        PlayerPingRsp,
        pb::PlayerPingReq { client_time_ms: 12 }
    );
    rpc!(
        GET_GARDEN_INFO_REQ,
        GET_GARDEN_INFO_RSP,
        GetGardenInfoRsp,
        pb::GetGardenInfoReq {}
    );
    let g = rpc!(
        GACHA_LIST_REQ,
        GACHA_LIST_RSP,
        GachaListRsp,
        pb::GachaListReq {}
    );
    assert_eq!(g.gachas[0].gacha_times, 8);
    let w = rpc!(
        WISH_LIST_BY_FRIEND_ID_REQ,
        WISH_LIST_BY_FRIEND_ID_RSP,
        WishListByFriendIdRsp,
        pb::WishListByFriendIdReq { player_id: 42 }
    );
    assert_eq!(
        (w.player_id, w.week_send_count, w.wish_list.len()),
        (42, 0, 0)
    );
    for kind in [1, 2, 3] {
        let f = rpc!(
            FRIEND_REQ,
            FRIEND_RSP,
            FriendRsp,
            pb::FriendReq { r#type: kind }
        );
        assert!(f.info.is_empty());
    }
    assert!(
        rpc!(
            BOSS_RUSH_INFO_REQ,
            BOSS_RUSH_INFO_RSP,
            BossRushInfoRsp,
            pb::BossRushInfoReq { season_id: 0 }
        )
        .info
        .is_none()
    );
    let s = rpc!(
        SELF_INTERVAL_INIT_REQ,
        SELF_INTERVAL_INIT_RSP,
        SelfIntervalInitRsp,
        pb::SelfIntervalInitReq {}
    );
    assert_eq!((s.is_start, s.interval_id, s.interval), (false, 0, None));
    let f = rpc!(
        FRIEND_INTERVAL_INIT_REQ,
        FRIEND_INTERVAL_INIT_RSP,
        FriendIntervalInitRsp,
        pb::FriendIntervalInitReq {}
    );
    assert!(f.friend_infos.is_empty() && f.join_infos.is_empty());
    for _ in 0..3 {
        let p = rpc!(
            POSTER_ILLUSTRATION_LIST_REQ,
            POSTER_ILLUSTRATION_LIST_RSP,
            PosterIllustrationListRsp,
            pb::PosterIllustrationListReq {}
        );
        assert!(p.poster_illustrations.is_empty());
    }
    let levels = rpc!(
        WORLD_LEVEL_ACHIEVE_LIST_REQ,
        WORLD_LEVEL_ACHIEVE_LIST_RSP,
        WorldLevelAchieveListRsp,
        pb::WorldLevelAchieveListReq {}
    );
    assert_eq!(levels.unlock_world_levels, [0, 1, 2, 3, 4]);
    assert_eq!(
        levels.achieves,
        [pb::Achieve {
            achieve_id: 88,
            count: 2
        }]
    );
    let supply = rpc!(
        SUPPLY_BOX_INFO_REQ,
        SUPPLY_BOX_INFO_RSP,
        SupplyBoxInfoRsp,
        pb::SupplyBoxInfoReq {}
    );
    assert_eq!(supply.next_reward_time, 1_900_000_000);
    let badges = rpc!(
        ABILITY_BADGE_LIST_REQ,
        ABILITY_BADGE_LIST_RSP,
        AbilityBadgeListRsp,
        pb::AbilityBadgeListReq { scene_id: 0 }
    );
    assert_eq!(badges.ability_badge_pages[0].active_box_ids, [11]);
    assert_eq!(badges.ability_badge_reward_achieve_ids, [22]);
    let t = rpc!(
        TREASURE_ILLUSTRATION_INFO_REQ,
        TREASURE_ILLUSTRATION_INFO_RSP,
        TreasureIllustrationInfoRsp,
        pb::TreasureIllustrationInfoReq {}
    );
    assert_eq!(
        (
            t.book_reward,
            t.treasure_reward,
            t.utensil_reward,
            t.shovel_reward
        ),
        (vec![1], vec![2], vec![3], vec![4])
    );
    assert_eq!(t.achieves[0].treasure_achieve[0].count, 7);
    let a = rpc!(
        PLAYER_ABILITY_LIST_REQ,
        PLAYER_ABILITY_LIST_RSP,
        PlayerAbilityListRsp,
        pb::PlayerAbilityListReq {}
    );
    assert_eq!(
        a.ability_list,
        [pb::PlayerAbility {
            ability_id: 1,
            level: 2
        }]
    );
    for kind in [1, 2, 3, 4, 5, 6, 2] {
        let l = rpc!(
            GET_LIFE_INFO_REQ,
            GET_LIFE_INFO_RSP,
            GetLifeInfoRsp,
            pb::GetLifeInfoReq { life_type: kind }
        );
        let (base, skill, achieve) = (
            l.life_base_info.unwrap(),
            l.life_skill.unwrap(),
            l.life_achieve.unwrap(),
        );
        assert_eq!(
            (base.life_type, skill.life_type, achieve.life_type),
            (kind, kind, kind)
        );
        assert_eq!(base.proficiency_value, kind as u32 * 10);
        assert_eq!(
            skill.life_skill_info[0].start_study_time,
            1000 + i64::from(kind)
        );
    }
    let p = rpc!(
        SCENE_PROCESS_LIST_REQ,
        SCENE_PROCESS_LIST_RSP,
        SceneProcessListRsp,
        pb::SceneProcessListReq {}
    );
    assert_eq!(
        p.scene_process_list[0],
        pb::SceneProcess {
            scene_id: 9999,
            process: 317
        }
    );
    let m = rpc!(
        GET_MAILS_REQ,
        GET_MAILS_RSP,
        GetMailsRsp,
        pb::GetMailsReq {}
    );
    assert_eq!(m.mails[0].items[0].num, 9);
    let ach = rpc!(
        GET_ACHIEVE_ONE_GROUP_REQ,
        GET_ACHIEVE_ONE_GROUP_RSP,
        GetAchieveOneGroupRsp,
        pb::GetAchieveOneGroupReq { group_id: 7001 }
    );
    assert!(ach.is_reward);
    assert_eq!(
        ach.current_group_achieve_info.unwrap().finish_achieve_lst[0].finish_time,
        2000
    );
    let e = rpc!(
        EXPLORE_INIT_REQ,
        EXPLORE_INIT_RSP,
        ExploreInitRsp,
        pb::ExploreInitReq {}
    );
    assert_eq!(
        (e.explore[0].explore_id, e.activity_explore[0].explore_id),
        (61, 62)
    );
    let c = rpc!(
        GENERIC_GAME_B_REQ,
        GENERIC_GAME_B_RSP,
        GenericGameBRsp,
        pb::GenericGameBReq {
            generic_msg_id: 6,
            ..Default::default()
        }
    );
    assert_eq!(
        (
            c.generic_msg_id,
            c.params[0].param_type,
            c.params[0].int_value
        ),
        (6, 1, 9_007_199_254_740_993)
    );
    let i = rpc!(
        GET_COLLECT_ITEM_IDS_REQ,
        GET_COLLECT_ITEM_IDS_RSP,
        GetCollectItemIdsRsp,
        pb::GetCollectItemIdsReq {}
    );
    assert_eq!(i.item_ids, [124]);
    let m = rpc!(
        MANUAL_LIST_REQ,
        MANUAL_LIST_RSP,
        ManualListRsp,
        pb::ManualListReq {}
    );
    assert_eq!(
        m.flags
            .iter()
            .map(|f| f.dungeon_task_finish_num)
            .collect::<Vec<_>>(),
        [None, Some(0), Some(27)]
    );
    drop(client);
    stop.cancel();
    task.await.unwrap().unwrap();
    store.checkpoint_for_publication().await.unwrap();
    assert!(
        fs::read(path).unwrap() == original,
        "read-only boot changed the saved database"
    );
    store.close().await;
}

#[tokio::test]
async fn known_empty_profiles_are_distinct_from_missing_or_redacted_facets() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(dir.path(), &[SUPPLY_TOKEN]);
    let p = PlayerId(42);
    let rows = projections(false);
    let store = seed(
        &dir.path().join("known.sqlite3"),
        &catalog,
        rows.clone(),
        false,
        false,
    )
    .await;
    for query in boot::readiness_queries(&catalog.0, p) {
        boot::read(&store, &catalog.0, p, query).await.unwrap();
    }
    let supply = boot::read(&store, &catalog.0, p, Query::Supply)
        .await
        .unwrap();
    assert_eq!(supply.encode(), [8, 1]);
    if let Reply::GetLifeInfoRsp(life) = boot::read(&store, &catalog.0, p, Query::Life(5))
        .await
        .unwrap()
    {
        assert_eq!(life.life_base_info.unwrap().proficiency_value, 50);
        assert!(life.life_skill.unwrap().life_skill_info.is_empty());
        assert!(life.life_achieve.unwrap().life_achieve.is_empty());
    } else {
        panic!("wrong response");
    }
    for query in [
        Query::Life(7),
        Query::Badges(1),
        Query::Collections {
            selector: 5,
            empty_params: true,
        },
        Query::Collections {
            selector: 6,
            empty_params: false,
        },
        Query::Achievements(999),
        Query::Friends(0),
        Query::Friends(4),
    ] {
        assert!(
            matches!(boot::read(&store,&catalog.0,p,query).await,Err(ReadError::Gap(gap)) if matches!(gap.reason,Reason::UnsupportedSelector))
        );
    }
    store.close().await;

    let mut malformed = rows;
    malformed.remove(Query::Ability.section());
    malformed.insert(Query::Mail.section().into(), json!({"state":"redacted"}));
    malformed.insert(
        Query::Items.section().into(),
        json!({"state":"known","itemIds":[124,124]}),
    );
    malformed.insert(
        Query::Manual.section().into(),
        json!({"state":"known","flags":[{"flagId":7,"status":99}]}),
    );
    malformed[Query::Life(5).section()]["professions"]
        .as_object_mut()
        .unwrap()
        .remove("5");
    let store = seed(
        &dir.path().join("gaps.sqlite3"),
        &catalog,
        malformed,
        true,
        true,
    )
    .await;
    let cases = [
        (Query::Ability, "missing", "state"),
        (Query::Mail, "redacted", "state"),
        (Query::Life(5), "missing", "professions"),
        (Query::Items, "invalid", "itemIds"),
        (Query::Supply, "unrepresentable", "nextRewardTime"),
    ];
    for (query, reason, field) in cases {
        match boot::read(&store, &catalog.0, p, query).await {
            Err(ReadError::Gap(gap)) => {
                assert_eq!(
                    (gap.reason.to_string().as_str(), gap.field.as_str()),
                    (reason, field)
                );
            }
            _ => panic!("expected projection gap"),
        }
    }
    assert!(matches!(
        boot::read(&store, &catalog.0, p, Query::Manual).await,
        Err(ReadError::Gap(_))
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let task = tokio::spawn({
        let (store, stop) = (store.shared(), stop.clone());
        async move {
            run(
                listener,
                &store,
                Mode {
                    catalog: Some(catalog),
                    credential: Some(credential()),
                    ..Mode::default()
                },
                stop,
            )
            .await
        }
    });
    let (mut client, _, _, _, _) = boot_client(address).await;
    client
        .socket
        .send(Frame::message(
            cmd::SUPPLY_BOX_INFO_REQ,
            3,
            3,
            &pb::SupplyBoxInfoReq {},
        ))
        .await
        .unwrap();
    let result = timeout(Duration::from_secs(4), client.socket.next())
        .await
        .unwrap();
    assert!(
        !matches!(result, Some(Ok(_))),
        "an unrepresentable Supply Box state must emit no success"
    );
    stop.cancel();
    task.await.unwrap().unwrap();
    store.close().await;
}

#[tokio::test]
async fn supply_deadlines_preserve_epoch_seconds_and_reject_overflow() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(dir.path(), &[SUPPLY_TOKEN]);
    let now = 1_900_000_000_i64;
    for (i, at) in [now - 1, now, now + 1, i64::MAX, 253_402_272_000]
        .into_iter()
        .enumerate()
    {
        let mut rows = projections(true);
        rows.insert(
            Query::Supply.section().into(),
            json!({"state":"known","box_state":"scheduled","nextRewardTime":at}),
        );
        let store = seed(
            &dir.path().join(format!("supply-{i}.sqlite3")),
            &catalog,
            rows,
            true,
            true,
        )
        .await;
        match boot::read(&store, &catalog.0, PlayerId(42), Query::Supply).await {
            Ok(Reply::SupplyBoxInfoRsp(r)) if i < 3 => {
                assert_eq!(r.next_reward_time, at);
                assert_eq!(r.next_reward_time < now, i == 0);
            }
            Err(ReadError::Gap(gap)) if i >= 3 => {
                assert!(matches!(gap.reason, Reason::Unrepresentable))
            }
            _ => panic!("unexpected Supply Box disposition"),
        }
        store.close().await;
    }
}

#[test]
fn armor_catalog_rejects_unknown_wrong_duplicate_and_unowned_references() {
    use lh_application::{
        equipment::{ArmorProjectionError as ErrKind, armor_slots},
        state::{
            EquipmentItem::{Id, Slotted},
            Gear,
        },
    };
    let dir = tempfile::tempdir().unwrap();
    let catalog = verified_catalog(dir.path(), &[]);
    let gear = |instance_id, gear_category: &str, config_id| Gear {
        instance_id,
        gear_category: gear_category.into(),
        config_id,
        level: 1,
        rank: 0,
        locked: false,
        equipped_character_id: None,
        main_stats: json!({}),
        sub_stats: json!([]),
    };
    let owned = [
        gear(1, "armor", 679),
        gear(2, "armor", 680),
        gear(3, "armor", 680),
        gear(4, "armor", 681),
        gear(5, "armor", 12345),
        gear(6, "weapon", 679),
    ];
    let gear = owned
        .iter()
        .map(|entry| (entry.instance_id, entry))
        .collect();
    assert_eq!(
        armor_slots(&catalog.0, &gear, vec![Id(1), Id(2)])
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>(),
        [(0, 2), (3, 1)]
    );
    for (refs, reason) in [
        (vec![Id(999)], ErrKind::Ownership),
        (vec![Id(6)], ErrKind::Ownership),
        (vec![Id(4)], ErrKind::Template),
        (vec![Id(5)], ErrKind::Template),
        (vec![Id(2), Id(3)], ErrKind::SlotConflict),
        (
            vec![Slotted {
                slot: 2,
                instance_id: 1,
            }],
            ErrKind::SlotMismatch,
        ),
    ] {
        assert_eq!(armor_slots(&catalog.0, &gear, refs), Err(reason));
    }
}
