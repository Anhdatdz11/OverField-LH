//! Strengthened gear gets its base stats back, checked against the owner's original account.
use super::reward_and_progress_fixes::load_cn_catalog;
use super::*;
use lh_application::{
    gear_repair::restore_base_stats_tx,
    handlers::character_and_equipment::CharacterEquipmentRepository,
    ports::{Repository, UnitOfWork},
    state::Gear,
};
use std::collections::BTreeMap;

const PLAYER: PlayerId = PlayerId(8_150_155);

/// The gear before the repair, after it, and how many pieces each of two runs changed.
async fn repair(
    catalog: &lh_catalog::Catalog,
    save: &str,
) -> (BTreeMap<u32, Gear>, BTreeMap<u32, Gear>, [usize; 2]) {
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("copy.sqlite3");
    std::fs::copy(std::env::var_os(save).unwrap(), &copy).unwrap();
    let store = SqliteStore::open(&copy, 4).await.unwrap();
    let mut tx = store.begin().await.unwrap();
    let before = tx.load_all_gear_map(PLAYER).await.unwrap();
    let first = restore_base_stats_tx(&mut tx, catalog, PLAYER)
        .await
        .unwrap();
    let after = tx.load_all_gear_map(PLAYER).await.unwrap();
    let second = restore_base_stats_tx(&mut tx, catalog, PLAYER)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    store.close().await;
    (before, after, [first, second])
}

#[tokio::test]
#[ignore = "requires LH_TEST_CN_CATALOG, LH_TEST_CANONICAL_SAVE and LH_TEST_RICH_SAVE"]
async fn inflated_gear_returns_to_the_stats_of_the_original_account() {
    let catalog = load_cn_catalog();
    let (original, untouched, runs) = repair(&catalog.0, "LH_TEST_CANONICAL_SAVE").await;
    assert_eq!(runs, [0, 0]);
    assert_eq!(original.len(), untouched.len());

    // The same account after playing and strengthening on older versions.
    let (before, after, runs) = repair(&catalog.0, "LH_TEST_RICH_SAVE").await;
    assert_eq!(runs, [15, 0]);
    let mut compared = 0;
    for (id, gear) in &after {
        let old = &before[id];
        assert_eq!(
            gear.main_stats["strength_level"],
            old.main_stats["strength_level"]
        );
        assert_eq!(gear.sub_stats, old.sub_stats);
        let Some(source) = original
            .get(id)
            .filter(|source| (source.config_id, source.level) == (gear.config_id, gear.level))
        else {
            continue;
        };
        for key in ["attack", "main_property_val"] {
            assert_eq!(gear.main_stats.get(key), source.main_stats.get(key), "{id}");
        }
        compared += usize::from(gear.main_stats != old.main_stats);
    }
    assert_eq!(compared, 14);
}
