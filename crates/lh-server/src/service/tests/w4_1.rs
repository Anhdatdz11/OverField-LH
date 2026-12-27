use super::*;

#[test]
fn empty_photo_response_has_no_placeholder() {
    let wire = pb::PhotoShareSearchRsp {
        status: OK,
        ..Default::default()
    }
    .encode_to_vec();
    assert_eq!(wire, [8, 1]);
}

#[test]
#[ignore = "requires pinned CN catalog"]
fn pinned_w41_visibility_and_badge_reconciliation() {
    let path = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
    let catalog = Catalog::load_cn_nov25(&path).unwrap();
    let now = 1_797_300_000;
    let closed = super::super::boot::closed_banners(
        &catalog,
        &pb::GachaListRsp {
            status: OK,
            ..Default::default()
        },
        now,
    );
    assert!(closed.contains(&1000) && closed.contains(&9000));
    assert!(closed.contains(&3000) && closed.contains(&5000) && !closed.contains(&2000));
    let machines = catalog.active_turntable_activities(now);
    assert_eq!(machines.len(), 24);
    assert!(
        machines
            .iter()
            .all(|(id, cfg, _, _)| *cfg != 7003 && *cfg != 7024 && *id != 260715017)
    );
    assert_eq!(
        catalog.collection_treasure_box_refresh_seconds(10101),
        Some(14400)
    );
    let mut badges = Vec::new();
    let restore = lh_application::character_projection::restore_completed_badges;
    restore(&catalog, 403002, &[1], &mut badges);
    assert!(badges.is_empty());
    restore(&catalog, 403002, &[8], &mut badges);
    assert_eq!(badges.len(), 8);
    restore(&catalog, 403002, &[8], &mut badges);
    assert_eq!(badges.len(), 8);
}
