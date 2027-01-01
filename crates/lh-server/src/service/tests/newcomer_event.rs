//! The seven-day newcomer event (`菲的新人支援`, activity 1001): every task counts what its text asks
//! for. Two battle pass tasks share the same conditions.
use super::batch4_5::{build_exploration_test_catalog, setup_batch4_5};
use super::cluster1_a01_a09::{boot_with_clock, move_scene};
use super::reward_and_progress_fixes::{Rig, load_cn_catalog};
use super::*;
use lh_application::{
    handlers::{
        ability_systems::AbilitySystems,
        character_and_equipment::{CharacterAndEquipment, CharacterEquipmentRepository},
        economy_and_inventory::EconomyAndInventory,
        events_and_activities::{ActivitiesRepository, ActivityStateRow, EventsAndActivities},
        fashion_and_appearance::FashionAndAppearance,
        item_ops::{BatchInventoryRepository, NewGear, grant_items},
        life_and_crafting::LifeAndCrafting,
        progression::{AchieveRow, ProgressionRepository},
    },
    ports::{CommandContext, Repository, UnitOfWork},
    progress_engine::{AchieveCheckWindow, consume, effective_achieve_count, producer_supported},
};
use serde_json::json;

const PLAYER: PlayerId = PlayerId(42);
const FEI: u32 = 101_001;

async fn new_rig() -> Rig {
    let now = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap();
    Rig::new(load_cn_catalog(), now * 1_000, 901).await
}

async fn gear_stats(rig: &Rig, instance: u32) -> serde_json::Value {
    let mut tx = rig.store.begin().await.unwrap();
    let gear = tx.load_all_gear_map(PLAYER).await.unwrap();
    tx.rollback().await.unwrap();
    gear[&instance].main_stats.clone()
}

