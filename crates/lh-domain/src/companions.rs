/// LocalRules for Explore, Pet, CampFire, and MoonSpot policies (`L`-labeled where retail RNG/caps are absent).
pub struct CompanionsLocalRules;

impl CompanionsLocalRules {
    /// Reward for having found everything an area can give (`102 × 100`, wiki `REF-0181`).
    pub const EXPLORE_PERFECT_REWARD_DEFAULT_V1: (u32, u32) = (102, 100);
    /// Default count for catalog `special_reward_item_i_d` on Explore perfect collection (`L`).
    pub const EXPLORE_SPECIAL_REWARD_COUNT_V1: u32 = 100;
    /// Fallback pet attributes (`size`, `weight`) matching canonical mid-scale pets (`L`).
    pub const PET_DEFAULT_SIZE_WEIGHT_V1: (u32, u32) = (100, 100);
    /// Fallback pet release reward when catalog omits `release_reward` (`L`).
    pub const PET_RELEASE_REWARD_FALLBACK_V1: (u32, u32) = (101, 50);
    /// Maximum simultaneous campfires per player in one scene channel (`L`).
    pub const CAMPFIRE_MAX_PER_PLAYER_IN_ROOM_V1: usize = 1;
    /// Default campfire TTL (seconds) when `Action.action_info` is absent from `BonfireTime` (`L`).
    pub const CAMPFIRE_DEFAULT_TTL_SECS_V1: i64 = 300;
    /// Maximum simultaneous MoonSpots per player in one scene channel (`L`).
    pub const MOON_SPOT_MAX_PER_ROOM_V1: usize = 10;
}

/// Chance in percent that a finished expedition finds a rift.
///
/// The game text only says that there is a chance (`Text`: "并有几率发现间隙可分享给已是好友的玩家") and the
/// wiki agrees (`REF-0179`). No source has the number; the owner decided 25 on 2026-12-27.
pub const RIFT_CHANCE_PERCENT: u64 = 25;

/// Chance in basis points that a catcher (`捕捉器`) catches a creature.
///
/// What the game says, client 1.1.12: a catch can fail (`Text_Pet_CatchFail`, "抓宠失败"), the
/// client sends the creature's current and full health with every throw, and the item texts rank
/// the seven catchers. The first is a prototype "with limited effect", the four seasonal ones "seem
/// to work better in their season", the Rota one is the standard model, and the quantum one "is
/// certain to catch" (`必定捕捉灰生物`).
///
/// No source has the numbers: the game data has none and the wiki page about pets is empty. The
/// owner decided them on 2026-12-28 and kept them low on purpose. The chance grows evenly from
/// full health to almost none. Before W6.0.1 every throw succeeded.
///
/// `season` is `HostCivilTime::season_type`. `None` means that the item is not a catcher.
pub fn catch_chance_bps(catcher: u32, hp: u32, max_hp: u32, season: u8) -> Option<u32> {
    let (full, weak) = match catcher {
        200_100_001 => (300, 1_500),
        200_100_002..=200_100_005 if catcher - 200_100_002 == u32::from(season) => (750, 2_400),
        200_100_002..=200_100_005 => (450, 1_800),
        200_100_006 => (900, 2_700),
        200_100_007 => (10_000, 10_000),
        _ => return None,
    };
    let lost = u64::from(max_hp.saturating_sub(hp));
    let bonus = u64::from(weak - full) * lost / u64::from(max_hp.max(1));
    Some(full + u32::try_from(bonus).unwrap_or(0))
}

const GOLD: u32 = 101;
const STARSTONE: u32 = 102;
pub const TICKET: u32 = 104;
const CAT_COIN: u32 = 109;
const GATHER_ISLAND_KEY: u32 = 700;

/// How much of one item an expedition of `minutes` brings home (`L`).
///
/// The catalog lists only which items an area can give. Currencies, stamina and small materials
/// grow with the time spent; everything else, such as one-day outfits, stays a single piece.
pub fn explore_item_count(item_id: u32, minutes: u32) -> u32 {
    let per_hour = |amount: u32| amount.saturating_mul(minutes) / 60;
    match item_id {
        GOLD => per_hour(600),
        CAT_COIN => per_hour(120),
        10 | 11 => per_hour(4),
        STARSTONE => per_hour(1),
        2020 | 2070 => per_hour(2),
        _ => 1,
    }
    .max(1)
}

/// A two hour expedition can bring back a ticket (wiki `REF-0180`: "完成中级两小时探索", odds are `L`).
/// The game has a single two hour area, 10201, and it is the middle one the wiki means.
pub fn explore_finds_ticket(minutes: u32, entropy: u64) -> bool {
    minutes == 120 && entropy % 100 < 5
}

