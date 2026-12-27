use super::{
    batch4_5::{build_exploration_test_catalog, setup_batch4_5},
    *,
};
use crate::service::world9999_channels::{
    FURNITURE_BUDGET_BYTES, TROPHY_EXCLUDED_RANGE, World9999ChannelRegistry,
};
use lh_application::{
    handlers::item_ops::grant_items,
    ports::{Repository, UnitOfWork},
};
use lh_domain::{GardenChannel, World9999ChannelBand, scene::SceneRoom};
use prost::Message;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub(super) fn build_w4_3_test_catalog(dir: &Path, name: &str) -> VerifiedCatalog {
    let registry = World9999ChannelRegistry::default_presets();
    let mut seen_items = BTreeSet::new();
    let mut home_items = Vec::new();
    let mut items = vec![
        json!({"i_d": 1, "new_bag_item_tag": 27}),
        json!({"i_d": 10, "new_bag_item_tag": 9}),
        json!({"i_d": 11, "new_bag_item_tag": 25}),
        json!({"i_d": 12, "new_bag_item_tag": 31}),
        json!({"i_d": 101, "new_bag_item_tag": 9}),
        json!({"i_d": 102, "new_bag_item_tag": 9}),
        json!({"i_d": 117, "new_bag_item_tag": 9}),
        json!({"i_d": 124, "new_bag_item_tag": 9}),
    ];
    for base_id in [31_000_u32, fixture::FURNITURE_ITEM] {
        if seen_items.insert(base_id) {
            home_items.push(json!({
                "i_d": base_id,
                "item_i_d": base_id,
                "is_show": true,
                "home_item_point_num": 10
            }));
            items.push(json!({
                "i_d": base_id,
                "new_bag_item_tag": 34
            }));
        }
    }
    for preset in registry.all() {
        for f in &preset.furniture {
            if seen_items.insert(f.item_id) {
                home_items.push(json!({
                    "i_d": f.item_id,
                    "item_i_d": f.item_id,
                    "is_show": true,
                    "new_home_item_type": if f.item_id == 5_043_916 { 1 } else { 0 },
                    "home_item_point_num": 500
                }));
                items.push(json!({
                    "i_d": f.item_id,
                    "new_bag_item_tag": 34
                }));
            }
        }
    }
    build_exploration_test_catalog(
        dir,
        name,
        vec![
            (
                "data/GlobalConfig.json",
                json!({
                    "config": {
                        "datas": [
                            {"key": "Init_Character_IDs", "values": ["101"]},
                            {"key": "MaxPublicChannelId", "values": ["10000"]}
                        ]
                    }
                }),
            ),
            (
                "data/Scene.json",
                json!({
                    "scene": {
                        "datas": [
                            {"i_d": 9999, "scene_name": "Synthetic garden", "gather_rule_i_d": 9999},
                            {"i_d": 101, "scene_name": "Public Plaza", "new_scene_type": 1}
                        ]
                    }
                }),
            ),
            ("data/Item.json", json!({"item": {"datas": items}})),
            (
                "data/HomeItem.json",
                json!({
                    "home_item": {"datas": home_items},
                    "room_decor": {"datas": [{
                        "i_d": 5_050_998,
                        "pos_decor_info": [
                            {"pos_i_d": 1},
                            {"pos_i_d": 2},
                            {"pos_i_d": 3},
                            {"pos_i_d": 4}
                        ]
                    }]}
                }),
            ),
            (
                "data/ScenesConfigAsset.json",
                json!({
                    "Scenes": [
                        {"ID": 9999, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]},
                        {"ID": 101, "Born": [{"Position": {"x": 0.0, "y": 0.0, "z": 0.0}}]}
                    ]
                }),
            ),
            (
                "data/TeamGameplay.json",
                json!({
                    "mode": {"datas": [{
                        "i_d": 1001,
                        "mode_items": [{
                            "sub_mode_id": 100101,
                            "new_play_mode": 1,
                            "player_min": 2,
                            "player_max": 4,
                            "room_cost": [101, 10]
                        }]
                    }]},
                    "sub_mode": {"datas": [{
                        "i_d": 100101,
                        "sub_mode_items": [{"index": 1}]
                    }]}
                }),
            ),
        ],
    )
}