async fn count(rig: &Rig, achieve: u32) -> u64 {
    let mut tx = rig.store.begin().await.unwrap();
    let count = effective_achieve_count(
        &mut tx,
        &rig.catalog.0,
        PLAYER,
        achieve,
        AchieveCheckWindow::Permanent,
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    count
}

async fn tell(rig: &Rig, key: &str, event: ProgressEvent) {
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
    consume(&mut tx, &ctx, key, vec![event]).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn every_newcomer_task_counts_the_action_its_text_names() {
    use ProgressEvent::*;
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    let tasks = catalog.activity_quest_achieve_ids(1001);
    assert_eq!(tasks.len(), 70);
    for task in tasks.into_iter().chain([80_200_103, 80_200_204]) {
        let kind = catalog.achieve_row(task).unwrap()["new_achieve_condition"]
            .as_u64()
            .unwrap() as u32;
        assert!(
            producer_supported(kind),
            "{task} waits for condition {kind}"
        );
    }

    let gathered = |tool| Gathered {
        scene_id: 1,
        tool,
        items: vec![(2001, 4)],
    };
    let cleared = |dungeon_id| DungeonCleared {
        dungeon_id,
        abyss_season_id: None,
        run_id: "run".into(),
        duration: lh_types::DurationMs(1),
        stars: 0,
    };
    let worn = |weapon, armors, posters| GearWorn {
        weapon,
        armors,
        posters,
    };
    for (task, event, added) in [
        (80_100_102, CharacterBroke, 1),
        (80_100_108, StarSymbolUnlocked, 1),
        (80_100_201, worn(false, 1, 0), 1),
        (80_100_303, worn(false, 0, 1), 1),
        (80_100_304, worn(true, 0, 0), 1),
        (80_100_202, GearStrengthened { armor: true }, 1),
        (80_100_503, GearStrengthened { armor: false }, 1),
        (80_100_209, UmbrellaChanged, 1),
        (80_100_307, gathered(1), 1),
        (80_100_307, FloorDropPickedUp { count: 2 }, 2),
        (80_100_308, VitalityRefilled, 1),
        (80_100_508, EnergyRefilled, 1),
        (80_100_310, CaptainLookChanged, 1),
        (80_100_406, ShopPurchased { currency_id: 109 }, 1),
        (80_100_407, QuestClaimed { quest_id: 401_001 }, 1),
        (80_100_409, cleared(220_101), 1),
        (80_100_509, cleared(230_101), 1),
        (80_100_510, ChannelSwitched, 1),
        (80_100_602, SkillUpgraded { ultimate: false }, 1),
        (80_100_603, SkillUpgraded { ultimate: true }, 1),
        (80_100_605, LifeSkillUpgraded, 1),
        (80_100_702, PosterStarRaised, 1),
        (80_100_704, PosterRewardClaimed, 1),
        (80_100_707, GearStrengthened { armor: true }, 1),
        (80_100_709, OutfitDyed, 1),
    ] {
        let before = count(&rig, task).await;
        tell(&rig, &format!("{task}-{event:?}"), event.clone()).await;
        assert_eq!(count(&rig, task).await, before + added, "{task} {event:?}");
    }

    // The neighbour of each condition stays where it is.
    for (task, event) in [
        (80_100_406, ShopPurchased { currency_id: 102 }),
        (80_100_407, QuestClaimed { quest_id: 500_101 }),
        (80_100_409, cleared(230_101)),
        (80_100_603, SkillUpgraded { ultimate: false }),
        (80_100_503, GearStrengthened { armor: true }),
        (
            80_100_103,
            TeamSaved {
                members: 3,
                captain_changed: false,
            },
        ),
    ] {
        let before = count(&rig, task).await;
        tell(&rig, &format!("not-{task}-{event:?}"), event.clone()).await;
        assert_eq!(count(&rig, task).await, before, "{task} {event:?}");
    }
    // Saving a team of three finishes that task at once, however often a smaller one was saved.
    assert_eq!(count(&rig, 80_100_104).await, 3);
}

#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn newcomer_tasks_follow_the_real_requests() {
    let rig = new_rig().await;
    let catalog = &rig.catalog.0;
    let weapon_kind = catalog.character_row(FEI).unwrap()["new_weapon_system_type"]
        .as_u64()
        .unwrap() as u32;
    let mut tx = rig.store.begin().await.unwrap();
    let weapon_id = catalog
        .rows("Weapon", "weapon")
        .iter()
        .filter_map(|row| u32::try_from(row["i_d"].as_u64()?).ok())
        .find(|&id| {
            catalog.weapon_system_type(id) == Some(weapon_kind)
                && catalog.weapon_strengthen_step(id, 50, 1).is_some()
        })
        .unwrap();
    let armor_id = catalog
        .rows("Armor", "armor")
        .iter()
        .filter_map(|row| u32::try_from(row["i_d"].as_u64()?).ok())
        .find(|&id| {
            catalog.armor_slot(id).is_some() && catalog.armor_strengthen_step(id, 50, 1).is_some()
        })
        .unwrap();
    // Whatever the upgrades below ask for.
    let cap = catalog.initial_character_max_level(FEI);
    let costs = [
        catalog.weapon_strengthen_step(weapon_id, 50, 1).unwrap(),
        catalog.armor_strengthen_step(armor_id, 50, 1).unwrap(),
        catalog.spell_level_cost(1_010_700, 1).unwrap(),
        catalog.spell_level_cost(1_010_725, 1).unwrap(),
        catalog.character_level_break_tier(FEI, cap).unwrap().1,
    ];
    let mut supplies = vec![(FEI, 1), (180, 2), (170, 2), (301, 5)];
    supplies.extend(costs.into_iter().flatten());
    grant_items(&mut tx, catalog, PLAYER, &supplies)
        .await
        .unwrap();
    let mut gear = Vec::new();
    for (category, config_id) in [
        ("weapon", weapon_id),
        ("armor", armor_id),
        ("poster", 10_100),
        ("poster", 10_100),
    ] {
        gear.push(
            tx.insert_instanced_gear(
                PLAYER,
                &NewGear {
                    gear_category: category.into(),
                    config_id,
                    level: 50,
                    rank: 1,
                    main_stats: json!({"attack": 1}),
                    sub_stats: json!([]),
                },
            )
            .await
            .unwrap(),
        );
    }
    tx.commit().await.unwrap();
    let [weapon, armor, poster, spare] = gear[..] else {
        unreachable!()
    };

    let claim = |task: u32| pb::ActivityQuestRewardReq {
        activity_id: 1001,
        param: task,
        is_progress: false,
    };
    // Nothing is done yet, so nothing can be claimed.
    let early = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "early",
            &claim(80_100_304),
        )
        .await;
    assert_ne!(early.reply.status, OK);

    let team = |char1, char2| pb::UpdateTeamReq {
        char1,
        char2,
        char3: 0,
    };
    let step = std::cell::Cell::new(0_u32);
    macro_rules! ok {
        ($handler:expr, $id:expr, $body:expr) => {{
            step.set(step.get() + 1);
            let key = format!("step-{}", step.get());
            let out = rig.run($handler, 1, $id, &key, &$body).await;
            assert_eq!(out.reply.status, OK, "{}", stringify!($id));
            out
        }};
    }
    ok!(CharacterAndEquipment, cmd::UPDATE_TEAM_REQ, team(101, FEI));
    let captain = count(&rig, 80_100_103).await;
    ok!(CharacterAndEquipment, cmd::UPDATE_TEAM_REQ, team(FEI, 101));
    assert_eq!(count(&rig, 80_100_103).await, captain + 1);
    assert_eq!(count(&rig, 80_100_104).await, 2, "two members");

    let equip = pb::CharacterEquipUpdateReq {
        char_id: FEI,
        equipment_preset: Some(pb::EquipmentPreset {
            preset_index: 0,
            weapon,
            armors: vec![pb::ArmorInfo {
                equip_type: catalog.armor_slot(armor_id).unwrap(),
                armor_id: armor,
            }],
            posters: vec![pb::PosterInfo {
                poster_index: 0,
                poster_id: poster,
            }],
        }),
    };
    let progress = ok!(
        CharacterAndEquipment,
        cmd::CHARACTER_EQUIP_UPDATE_REQ,
        equip
    );
    assert!(
        progress
            .notices
            .iter()
            .any(|notice| notice.msg_id == cmd::ACHIEVE_NOTICE),
        "the event screen is told at once"
    );
    // Saving the same preset again wears nothing new.
    ok!(
        CharacterAndEquipment,
        cmd::CHARACTER_EQUIP_UPDATE_REQ,
        equip
    );
    for task in [80_100_201, 80_100_303, 80_100_304] {
        assert_eq!(count(&rig, task).await, 1, "{task}");
    }

    let before = gear_stats(&rig, armor).await;
    ok!(
        CharacterAndEquipment,
        cmd::WEAPON_STRENGTH_REQ,
        pb::WeaponStrengthReq {
            weapon_instance_id: weapon
        }
    );
    ok!(
        CharacterAndEquipment,
        cmd::ARMOR_STRENGTH_REQ,
        pb::ArmorStrengthReq {
            armor_instance_id: armor
        }
    );
    // The stored main stat is the base value; the client adds the strength bonus.
    let after = gear_stats(&rig, armor).await;
    assert_eq!(after["strength_level"], 1);
    assert_eq!(after["main_property_val"], before["main_property_val"]);
    assert_eq!(count(&rig, 80_100_503).await, 1);
    assert_eq!(count(&rig, 80_100_202).await, 1);
    assert_eq!(count(&rig, 80_100_707).await, 2, "both kinds of gear");

    ok!(
        CharacterAndEquipment,
        cmd::POSTER_STAR_UP_REQ,
        pb::PosterStarUpReq {
            poster_instance_id: poster,
            cost_poster_instance_id: vec![spare],
        }
    );
    ok!(
        CharacterAndEquipment,
        cmd::POSTER_ILLUSTRATION_REWARD_REQ,
        pb::PosterIllustrationRewardReq {
            poster_illustration_id: catalog.poster_illustration(10_100).unwrap(),
        }
    );
    assert_eq!(count(&rig, 80_100_702).await, 1);
    assert_eq!(count(&rig, 80_100_704).await, 1);

    for (skill_id, task) in [(1_010_700, 80_100_602), (1_010_725, 80_100_603)] {
        ok!(
            CharacterAndEquipment,
            cmd::CHARACTER_SKILL_LEVEL_UP_REQ,
            pb::CharacterSkillLevelUpReq {
                char_id: FEI,
                skill_id,
            }
        );
        assert_eq!(count(&rig, task).await, 1, "{task}");
    }

    let mut tx = rig.store.begin().await.unwrap();
    tx.update_character_level(PLAYER, FEI, cap, 0, cap, 0)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(count(&rig, 80_100_302).await, 0);
    ok!(
        CharacterAndEquipment,
        cmd::CHARACTER_LEVEL_BREAK_REQ,
        pb::CharacterLevelBreakReq { char_id: FEI }
    );
    assert_eq!(count(&rig, 80_100_302).await, 1);

    for (item_id, task) in [(180, 80_100_308), (170, 80_100_508)] {
        ok!(
            EconomyAndInventory,
            cmd::ITEM_USE_REQ,
            pb::ItemUseReq {
                item_id,
                num: 1,
                ..Default::default()
            }
        );
        assert_eq!(count(&rig, task).await, 1, "{task}");
    }
    let mut tx = rig.store.begin().await.unwrap();
    for achieve_id in catalog.moonstone_box_entry(1, 1).unwrap().unlock_achieves {
        tx.upsert_achieve(
            PLAYER,
            &AchieveRow {
                achieve_id,
                count: 1,
                finished: true,
                finish_time: 1,
                rewarded: false,
            },
        )
        .await
        .unwrap();
    }
    let (skill_id, study) = (1..100_000)
        .find_map(|id| {
            let step = catalog.life_skill_step(1, id, 1)?;
            (step.need_life_level <= 1).then_some((id, step))
        })
        .unwrap();
    let mut supplies = study.costs;
    supplies.extend([(109, 1_000_000), (401, 100)]);
    grant_items(&mut tx, catalog, PLAYER, &supplies)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    ok!(
        LifeAndCrafting,
        cmd::LIFE_SKILL_LEVEL_UP_REQ,
        pb::LifeSkillLevelUpReq {
            life_type: 1,
            skill_id,
            is_force_study: false,
        }
    );
    assert_eq!(count(&rig, 80_100_605).await, 1);
    let outfit_id = catalog.character_row(FEI).unwrap()["cloth_i_d"]
        .as_u64()
        .unwrap() as u32;
    ok!(
        FashionAndAppearance,
        cmd::OUTFIT_DYE_REQ,
        pb::OutfitDyeReq {
            outfit_id,
            uvy: 0.5,
            ..Default::default()
        }
    );
    assert_eq!(count(&rig, 80_100_709).await, 1);
    let sells_for_109 = |pool: &serde_json::Value| {
        pool.as_u64()
            .and_then(|id| catalog.row("Shop", "pool", id as u32))
            .is_some_and(|pool| pool.to_string().contains("\"currency_i_d\":109"))
    };
    let mut bought = false;
    'shops: for shop in catalog.rows("Shop", "grid") {
        for slot in shop["items"].as_array().into_iter().flatten() {
            if !sells_for_109(&slot["shop_pool_i_d"]) {
                continue;
            }
            step.set(step.get() + 1);
            let out = rig
                .run(
                    EconomyAndInventory,
                    1,
                    cmd::SHOP_BUY_REQ,
                    &format!("step-{}", step.get()),
                    &pb::ShopBuyReq {
                        shop_id: shop["i_d"].as_u64().unwrap() as u32,
                        grid_id: slot["grid_i_d"].as_u64().unwrap() as u32,
                        buy_times: 1,
                        item_id: 0,
                    },
                )
                .await;
            if out.reply.status == OK {
                bought = true;
                break 'shops;
            }
        }
    }
    assert!(bought, "no shop sells for the collecting points");
    assert_eq!(count(&rig, 80_100_406).await, 1);
    ok!(
        AbilitySystems,
        cmd::ABILITY_BADGE_PAGE_BOX_ACTIVE_REQ,
        pb::AbilityBadgePageBoxActiveReq { page: 1, box_id: 1 }
    );
    assert_eq!(count(&rig, 80_100_108).await, 1);
    ok!(
        FashionAndAppearance,
        cmd::UPDATE_PLAYER_APPEARANCE_REQ,
        pb::UpdatePlayerAppearanceReq {
            appearance: Some(pb::PlayerAppearance::default()),
        }
    );
    assert_eq!(count(&rig, 80_100_310).await, 1);

    // Done, so it pays, once.
    let paid = ok!(
        EventsAndActivities,
        cmd::ACTIVITY_QUEST_REWARD_REQ,
        claim(80_100_304)
    );
    assert!(!paid.notices.is_empty());
    let again = rig
        .run(
            EventsAndActivities,
            1,
            cmd::ACTIVITY_QUEST_REWARD_REQ,
            "again",
            &claim(80_100_304),
        )
        .await;
    assert_ne!(again.reply.status, OK);
}

