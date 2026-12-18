//! Typed static LH Primary policy rules for Day-0 onboarding and fixed catalog overrides.
//! Routed by `player_onboarding.origin`: `new_day0` uses LH Primary while legacy/preserved
//! saves (`canonical`, `rich`, `v2_recovered`, etc.) use LH Fallback.

use crate::onboarding::{ORIGIN_NEW_DAY0, OnboardingRow};

pub const TUTORIAL_SCENE_ID: u32 = 100;
pub const SCENE1_ID: u32 = 1;

pub const DEFAULT_DAY0_HEAD_ID: u32 = 41_101;
pub const DEFAULT_DAY0_PHONE_BACKGROUND_ID: u32 = 8_000;
pub const DEFAULT_DAY0_PHONE_CASE_ID: u32 = 7_000;

/// Only these 4 unlock functions are activated at the `open_space` (`reward 600`) step for `new_day0`.
pub const TUTORIAL_UNLOCK_FUNCTIONS: &[u32] = &[100_000_009, 100_000_003, 100_000_006, 100_000_021];

/// Curated Day-0 starter items for LH Primary (Energy `11` is already granted by config and
/// umbrella `4050` is granted at `open_space`; never copy test mails or duplicate `4050`).
pub const STARTER_DAY0_ITEMS: &[(u32, u32)] = &[
    (10, 120),
    (115, 140),
    (116, 230),
    (132, 1),
    (2020, 10),
    (2050, 10),
    (2070, 10),
    (2071, 10),
    (2072, 10),
    (2073, 10),
    (2074, 10),
    (5000, 1),
    (7000, 1),
    (8000, 1),
    (41_101, 1),
];

pub const DAILY_TASK_UNLOCK_QUEST_ID: u32 = 101_011;
pub const DAILY_TASK_UNLOCK_FUNCTION_IDS: &[u32] = &[100_000_045, 100_000_046];

pub const AREA_UNLOCK_REWARDS: &[(u32, u32)] = &[(1, 300), (102, 10), (101, 1_000)];

pub const ROTA_FIRST_LANDING_BORN: ([f64; 3], f64) =
    ([24.153_701_8, -0.014_071_881_8, 9.597_48], 44.356_617);

pub const WORLD_SCENES: &[(u32, &[u32])] = &[
    (1, &[1, 1000, 1001, 1002, 1003]),
    (2, &[2]),
    (3, &[3]),
    (4, &[4]),
    (5, &[5]),
];

pub fn is_lh_primary(onboarding: Option<&OnboardingRow>) -> bool {
    onboarding.is_some_and(|r| r.origin == ORIGIN_NEW_DAY0)
}

pub fn quest_completion_extra_items(quest_id: u32) -> &'static [(u32, u32)] {
    match quest_id {
        100_088 => &[(100_000_044, 1)],
        101_011 => &[(100_000_045, 1), (100_000_046, 1)],
        _ => &[],
    }
}

pub fn quest_completion_start_quests(quest_id: u32) -> &'static [u32] {
    match quest_id {
        101_012 => &[301_011],
        _ => &[],
    }
}

pub fn tutorial_box_rewards(box_id: u32) -> Option<&'static [(u32, u32)]> {
    match box_id {
        30_001 => Some(&[(101, 10)]),
        30_002 => Some(&[(102, 10)]),
        3_001 => Some(&[(101, 100)]),
        3_002 => Some(&[(101, 1_000)]),
        _ => None,
    }
}

/// Four verified fixed hidden-chest exceptions in `Scene 1` (never applied to `Dungeon 2000`
/// or already-opened chest rows).
pub fn scene1_fixed_hidden_chest_reward(
    scope_id: u32,
    box_index: u32,
    box_id: u32,
) -> Option<(u32, u32)> {
    if scope_id != SCENE1_ID {
        return None;
    }
    match (box_index, box_id) {
        (4, 101_005) => Some((1_102, 1)),
        (6, 101_007) => Some((1_101, 1)),
        (7, 101_008) => Some((5_041_907, 1)),
        (10, 101_103) => Some((4_200_203, 1)),
        _ => None,
    }
}

pub fn world_for_scene(scene_id: u32) -> Option<u32> {
    WORLD_SCENES
        .iter()
        .find_map(|&(world, scenes)| scenes.contains(&scene_id).then_some(world))
}

pub fn scenes_for_world(world_id: u32) -> &'static [u32] {
    WORLD_SCENES
        .iter()
        .find_map(|&(world, scenes)| (world == world_id).then_some(scenes))
        .unwrap_or(&[])
}