#[test]
fn w4_3_channel_bands_registry_structure_and_budget() {
    assert_eq!(
        GardenChannel::classify_channel(0),
        World9999ChannelBand::Invalid
    );
    assert_eq!(
        GardenChannel::classify_channel(1),
        World9999ChannelBand::Public
    );
    assert_eq!(
        GardenChannel::classify_channel(99_999),
        World9999ChannelBand::Public
    );
    assert_eq!(
        GardenChannel::classify_channel(100_000),
        World9999ChannelBand::Reserved
    );
    assert_eq!(
        GardenChannel::classify_channel(999_999),
        World9999ChannelBand::Reserved
    );
    assert_eq!(
        GardenChannel::classify_channel(1_000_000),
        World9999ChannelBand::Invalid
    );
    assert_eq!(
        GardenChannel::classify_channel(1_000_001),
        World9999ChannelBand::Garden
    );
    assert_eq!(
        GardenChannel::classify_channel(i32::MAX as u32),
        World9999ChannelBand::Garden
    );

    let registry = World9999ChannelRegistry::default_presets();
    let expected_channels = [
        39, 2333, 1314, 404, 1225, 514, 8888, 1000, 2000, 3000, 9001, 9002, 9003, 1_581_112,
        1_538_147, 7_545_691, 1_168_688,
    ];
    for ch in expected_channels {
        assert!(registry.preset(ch).is_some(), "missing preset {ch}");
    }
    assert_eq!(registry.all().count(), expected_channels.len());

    // DMP 1168688 must preserve the exact 65 extracted items and key template counts.
    let dmp = registry.preset(1_168_688).expect("1168688 showcase");
    assert!(dmp.is_showcase);
    assert_eq!(dmp.furniture.len(), 65);
    let mut counts = BTreeMap::<u32, usize>::new();
    for item in &dmp.furniture {
        *counts.entry(item.item_id).or_default() += 1;
    }
    assert_eq!(counts.get(&5_040_015).copied(), Some(28));
    assert_eq!(counts.get(&5_043_347).copied(), Some(11));
    assert_eq!(counts.get(&5_042_901).copied(), Some(3));
    assert_eq!(counts.get(&5_043_916).copied(), Some(4));

    // Cluster-driven channels must emit 0 wire furniture to avoid duplication.
    for (ch, expected_clusters) in [
        (404, "C+D"),
        (514, "B"),
        (1_581_112, "A"),
        (1_538_147, "B"),
        (7_545_691, "C+D"),
    ] {
        let p = registry.preset(ch).unwrap();
        assert!(
            p.furniture.is_empty(),
            "cluster channel {ch} should have 0 wire furniture"
        );
        assert_eq!(p.scene_clusters, expected_clusters);
    }

    let dir = tempfile::tempdir().unwrap();
    let catalog = build_w4_3_test_catalog(dir.path(), "w4_3_reg");

    for preset in registry.all() {
        for item in &preset.furniture {
            assert!(
                !TROPHY_EXCLUDED_RANGE.contains(&item.item_id),
                "preset {} contains excluded trophy {}",
                preset.channel_label,
                item.item_id
            );
            // All new public presets (excluding legacy baseline 9001..=9003) stay clear of 活动家具 A/B/C.
            if !preset.is_showcase && !(9001..=9003).contains(&preset.channel_label) {
                let [x, _, z] = item.position;
                assert!(
                    x <= 58.0,
                    "public {} overlaps Cluster A at x={x}",
                    preset.channel_label
                );
                assert!(
                    z <= 35.0,
                    "public {} overlaps Cluster B at z={z}",
                    preset.channel_label
                );
                assert!(
                    !(x > 25.0 && z > 3.0 && z < 22.0),
                    "public {} overlaps Cluster C at ({x}, {z})",
                    preset.channel_label
                );
            }
        }
        let room = SceneRoom {
            scene_id: 9999,
            channel_id: preset.channel_id,
            channel_label: preset.channel_label,
            garden_owner: None,
        };
        assert!(room.is_registry_home());
        assert!(!room.can_save(PlayerId(42)));
        let (garden, decor) = registry.project_channel(room, &catalog.0, None);
        if preset.furniture.is_empty() {
            assert!(garden.is_none());
        } else {
            let g = garden
                .as_ref()
                .expect("non-empty furniture preset projects");
            assert_eq!(g.garden_furniture_info_map.len(), preset.furniture.len());
            assert!(
                g.encoded_len() <= FURNITURE_BUDGET_BYTES,
                "channel {} garden encoded {} > budget {}",
                preset.channel_label,
                g.encoded_len(),
                FURNITURE_BUDGET_BYTES
            );
        }
        let notice = pb::SceneDataNotice {
            status: OK,
            data: Some(pb::SceneData {
                scene_id: 9999,
                channel_id: preset.channel_id,
                channel_label: preset.channel_label,
                scene_garden_data: garden,
                room_decor_list: decor,
                ..Default::default()
            }),
        };
        assert!(
            notice.encoded_len() < lh_net::BODY_CAP,
            "channel {} 1016 encoded {} >= BODY_CAP",
            preset.channel_label,
            notice.encoded_len()
        );
    }

    let rec = registry.recommend_channels();
    assert_eq!(rec.status, OK);
    assert!(
        rec.channel_list.is_empty(),
        "default presets have no verified preview URL/ID, so 2630 must emit 0 rows"
    );
    assert!(registry.recommend_channels_if_non_empty().is_none());
}