/// The client shows a milestone as claimed when its bit is set in `reward_id`.
#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_milestone_marks_only_the_claimed_ones() {
    let rig = new_rig().await;
    let mut tx = rig.store.begin().await.unwrap();
    grant_items(&mut tx, &rig.catalog.0, PLAYER, &[(6001, 105)])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let mut claimed = 0;
    for param in [1, 4, 2, 7, 3, 6, 5] {
        let out = rig
            .run(
                EventsAndActivities,
                1,
                cmd::ACTIVITY_QUEST_REWARD_REQ,
                &format!("milestone-{param}"),
                &pb::ActivityQuestRewardReq {
                    activity_id: 1001,
                    param,
                    is_progress: true,
                },
            )
            .await;
        assert_eq!(out.reply.status, OK, "{param}");
        claimed |= 1 << param;
        let rsp = pb::ActivityQuestRewardRsp::decode(&*out.reply.payload).unwrap();
        assert_eq!(rsp.reward_id, claimed, "{param}");
        assert!(!rsp.rewards.is_empty());
        for notice in &out.notices {
            if notice.msg_id == cmd::ACTIVITY_QUEST_DATA_NOTICE {
                let data = pb::ActivityQuestDataNotice::decode(&*notice.payload).unwrap();
                assert!(data.info.iter().all(|q| q.progress_reward == claimed));
            }
        }
    }
}