/// The rift that an expedition of a difficulty leads to: `Explore.new_explore_difficulty` is 0, 1
/// or 2 for the low, middle and high areas, `Explore.explore_interval` has one rift for each.
pub fn rift_of_difficulty(difficulty: u32) -> u32 {
    101 + difficulty.min(2)
}

/// Reward of a finished rift of `tier` 0 to 2 (wiki `REF-0179`, `REF-0183`, `REF-0184`).
///
/// Gold and cat coins are certain, a gather island key has a low chance and a ticket a very low
/// one. Middle and high rifts can also give 10 or 30 starstones. The wiki names no numbers for the
/// coins or the chances, so those are `L`.
pub fn interval_rewards(tier: usize, entropy: [u64; 3]) -> Vec<(u32, u32)> {
    let tier = tier.min(2);
    let hit = |index: usize, percent: u64| entropy[index] % 100 < percent;
    let mut rewards = vec![
        (GOLD, [500, 1_000, 1_500][tier]),
        (CAT_COIN, [100, 200, 300][tier]),
    ];
    if hit(0, 10) {
        rewards.push((GATHER_ISLAND_KEY, 1));
    }
    if hit(1, 2) {
        rewards.push((TICKET, 1));
    }
    if tier > 0 && hit(2, 10) {
        rewards.push((STARSTONE, [0, 10, 30][tier]));
    }
    rewards
}

pub const fn secs_to_ms(secs: i64) -> i64 {
    secs.saturating_mul(1_000)
}

pub fn vector_to_meters(x: i32, y: i32, z: i32, decimal_places: u32) -> [f64; 3] {
    let scale = 10_f64.powi(i32::try_from(decimal_places.min(9)).unwrap_or(9));
    [
        f64::from(x) / scale,
        f64::from(y) / scale,
        f64::from(z) / scale,
    ]
}

pub fn distance_sq_meters(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expedition_amounts_grow_with_time() {
        assert_eq!(
            [10, 120, 600].map(|m| explore_item_count(101, m)),
            [100, 1_200, 6_000]
        );
        assert_eq!([10, 30, 600].map(|m| explore_item_count(10, m)), [1, 2, 40]);
        assert_eq!([120, 600].map(|m| explore_item_count(102, m)), [2, 10]);
        assert_eq!(explore_item_count(481, 600), 1);
        assert!(explore_finds_ticket(120, 4) && !explore_finds_ticket(120, 5));
        assert!(!explore_finds_ticket(600, 0));
    }

    #[test]
    fn catch_chance_follows_the_catcher_health_and_season() {
        const SPRING: u8 = 0;
        const WINTER: u8 = 3;
        let at = |id, hp, season| catch_chance_bps(id, hp, 200, season).unwrap();
        // Full, half and no health.
        let line = |id, season| [200, 100, 0].map(|hp| at(id, hp, season));
        assert_eq!(line(200_100_001, SPRING), [300, 900, 1_500]);
        assert_eq!(line(200_100_002, SPRING), [750, 1_575, 2_400]);
        assert_eq!(line(200_100_002, WINTER), [450, 1_125, 1_800]);
        assert_eq!(line(200_100_005, WINTER), [750, 1_575, 2_400]);
        assert_eq!(line(200_100_006, SPRING), [900, 1_800, 2_700]);
        assert_eq!(line(200_100_007, SPRING), [10_000; 3]);
        // More health than the maximum, or no maximum at all, counts as full health.
        assert_eq!(at(200_100_001, 900, SPRING), 300);
        assert_eq!(catch_chance_bps(200_100_001, 0, 0, SPRING), Some(300));
        assert_eq!(catch_chance_bps(101, 1, 200, SPRING), None);
    }

    #[test]
    fn each_difficulty_has_its_own_rift() {
        assert_eq!([0, 1, 2, 9].map(rift_of_difficulty), [101, 102, 103, 103]);
    }

    #[test]
    fn rift_rewards_follow_the_tier() {
        assert_eq!(interval_rewards(0, [99; 3]), [(101, 500), (109, 100)]);
        assert_eq!(
            interval_rewards(0, [0; 3]),
            [(101, 500), (109, 100), (700, 1), (104, 1)]
        );
        assert_eq!(interval_rewards(1, [99, 99, 0]).last(), Some(&(102, 10)));
        assert_eq!(interval_rewards(9, [99, 99, 0]).last(), Some(&(102, 30)));
    }

    #[test]
    fn vector_distance_and_ms_conversion_are_exact() {
        assert_eq!(secs_to_ms(600), 600_000);
        let a = vector_to_meters(100, 200, 300, 2);
        let b = vector_to_meters(400, 200, 700, 2);
        assert!((distance_sq_meters(a, b) - 25.0).abs() < 1e-9);
    }
}