async fn recv_channel_scene(client: &mut Client) -> pb::SceneData {
    let mut scene = None;
    loop {
        let frame = client.next().await;
        match frame.msg_id() {
            cmd::SCENE_DATA_NOTICE => {
                let notice: pb::SceneDataNotice = frame.decode_message().unwrap();
                assert_eq!(notice.status, OK);
                scene = notice.data;
            }
            cmd::SCENE_WEATHER_CHANGE_NOTICE => break,
            _ => {}
        }
    }
    scene.expect("SCENE_DATA_NOTICE before weather notice")
}

#[tokio::test]
async fn w4_3_direct_channel_jump_showcase_isolation_and_2630_notice() {
    let (dir, store) = setup_batch4_5().await;
    let catalog = build_w4_3_test_catalog(dir.path(), "w4_3_srv");
    {
        let mut tx = store.begin().await.unwrap();
        grant_items(&mut tx, &catalog.0, PlayerId(42), &[(5_044_128, 2)])
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let shutdown = tokio_util::sync::CancellationToken::new();
    let task = tokio::spawn({
        let store = store.shared();
        let shutdown = shutdown.clone();
        async move {
            run(
                listener,
                &store,
                Mode {
                    credential: Some(credential()),
                    catalog: Some(catalog),
                    push_recommend_channels: true,
                    ..Default::default()
                },
                shutdown,
            )
            .await
            .unwrap();
        }
    });
    let (mut client, _login, _main, _packs, initial_scene) = boot_client(address).await;
    let own_label = initial_scene.channel_label;
    let initial_furniture_count = initial_scene
        .scene_garden_data
        .as_ref()
        .map_or(0, |g| g.garden_furniture_info_map.len());

    // 2630 GMRecommendChannelNotice must NOT push blank rows with empty preview URL/ID on boot.
    // Wait briefly until post-boot frames drain so we prove 2630 was withheld when 0 valid previews exist.
    for frame in client.drain().await {
        assert_ne!(
            frame.msg_id(),
            cmd::GM_RECOMMEND_CHANNEL_NOTICE,
            "2630 must not be pushed at boot when presets have no valid preview URL/ID"
        );
    }

    // Reserved range 100000..=999999 and boundary 1000000 must be rejected.
    for invalid in [100_000, 500_000, 999_999, 1_000_000] {
        let rsp: pb::ChangeSceneChannelRsp = client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 9999,
                    channel_label: invalid,
                    target_player_label: 0,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(
            rsp.status,
            pb::StatusCode::SceneChannelNotExist as i32,
            "channel {invalid} must be rejected"
        );
    }

    // Jump to high public band up to 99999 with target_player_label == 0.
    for public_ch in [
        39, 2333, 1314, 404, 1225, 514, 8888, 1000, 2000, 3000, 50_000, 99_999,
    ] {
        let rsp: pb::ChangeSceneChannelRsp = client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 9999,
                    channel_label: public_ch,
                    target_player_label: 0,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(rsp.status, OK, "public channel {public_ch}");
        assert_eq!(rsp.channel_id, public_ch);
        assert_eq!(rsp.channel_label, public_ch);
        assert_eq!(rsp.target_player_id, 0);
        let scene = recv_channel_scene(&mut client).await;
        assert_eq!(scene.channel_id, public_ch);
        assert_eq!(scene.channel_label, public_ch);
        if public_ch == 2333 {
            assert_eq!(scene.room_decor_list.len(), 4);
        }
    }

    // Transient 1-item plaza placement works in public channel 39 and auto-reclaims when leaving.
    let _: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                channel_label: 39,
                ..Default::default()
            },
        )
        .await;
    let _ = recv_channel_scene(&mut client).await;
    let hold: pb::HandingFurnitureRsp = client
        .rpc(
            cmd::HANDING_FURNITURE_REQ,
            cmd::HANDING_FURNITURE_RSP,
            pb::HandingFurnitureReq { item_id: 5_044_128 },
        )
        .await;
    assert_eq!(hold.status, OK);
    // The piece can be lifted and put down again. The player lifting it gets no remove notice,
    // which would destroy it in hand.
    for again in [true, false] {
        let place: pb::PlaceFurnitureRsp = client
            .rpc(
                cmd::PLACE_FURNITURE_REQ,
                cmd::PLACE_FURNITURE_RSP,
                pb::PlaceFurnitureReq {
                    furniture_id: hold.furniture_id,
                    furniture_item_id: 5_044_128,
                    pos: Some(pb::Vector3 {
                        x: 3600,
                        y: -47,
                        z: -200,
                        decimal_places: 2,
                    }),
                    rot: Some(pb::Vector3 {
                        decimal_places: 2,
                        ..Default::default()
                    }),
                    layer_num: 0,
                },
            )
            .await;
        assert_eq!(place.status, OK);
        let upd = client.next().await;
        assert_eq!(upd.msg_id(), cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE);
        if again {
            let lift: pb::TakeOutFurnitureRsp = client
                .rpc(
                    cmd::TAKE_OUT_FURNITURE_REQ,
                    cmd::TAKE_OUT_FURNITURE_RSP,
                    pb::TakeOutFurnitureReq {
                        furniture_id: hold.furniture_id,
                        is_put_in_package: false,
                    },
                )
                .await;
            assert_eq!(lift.status, OK);
        }
    }

    // Direct jump with target_player_label == 0 to showcase channels > 1_000_000.
    for showcase_ch in [1_581_112, 1_538_147, 7_545_691, 1_168_688] {
        let rsp: pb::ChangeSceneChannelRsp = client
            .rpc(
                cmd::CHANGE_SCENE_CHANNEL_REQ,
                cmd::CHANGE_SCENE_CHANNEL_RSP,
                pb::ChangeSceneChannelReq {
                    scene_id: 9999,
                    channel_label: showcase_ch,
                    target_player_label: 0,
                    ..Default::default()
                },
            )
            .await;
        assert_eq!(rsp.status, OK, "showcase {showcase_ch}");
        assert_eq!(rsp.channel_id, showcase_ch);
        assert_eq!(rsp.channel_label, showcase_ch);
        assert_eq!(rsp.target_player_id, 0);
        let scene = recv_channel_scene(&mut client).await;
        assert_eq!(scene.channel_id, showcase_ch);
        assert_eq!(scene.channel_label, showcase_ch);
        if showcase_ch == 1_168_688 {
            let garden = scene
                .scene_garden_data
                .as_ref()
                .expect("1168688 garden data");
            assert_eq!(garden.garden_furniture_info_map.len(), 65);
            assert!(garden.other_player_furniture_info_map.is_empty());

            let info: pb::GetGardenInfoRsp = client
                .rpc(
                    cmd::GET_GARDEN_INFO_REQ,
                    cmd::GET_GARDEN_INFO_RSP,
                    pb::GetGardenInfoReq {},
                )
                .await;
            assert_eq!(info.status, OK);

            // Read-only showcase: lock take-out, place, hand, remove-all, save, apply, and character seat.
            let sample_fid = *garden.garden_furniture_info_map.keys().next().unwrap();
            let take_rsp: pb::TakeOutFurnitureRsp = client
                .rpc(
                    cmd::TAKE_OUT_FURNITURE_REQ,
                    cmd::TAKE_OUT_FURNITURE_RSP,
                    pb::TakeOutFurnitureReq {
                        furniture_id: sample_fid,
                        is_put_in_package: true,
                    },
                )
                .await;
            assert_ne!(take_rsp.status, OK);

            let hand_rsp: pb::HandingFurnitureRsp = client
                .rpc(
                    cmd::HANDING_FURNITURE_REQ,
                    cmd::HANDING_FURNITURE_RSP,
                    pb::HandingFurnitureReq { item_id: 5_044_128 },
                )
                .await;
            assert_ne!(hand_rsp.status, OK);

            let rm_all: pb::GardenFurnitureRemoveAllRsp = client
                .rpc(
                    cmd::GARDEN_FURNITURE_REMOVE_ALL_REQ,
                    cmd::GARDEN_FURNITURE_REMOVE_ALL_RSP,
                    pb::GardenFurnitureRemoveAllReq {},
                )
                .await;
            assert_ne!(rm_all.status, OK);
        }
    }

    // Returning to personal garden preserves original furniture count and does not leave transient 39 prop.
    let back_rsp: pb::ChangeSceneChannelRsp = client
        .rpc(
            cmd::CHANGE_SCENE_CHANNEL_REQ,
            cmd::CHANGE_SCENE_CHANNEL_RSP,
            pb::ChangeSceneChannelReq {
                scene_id: 9999,
                channel_label: own_label,
                target_player_label: 0,
                ..Default::default()
            },
        )
        .await;
    assert_eq!(back_rsp.status, OK);
    assert_eq!(back_rsp.channel_label, own_label);
    let back_scene = recv_channel_scene(&mut client).await;
    assert_eq!(
        back_scene
            .scene_garden_data
            .as_ref()
            .map_or(0, |g| g.garden_furniture_info_map.len()),
        initial_furniture_count
    );

    drop(client);
    shutdown.cancel();
    task.await.unwrap();
}