/// The client shows a claimed task as claimed only when its count is full, so a login sends it too,
/// even when what it counted is gone by then.
#[tokio::test]
#[ignore = "requires pinned CN catalog"]
async fn a_claimed_task_still_reads_as_claimed_after_the_next_login() {
    use lh_application::handlers::events_and_activities::collect_activity_achieves_tx;
    let rig = new_rig().await;
    let now = lh_catalog::parse_cn_datetime("2026-11-01 12:00:00").unwrap();
    let mut tx = rig.store.begin().await.unwrap();
    for claimed in [80_100_101, 80_100_701] {
        tx.save_activity_tx(
            PLAYER,
            &ActivityStateRow {
                activity_id: 1001,
                sub_key: format!("quest:{claimed}"),
                progress: 1,
                claimed: true,
                data_json: "{}".into(),
                updated_at: now,
            },
        )
        .await
        .unwrap();
    }
    let sent = collect_activity_achieves_tx(&mut tx, &rig.catalog.0, PLAYER, now, now)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let count = |id| {
        sent.iter()
            .find(|task| task.achieve_id == id)
            .map_or(0, |task| task.count)
    };
    for claimed in [80_100_101, 80_100_701] {
        let goal = u64::from(rig.catalog.0.achieve_count_param(claimed));
        assert!(goal > 0 && count(claimed) >= goal, "{claimed}");
    }
    assert_eq!(count(80_100_706), 0, "not done and not claimed");
}