pub fn badge_node_rewards(page: u32, box_id: u32) -> Option<&'static [(u32, u32)]> {
    match (page, box_id) {
        (1, 1) => Some(&[(1002001, 1), (100000013, 1)]),
        (1, 2) => Some(&[(100000016, 1)]),
        (1, 4) => Some(&[(1003001, 1), (100000015, 1)]),
        (1, 5) => Some(&[(100000018, 1)]),
        (1, 8) => Some(&[(5041901, 1)]),
        (1, 9) => Some(&[(5041902, 1)]),
        (1, 10) => Some(&[(5041903, 1)]),
        (1, 11) => Some(&[(120010001, 1)]),
        (1, 12) => Some(&[(120010002, 1)]),
        (1, 14) => Some(&[(120010003, 1)]),
        (1, 15) => Some(&[(120010004, 1)]),
        (1, 18) => Some(&[(120010005, 1)]),
        (1, 19) => Some(&[(120010006, 1)]),
        (1, 21) => Some(&[(100002112, 1)]),
        (1, 22) => Some(&[(190, 20)]),
        (1, 24) => Some(&[(100002113, 1)]),
        (1, 25) => Some(&[(101, 800)]),
        (1, 26) => Some(&[(104, 1)]),
        (1, 28) => Some(&[(100002114, 1)]),
        (1, 29) => Some(&[(100002101, 1)]),
        (1, 30) => Some(&[(104, 1)]),
        (1, 31) => Some(&[(101000000, 1)]),
        (1, 32) => Some(&[(101000005, 1)]),
        (1, 33) => Some(&[(100000023, 1)]),
        (1, 34) => Some(&[(100001001, 1)]),
        (1, 35) => Some(&[(100001002, 1)]),
        (1, 38) => Some(&[(110010701, 1)]),
        (1, 39) => Some(&[(110010702, 1)]),
        (1, 40) => Some(&[(110010703, 1)]),
        (2, 1) => Some(&[(1004001, 1)]),
        (2, 4) => Some(&[(1001001, 1), (100000014, 1)]),
        (2, 5) => Some(&[(100000017, 1)]),
        (2, 8) => Some(&[(5042101, 1)]),
        (2, 9) => Some(&[(5042102, 1)]),
        (2, 10) => Some(&[(5042103, 1)]),
        (2, 11) => Some(&[(120020001, 1)]),
        (2, 12) => Some(&[(120020002, 1)]),
        (2, 14) => Some(&[(120020003, 1)]),
        (2, 15) => Some(&[(120020004, 1)]),
        (2, 18) => Some(&[(120020005, 1)]),
        (2, 19) => Some(&[(120020006, 1)]),
        (2, 21) => Some(&[(100002212, 1)]),
        (2, 22) => Some(&[(1000, 6), (1030, 6)]),
        (2, 24) => Some(&[(100002213, 1)]),
        (2, 25) => Some(&[(1010, 6), (1020, 6)]),
        (2, 26) => Some(&[(104, 1)]),
        (2, 28) => Some(&[(100002214, 1)]),
        (2, 29) => Some(&[(100002201, 1)]),
        (2, 30) => Some(&[(104, 1)]),
        (2, 31) => Some(&[(101000004, 1)]),
        (2, 32) => Some(&[(100001502, 1)]),
        (2, 34) => Some(&[(100001003, 1)]),
        (2, 35) => Some(&[(100001004, 1)]),
        (2, 38) => Some(&[(110020701, 1)]),
        (2, 39) => Some(&[(110020702, 1)]),
        (2, 40) => Some(&[(110020703, 1)]),
        (3, 1) => Some(&[(120030001, 1)]),
        (3, 2) => Some(&[(120030002, 1)]),
        (3, 4) => Some(&[(120030003, 1)]),
        (3, 5) => Some(&[(120030004, 1)]),
        (3, 8) => Some(&[(5041904, 1)]),
        (3, 9) => Some(&[(5041905, 1)]),
        (3, 10) => Some(&[(5041906, 1)]),
        (3, 11) => Some(&[(120030005, 1)]),
        (3, 12) => Some(&[(120030006, 1)]),
        (3, 14) => Some(&[(120030007, 1)]),
        (3, 15) => Some(&[(120030008, 1)]),
        (3, 18) => Some(&[(120030009, 1)]),
        (3, 19) => Some(&[(120030010, 1)]),
        (3, 21) => Some(&[(100002312, 1)]),
        (3, 22) => Some(&[(100002313, 1)]),
        (3, 24) => Some(&[(100002314, 1)]),
        (3, 25) => Some(&[(1011, 4), (1031, 4)]),
        (3, 26) => Some(&[(104, 1)]),
        (3, 28) => Some(&[(1021, 4), (1001, 4)]),
        (3, 29) => Some(&[(100002301, 1)]),
        (3, 30) => Some(&[(102, 100)]),
        (3, 31) => Some(&[(100001005, 1)]),
        (3, 32) => Some(&[(100001006, 1)]),
        (3, 33) => Some(&[(100001503, 1)]),
        (3, 34) => Some(&[(120030011, 1)]),
        (3, 35) => Some(&[(120030012, 1)]),
        (3, 38) => Some(&[(110031301, 1)]),
        (3, 39) => Some(&[(110031302, 1)]),
        (3, 40) => Some(&[(110031303, 1)]),
        (4, 1) => Some(&[(120040001, 1)]),
        (4, 2) => Some(&[(120040002, 1)]),
        (4, 4) => Some(&[(120040003, 1)]),
        (4, 5) => Some(&[(120040004, 1)]),
        (4, 8) => Some(&[(5042104, 1)]),
        (4, 9) => Some(&[(5042105, 1)]),
        (4, 10) => Some(&[(5042106, 1)]),
        (4, 11) => Some(&[(120040005, 1)]),
        (4, 12) => Some(&[(120040006, 1)]),
        (4, 14) => Some(&[(120040007, 1)]),
        (4, 15) => Some(&[(120040008, 1)]),
        (4, 18) => Some(&[(120040009, 1)]),
        (4, 19) => Some(&[(120040010, 1)]),
        (4, 21) => Some(&[(100002412, 1)]),
        (4, 22) => Some(&[(100002413, 1)]),
        (4, 24) => Some(&[(100002414, 1)]),
        (4, 25) => Some(&[(1022, 4), (1032, 4)]),
        (4, 26) => Some(&[(104, 1)]),
        (4, 28) => Some(&[(1002, 4), (1012, 4)]),
        (4, 29) => Some(&[(100002401, 1)]),
        (4, 30) => Some(&[(102, 100)]),
        (4, 31) => Some(&[(100001007, 1)]),
        (4, 32) => Some(&[(100001008, 1)]),
        (4, 34) => Some(&[(120040011, 1)]),
        (4, 35) => Some(&[(120040012, 1)]),
        (4, 38) => Some(&[(110041301, 1)]),
        (4, 39) => Some(&[(110041302, 1)]),
        (4, 40) => Some(&[(110041303, 1)]),
        (5, 1) => Some(&[(120050001, 1)]),
        (5, 2) => Some(&[(120050002, 1)]),
        (5, 4) => Some(&[(120050003, 1)]),
        (5, 5) => Some(&[(120050004, 1)]),
        (5, 8) => Some(&[(5043205, 1)]),
        (5, 9) => Some(&[(5043215, 1)]),
        (5, 10) => Some(&[(5043327, 1)]),
        (5, 11) => Some(&[(120050005, 1)]),
        (5, 12) => Some(&[(120050006, 1)]),
        (5, 13) => Some(&[(120050007, 1)]),
        (5, 14) => Some(&[(120050008, 1)]),
        (5, 15) => Some(&[(120050009, 1)]),
        (5, 16) => Some(&[(120050010, 1)]),
        (5, 18) => Some(&[(120050011, 1)]),
        (5, 19) => Some(&[(120050012, 1)]),
        (5, 20) => Some(&[(120050013, 1)]),
        (5, 21) => Some(&[(100002512, 1)]),
        (5, 22) => Some(&[(100002513, 1)]),
        (5, 24) => Some(&[(100002514, 1)]),
        (5, 25) => Some(&[(100002501, 1)]),
        (5, 28) => Some(&[(104, 1)]),
        (5, 29) => Some(&[(102, 100)]),
        (5, 30) => Some(&[(110, 1)]),
        (5, 31) => Some(&[(100001013, 1)]),
        (5, 32) => Some(&[(100001014, 1)]),
        (5, 34) => Some(&[(120050014, 1)]),
        (5, 35) => Some(&[(120050015, 1)]),
        (5, 36) => Some(&[(110051603, 1)]),
        (5, 38) => Some(&[(110051601, 1)]),
        (5, 39) => Some(&[(110051602, 1)]),
        (1001, 1) => Some(&[(120510001, 1)]),
        (1001, 2) => Some(&[(120510002, 1)]),
        (1001, 3) => Some(&[(5043102, 1)]),
        (1001, 4) => Some(&[(120510003, 1)]),
        (1001, 5) => Some(&[(120510004, 1)]),
        (1001, 6) => Some(&[(5043103, 1)]),
        (1001, 8) => Some(&[(5043104, 1)]),
        (1001, 11) => Some(&[(120510005, 1)]),
        (1001, 12) => Some(&[(120510006, 1)]),
        (1001, 14) => Some(&[(120510007, 1)]),
        (1001, 15) => Some(&[(120510008, 1)]),
        (1001, 18) => Some(&[(120510009, 1)]),
        (1001, 19) => Some(&[(120510010, 1)]),
        (1001, 21) => Some(&[(100010112, 1)]),
        (1001, 22) => Some(&[(100010113, 1)]),
        (1001, 23) => Some(&[(102, 100)]),
        (1001, 24) => Some(&[(100010114, 1)]),
        (1001, 25) => Some(&[(100010101, 1)]),
        (1001, 28) => Some(&[(104, 1)]),
        (1001, 31) => Some(&[(100001009, 1)]),
        (1001, 32) => Some(&[(100001010, 1)]),
        (1002, 1) => Some(&[(120520001, 1)]),
        (1002, 2) => Some(&[(120520002, 1)]),
        (1002, 4) => Some(&[(120520003, 1)]),
        (1002, 5) => Some(&[(120520004, 1)]),
        (1002, 8) => Some(&[(5043423, 1)]),
        (1002, 9) => Some(&[(5043424, 1)]),
        (1002, 10) => Some(&[(5043430, 1)]),
        (1002, 11) => Some(&[(120520005, 1)]),
        (1002, 12) => Some(&[(120520006, 1)]),
        (1002, 14) => Some(&[(120520007, 1)]),
        (1002, 15) => Some(&[(120520008, 1)]),
        (1002, 16) => Some(&[(120520009, 1)]),
        (1002, 18) => Some(&[(120520010, 1)]),
        (1002, 21) => Some(&[(100010212, 1)]),
        (1002, 22) => Some(&[(100010213, 1)]),
        (1002, 24) => Some(&[(100010214, 1)]),
        (1002, 25) => Some(&[(100010201, 1)]),
        (1002, 28) => Some(&[(102, 100)]),
        (1002, 29) => Some(&[(104, 1)]),
        (1002, 31) => Some(&[(100001011, 1)]),
        (1002, 34) => Some(&[(100001012, 1)]),
        (1002, 35) => Some(&[(110521101, 1)]),
        (1003, 1) => Some(&[(5043911, 1)]),
        (1003, 2) => Some(&[(5043912, 1)]),
        (1003, 4) => Some(&[(5043913, 1)]),
        (1003, 11) => Some(&[(120530001, 1)]),
        (1003, 12) => Some(&[(120530002, 1)]),
        (1003, 14) => Some(&[(120530003, 1)]),
        (1003, 15) => Some(&[(120530004, 1)]),
        (1003, 21) => Some(&[(102, 100)]),
        (1003, 22) => Some(&[(104, 1)]),
        (1003, 31) => Some(&[(110530501, 1)]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_node_reward_table_has_exact_196_mapped_and_2_unmapped() {
        let mut count = 0usize;
        for &page in &[1_u32, 2, 3, 4, 5, 1001, 1002, 1003] {
            for box_id in 1..=40_u32 {
                if let Some(rewards) = badge_node_rewards(page, box_id) {
                    assert!(!rewards.is_empty());
                    count += 1;
                }
            }
        }
        assert_eq!(count, 196);
        assert_eq!(badge_node_rewards(1, 31), Some(&[(101_000_000, 1)][..]));
        assert_eq!(badge_node_rewards(2, 2), None);
        assert_eq!(badge_node_rewards(1001, 34), None);
    }

    #[test]
    fn policy_routing_checks_new_day0_origin() {
        let day0 = OnboardingRow {
            player_id: lh_types::PlayerId(1),
            origin: crate::onboarding::ORIGIN_NEW_DAY0.into(),
            flow_version: 1,
            phase: crate::onboarding::PHASE_COMPLETED.into(),
            last_checkpoint: 24,
        };
        let legacy = OnboardingRow {
            player_id: lh_types::PlayerId(2),
            origin: crate::onboarding::ORIGIN_V2_RECOVERED.into(),
            flow_version: 1,
            phase: crate::onboarding::PHASE_COMPLETED.into(),
            last_checkpoint: 24,
        };
        assert!(is_lh_primary(Some(&day0)));
        assert!(!is_lh_primary(Some(&legacy)));
        assert!(!is_lh_primary(None));
    }

    #[test]
    fn scene1_fixed_hidden_chests_match_scope_index_and_template() {
        assert_eq!(
            scene1_fixed_hidden_chest_reward(1, 4, 101_005),
            Some((1_102, 1))
        );
        assert_eq!(
            scene1_fixed_hidden_chest_reward(1, 6, 101_007),
            Some((1_101, 1))
        );
        assert_eq!(
            scene1_fixed_hidden_chest_reward(1, 7, 101_008),
            Some((5_041_907, 1))
        );
        assert_eq!(
            scene1_fixed_hidden_chest_reward(1, 10, 101_103),
            Some((4_200_203, 1))
        );
        assert_eq!(scene1_fixed_hidden_chest_reward(2_000, 4, 101_005), None);
        assert_eq!(scene1_fixed_hidden_chest_reward(2_000, 7, 101_008), None);
        assert_eq!(scene1_fixed_hidden_chest_reward(1, 5, 101_006), None);
    }
}
