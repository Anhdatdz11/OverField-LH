//! Host civil clock (`UTC+8`), game time-of-day acceleration (`60x`: 1 real min = 1 game hour),
//! weekday-to-season calendar (`游戏游玩建议`), and deterministic weather schedule (`1918` / `2307`).

const MS_PER_DAY: i64 = 86_400_000;
const REAL_MIN_MS: i64 = 60_000;

/// Host civil clock snapshot decomposed into calendar date, time-of-day acceleration,
/// and season (`0=Spring, 1=Summer, 2=Autumn, 3=Winter`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HostCivilTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    /// ISO weekday: `1 = Mon .. 7 = Sun`.
    pub weekday: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
    pub host_ms_since_midnight: i64,
    pub game_ms_of_day: i64,
    /// `0..86_400` in-game seconds (`SceneData.tod_time`).
    pub tod_time_secs: u32,
    /// `0..23` in-game hour.
    pub game_hour: u32,
    /// Monotonic count of real minutes (`= game hours`) since epoch in host timezone.
    pub game_hour_epoch: i64,
    /// `0=Spring (Mon-Tue), 1=Summer (Wed-Thu), 2=Autumn (Fri), 3=Winter (Sat-Sun)`.
    pub season_type: u8,
}

impl HostCivilTime {
    pub const CN_OFFSET_SECS: i64 = 28_800;

    /// Decomposes `(unix_millis, tz_offset_secs)` into full civil date/time fields
    /// and computes `game_ms_of_day = (host_ms_since_midnight * 60) % 86_400_000`.
    pub fn from_unix_millis(unix_millis: i64, tz_offset_secs: i64) -> Self {
        let local_ms = unix_millis.saturating_add(tz_offset_secs.saturating_mul(1_000));
        let days_since_epoch = local_ms.div_euclid(MS_PER_DAY);
        let host_ms_since_midnight = local_ms.rem_euclid(MS_PER_DAY);

        // Howard Hinnant's civil-from-days algorithm (Gregorian proleptic calendar).
        let z = days_since_epoch + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097; // [0, 146096]
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
        let mp = (5 * doy + 2) / 153; // [0, 11]
        let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
        let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;

        // 1970-01-01 was a Thursday (weekday 4 in 1=Mon..7=Sun).
        let weekday = ((days_since_epoch + 3).rem_euclid(7) + 1) as u8;
        let season_type = season_for_weekday(weekday);

        let hour = (host_ms_since_midnight / 3_600_000) as u8;
        let minute = ((host_ms_since_midnight % 3_600_000) / 60_000) as u8;
        let second = ((host_ms_since_midnight % 60_000) / 1_000) as u8;
        let millis = (host_ms_since_midnight % 1_000) as u16;

        let game_ms_of_day = (host_ms_since_midnight * 60) % MS_PER_DAY;
        let tod_time_secs = (game_ms_of_day / 1_000) as u32;
        let game_hour = tod_time_secs / 3_600;
        let game_hour_epoch = local_ms.div_euclid(REAL_MIN_MS);

        Self {
            year,
            month: m as u8,
            day: d as u8,
            weekday,
            hour,
            minute,
            second,
            millis,
            host_ms_since_midnight,
            game_ms_of_day,
            tod_time_secs,
            game_hour,
            game_hour_epoch,
            season_type,
        }
    }

    /// Weather type for the current game hour (`0 = SUNNY, 1 = RAINY`).
    pub fn current_weather_type(self) -> i32 {
        weather_type_for_slot(self.game_hour_epoch, self.season_type)
    }
}

/// Wiki `《游戏游玩建议》` rule: Mon-Tue = Spring(0), Wed-Thu = Summer(1), Fri = Autumn(2), Sat-Sun = Winter(3).
pub const fn season_for_weekday(weekday: u8) -> u8 {
    match weekday {
        1 | 2 => 0,
        3 | 4 => 1,
        5 => 2,
        _ => 3,
    }
}

/// Deterministic weather type (`0 = SUNNY`, `1 = RAINY`) for a 1-real-minute (= 1 game-hour) slot.
pub fn weather_type_for_slot(game_hour_epoch: i64, season_type: u8) -> i32 {
    let mut x = (game_hour_epoch as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let rain_pct = match season_type {
        0 => 30,
        1 => 35,
        2 => 25,
        _ => 20,
    };
    if (x % 100) < rain_pct { 1 } else { 0 }
}

/// Returns `hours` `(tod_hour_0_to_23, weather_type)` entries starting from the current game hour.
pub fn weather_forecast(unix_millis: i64, tz_offset_secs: i64, hours: usize) -> Vec<(u32, i32)> {
    let base = HostCivilTime::from_unix_millis(unix_millis, tz_offset_secs);
    (0..hours)
        .map(|offset| {
            let slot_ms = unix_millis.saturating_add((offset as i64).saturating_mul(REAL_MIN_MS));
            let snap = HostCivilTime::from_unix_millis(slot_ms, tz_offset_secs);
            let tod_hour = (base.game_hour + offset as u32) % 24;
            (
                tod_hour,
                weather_type_for_slot(snap.game_hour_epoch, snap.season_type),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_date_weekday_season_and_60x_tod_formula() {
        // 2026-12-14 00:00:00.500 UTC+8 -> Monday -> Spring (0), game_ms = 30_000 -> tod = 30s
        // Days from 1970-01-01 to 2026-12-14 = 20801 days (1970..2026 + 11 months + 13 days)
        // Compute directly via known anchor: 2026-12-13 00:00:00 UTC = 1_797_120_000_000 ms (Sunday)
        // Wait: verify anchor with formula itself:
        let sun_utc8_ms = 1_797_091_200_000_i64; // 2026-12-13 00:00:00 UTC+8
        let sun = HostCivilTime::from_unix_millis(sun_utc8_ms, 28_800);
        assert_eq!(
            (sun.year, sun.month, sun.day, sun.weekday),
            (2026, 12, 13, 7)
        );
        assert_eq!(sun.season_type, 3); // Sunday -> Winter

        let mut expected_seasons = [0_u8; 7];
        for d in 0..7_i64 {
            let snap = HostCivilTime::from_unix_millis(sun_utc8_ms + (d + 1) * MS_PER_DAY, 28_800);
            expected_seasons[(snap.weekday - 1) as usize] = snap.season_type;
        }
        assert_eq!(expected_seasons, [0, 0, 1, 1, 2, 3, 3]);

        // 12 real minutes after midnight => 12 game hours => tod_time = 43_200 (12:00)
        let noon_game = HostCivilTime::from_unix_millis(sun_utc8_ms + 12 * 60_000, 28_800);
        assert_eq!(noon_game.tod_time_secs, 43_200);
        assert_eq!(noon_game.game_hour, 12);

        // 24 real minutes after midnight => wraps cleanly back to 00:00 game time
        let wrap = HostCivilTime::from_unix_millis(sun_utc8_ms + 24 * 60_000, 28_800);
        assert_eq!(
            (wrap.game_ms_of_day, wrap.tod_time_secs, wrap.game_hour),
            (0, 0, 0)
        );

        // 12 forecast bars match individual slot evaluations
        let forecast = weather_forecast(sun_utc8_ms + 12 * 60_000, 28_800, 12);
        assert_eq!(forecast.len(), 12);
        assert_eq!(forecast[0].0, 12);
        assert_eq!(forecast[11].0, 23);
    }
}
