/// LocalRules for Explore, Pet, CampFire, and MoonSpot policies (`L`-labeled where retail RNG/caps are absent).
pub struct CompanionsLocalRules;

impl CompanionsLocalRules {
    /// Default perfect-collection reward (`102 × 50`) when catalog omits explicit count (`L`).
    pub const EXPLORE_PERFECT_REWARD_DEFAULT_V1: (u32, u32) = (102, 50);
    /// Default count for catalog `special_reward_item_i_d` on Explore perfect collection (`L`).
    pub const EXPLORE_SPECIAL_REWARD_COUNT_V1: u32 = 50;
    /// Item quantity per Explore completion entry (`L`).
    pub const EXPLORE_ITEM_COUNT_V1: u32 = 1;
    /// Default Interval dispatch completion reward when catalog omits an explicit reward table (`L`).
    pub const INTERVAL_REWARD_V1: (u32, u32) = (101, 500);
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
    fn vector_distance_and_ms_conversion_are_exact() {
        assert_eq!(secs_to_ms(600), 600_000);
        let a = vector_to_meters(100, 200, 300, 2);
        let b = vector_to_meters(400, 200, 700, 2);
        assert!((distance_sq_meters(a, b) - 25.0).abs() < 1e-9);
    }
}