#[ignore = "requires LH_TEST_CN_CATALOG (optional: LH_TEST_YOO_MANIFEST, LH_TEST_CANONICAL_SAVE)"]
#[tokio::test]
async fn w4_3_pinned_cn_catalog_all_presets_manifest_and_1016_budget() {
    let catalog_path = std::path::PathBuf::from(
        std::env::var_os("LH_TEST_CN_CATALOG")
            .expect("set LH_TEST_CN_CATALOG to the compiled CN catalog directory"),
    );
    let catalog = lh_catalog::Catalog::load_cn_nov25(&catalog_path)
        .expect("pinned cn_nov25_compiled catalog");

    // Optional cross-check against YooAsset manifest when LH_TEST_YOO_MANIFEST is set
    let manifest_assets = std::env::var_os("LH_TEST_YOO_MANIFEST")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file())
        .map(|path| read_yoo_asset_paths(&path));

    let registry = World9999ChannelRegistry::default_presets();
    for preset in registry.all() {
        for item in &preset.furniture {
            assert!(
                !TROPHY_EXCLUDED_RANGE.contains(&item.item_id),
                "excluded trophy {} in channel {}",
                item.item_id,
                preset.channel_label
            );
            let row = catalog.home_item_row(item.item_id).unwrap_or_else(|| {
                panic!(
                    "item {} in channel {} missing in pinned HomeItem.json",
                    item.item_id, preset.channel_label
                )
            });
            if let Some(assets) = &manifest_assets {
                let rel = row["path"].as_str().expect("HomeItem path");
                let full = format!("assets/resbundle/{rel}").to_lowercase();
                assert!(
                    assets.contains(&full),
                    "item {} ({full}) in channel {} missing in YooAsset manifest",
                    item.item_id,
                    preset.channel_label
                );
            }
        }
        let room = SceneRoom {
            scene_id: 9999,
            channel_id: preset.channel_id,
            channel_label: preset.channel_label,
            garden_owner: None,
        };
        let (garden, decor) = registry.project_channel(room, &catalog, None);
        if let Some(g) = garden.as_ref() {
            assert_eq!(g.garden_furniture_info_map.len(), preset.furniture.len());
            assert!(g.encoded_len() <= FURNITURE_BUDGET_BYTES);
        }
        let notice = pb::SceneDataNotice {
            status: OK,
            data: Some(pb::SceneData {
                scene_id: 9999,
                channel_id: preset.channel_id,
                channel_label: preset.channel_label,
                scene_garden_data: garden,
                room_decor_list: decor,
                ..Default::default()
            }),
        };
        assert!(notice.encoded_len() < lh_net::BODY_CAP);
        println!(
            "SEED_ROW channel={} theme={} name={} furniture={} decor={} 1016_bytes={} clusters={}",
            preset.channel_label,
            preset.theme_tag,
            preset.display_name,
            preset.furniture.len(),
            preset.room_decor.len(),
            notice.encoded_len(),
            preset.scene_clusters
        );
    }

    // Optionally verify canonical owner 29 furniture items remain intact & < BODY_CAP.
    if let Some(canonical) = std::env::var_os("LH_TEST_CANONICAL_SAVE")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_file())
    {
        let tmp = tempfile::tempdir().unwrap();
        let copy = tmp.path().join("canonical_ro.sqlite3");
        std::fs::copy(canonical, &copy).unwrap();
        let store = SqliteStore::open(&copy, 2).await.unwrap();
        let snap = store.snapshot(PlayerId(8_150_155)).await.unwrap();
        let garden = snap.garden.expect("canonical garden");
        assert_eq!(garden.furniture.len(), 29);
        let projected = crate::m1::scene_garden(&garden).unwrap();
        assert_eq!(projected.garden_furniture_info_map.len(), 29);
        let notice = pb::SceneDataNotice {
            status: OK,
            data: Some(pb::SceneData {
                scene_id: 9999,
                channel_id: 8_150_155,
                channel_label: 8_150_155,
                scene_garden_data: Some(projected),
                ..Default::default()
            }),
        };
        assert!(notice.encoded_len() < lh_net::BODY_CAP);
        println!(
            "SEED_ROW channel=8150155 theme=personal name=AnhDat_Canonical furniture=29 decor=0 1016_bytes={} clusters=none",
            notice.encoded_len()
        );
    }
}