#[tokio::test]
async fn switching_channels_and_wallpaper_count_over_the_wire() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_exploration_test_catalog(
        dir.path(),
        "newcomer_event_wire",
        vec![(
            "data/Achieve.json",
            json!({"achieve": {"datas": [
                {"i_d": 80_100_310, "new_achieve_condition": 143, "count_param": 1, "new_function_of_achievement": 18},
                {"i_d": 80_100_510, "new_achieve_condition": 156, "count_param": 1, "new_function_of_achievement": 18}
            ]}}),
        )],
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        let mode = Mode {
            catalog: Some(catalog),
            credential: Some(credential()),
            ..Default::default()
        };
        async move { run(listener, &store, mode, shutdown).await.unwrap() }
    });
    let mut client = boot_with_clock(address, "canonical-42", "synthetic-fixture-token").await;
    let done = |achieve: u32| {
        let store = &store;
        async move {
            let mut tx = store.begin().await.unwrap();
            let row = tx.get_achieve(PLAYER, achieve).await.unwrap();
            tx.rollback().await.unwrap();
            row.map_or(0, |row| row.count)
        }
    };
    move_scene(&mut client, 1, 1).await;
    let home = lh_domain::GardenChannel::SCENE.0;
    move_scene(&mut client, home, 1).await;
    assert_eq!(done(80_100_510).await, 0, "going from world to world");
    move_scene(&mut client, home, 2).await;
    assert_eq!(done(80_100_510).await, 1, "another channel of the square");

    let head: pb::ChangeHeadRsp = client
        .rpc(
            cmd::CHANGE_HEAD_REQ,
            cmd::CHANGE_HEAD_RSP,
            pb::ChangeHeadReq { head: 777 },
        )
        .await;
    assert_eq!(head.status, OK);
    let _ = client.drain().await;
    assert_eq!(done(80_100_310).await, 1);

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
    store.close().await;
}