fn read_yoo_asset_paths(path: &Path) -> BTreeSet<String> {
    let raw = std::fs::read(path).expect("read YooAsset manifest");
    let mut pos = 0usize;
    let u32_le = |p: &mut usize| -> u32 {
        let v = u32::from_le_bytes(raw[*p..*p + 4].try_into().unwrap());
        *p += 4;
        v
    };
    let i32_le = |p: &mut usize| -> i32 {
        let v = i32::from_le_bytes(raw[*p..*p + 4].try_into().unwrap());
        *p += 4;
        v
    };
    let u16_le = |p: &mut usize| -> u16 {
        let v = u16::from_le_bytes(raw[*p..*p + 2].try_into().unwrap());
        *p += 2;
        v
    };
    let rstr = |p: &mut usize| -> String {
        let len = usize::from(u16_le(p));
        let s = std::str::from_utf8(&raw[*p..*p + len]).unwrap().to_owned();
        *p += len;
        s
    };
    let _magic = u32_le(&mut pos);
    let _ver = rstr(&mut pos);
    pos += 7; // 3 bools + i32
    for _ in 0..3 {
        let _ = rstr(&mut pos);
    }
    let count = i32_le(&mut pos) as usize;
    let mut assets = BTreeSet::new();
    for _ in 0..count {
        let _guid = rstr(&mut pos);
        let asset_path = rstr(&mut pos);
        let _hash = rstr(&mut pos);
        let tag_count = usize::from(u16_le(&mut pos));
        for _ in 0..tag_count {
            let _ = rstr(&mut pos);
        }
        let _bundle_id = i32_le(&mut pos);
        assets.insert(asset_path.to_lowercase());
    }
    assets
}
