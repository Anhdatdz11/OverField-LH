use crate::DomainError;

pub const MAX_SUPPLY_DEADLINE: i64 = 253_402_271_999;

/// Persist calendar transitions immediately, even inside the normal 30 s window.
pub fn timeline_due(previous_ms: i64, now_ms: i64, periodic: bool) -> bool {
    let previous = previous_ms.div_euclid(1_000);
    let now = now_ms.div_euclid(1_000);
    (periodic && now_ms.saturating_sub(previous_ms) >= 30_000)
        || cn_day_number(now) > cn_day_number(previous)
        || cn_calendar_day(now) > cn_calendar_day(previous)
}

/// The pinned SystemRefreshTime is 05:00 in UTC+8.
pub const fn cn_day_number(unix_secs: i64) -> i64 {
    unix_secs.saturating_add(10_800).div_euclid(86_400)
}

pub const fn cn_week_number(unix_secs: i64) -> i64 {
    (cn_day_number(unix_secs) + 3).div_euclid(7)
}

/// First second of a [`cn_day_number`] day.
pub const fn cn_day_start(day: i64) -> i64 {
    day.saturating_mul(86_400).saturating_sub(10_800)
}

const fn cn_calendar_day(unix_secs: i64) -> i64 {
    (unix_secs.saturating_add(28_800)).div_euclid(86_400)
}

/// Year, month and day in CN time.
pub fn cn_date(unix_secs: i64) -> (u32, u32, u32) {
    // Counts from 1 March of year 0, so that the leap day ends its year.
    let days = cn_calendar_day(unix_secs) + 719_468;
    let era = days.div_euclid(146_097);
    let in_era = days.rem_euclid(146_097);
    let year = (in_era - in_era / 1_460 + in_era / 36_524 - in_era / 146_096) / 365;
    let in_year = in_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * in_year + 2) / 153;
    let day = in_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + i64::from(month <= 2);
    (year as u32, month as u32, day as u32)
}

/// The pinned daily, weekly and monthly shop schedules use CN midnight.
pub fn shop_reset_after(unix_secs: i64, refresh_type: u32) -> i64 {
    let day = cn_calendar_day(unix_secs);
    let next = match refresh_type {
        2 => day + 1,
        3 => day + 7 - (day + 3).rem_euclid(7),
        4 => {
            // Gregorian years repeat every 400 years.
            let mut year = 1970 + day.div_euclid(146_097) * 400;
            let mut remaining = day.rem_euclid(146_097);
            let leap = |y: i64| y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
            loop {
                let len = 365 + i64::from(leap(year));
                if remaining < len {
                    break;
                }
                remaining -= len;
                year += 1;
            }
            let feb = 28 + i64::from(leap(year));
            let mut next = day;
            for len in [31, feb, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
                if remaining < len {
                    next += len - remaining;
                    break;
                }
                remaining -= len;
            }
            next
        }
        _ => return 0,
    };
    next * 86_400 - 28_800
}

/// Parses `"currency_id:cost:gain"` tiers from GlobalConfig.
pub fn parse_buy_tier(spec: &str) -> Option<(u32, i64, i64)> {
    let mut parts = spec.split(':');
    let currency = parts.next()?.trim().parse::<u32>().ok()?;
    let cost = parts.next()?.trim().parse::<i64>().ok()?;
    let gain = parts.next()?.trim().parse::<i64>().ok()?;
    if parts.next().is_some() || currency == 0 || cost < 0 || gain <= 0 {
        return None;
    }
    Some((currency, cost, gain))
}

/// Parses `"currency_id:cost"` pairs from GlobalConfig.
pub fn parse_currency_pair(spec: &str) -> Option<(u32, i64)> {
    let mut parts = spec.split(':');
    let currency = parts.next()?.trim().parse::<u32>().ok()?;
    let cost = parts.next()?.trim().parse::<i64>().ok()?;
    if parts.next().is_some() || currency == 0 || cost < 0 {
        return None;
    }
    Some((currency, cost))
}

/// Lazy time-based recovery (energy / vitality). Preserves already-overcap balances.
/// Returns `(new_amount, new_updated_at_secs)`.
pub fn compute_time_recovery(
    current: i64,
    max_cap: i64,
    last_ts: i64,
    now_ts: i64,
    interval_secs: i64,
) -> (i64, i64) {
    if interval_secs <= 0 || max_cap <= 0 || now_ts <= 0 {
        return (current.max(0), last_ts);
    }
    if last_ts <= 0 {
        return (current.max(0), now_ts);
    }
    if now_ts <= last_ts {
        return (current, last_ts);
    }
    if current >= max_cap {
        return (current, now_ts);
    }
    let elapsed = now_ts.saturating_sub(last_ts);
    if elapsed < interval_secs {
        return (current.max(0), last_ts);
    }
    let ticks = elapsed / interval_secs;
    let recovered = current.max(0).saturating_add(ticks).min(max_cap);
    let advanced_ts = if recovered >= max_cap {
        now_ts
    } else {
        last_ts.saturating_add(ticks.saturating_mul(interval_secs))
    };
    (recovered, advanced_ts)
}

/// Computes a deterministic next supply box deadline within `[min_mins*60, max_mins*60]`
/// and verifies the D8 bound `1..=253_402_271_999`.
pub fn next_supply_deadline(
    player_id: u32,
    now_secs: i64,
    min_mins: u32,
    max_mins: u32,
) -> Result<i64, DomainError> {
    if min_mins == 0 || max_mins < min_mins || now_secs <= 0 {
        return Err(DomainError::InvalidInput);
    }
    let min_secs = i64::from(min_mins) * 60;
    let max_secs = i64::from(max_mins) * 60;
    let span = max_secs - min_secs + 1;
    let mix = (i64::from(player_id).wrapping_mul(31) ^ now_secs).rem_euclid(span);
    let next = now_secs
        .checked_add(min_secs + mix)
        .ok_or(DomainError::InvalidInput)?;
    if !(1..=MAX_SUPPLY_DEADLINE).contains(&next) {
        return Err(DomainError::InvalidInput);
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shop_periods_end_at_cn_midnight() {
        assert_eq!(shop_reset_after(0, 2), 57_600);
        assert_eq!(shop_reset_after(0, 3), 316_800);
        assert_eq!(shop_reset_after(1_709_222_399, 4), 1_709_222_400);
        assert_eq!(shop_reset_after(1_709_222_400, 4), 1_711_900_800);
    }

    #[test]
    fn gameplay_day_rolls_at_five_am_cn() {
        assert_eq!(cn_day_number(75_599), 0);
        assert_eq!(cn_day_number(75_600), 1);
        assert_eq!(cn_day_start(1), 75_600);
        assert_eq!(cn_date(0), (1970, 1, 1));
        assert_eq!(cn_date(1_767_196_799), (2025, 12, 31));
        assert_eq!(cn_date(1_767_196_800), (2026, 1, 1));
        assert_eq!(cn_date(1_709_164_800), (2024, 2, 29));
        assert_eq!(cn_day_number(75_601), 1);
    }

    #[test]
    fn clock_rollback_preserves_overcap_checkpoint() {
        assert_eq!(
            compute_time_recovery(150, 100, 2_000, 1_000, 600),
            (150, 2_000)
        );
    }

    #[test]
    fn buy_tier_and_pair_parsing() {
        assert_eq!(parse_buy_tier("102:30:200"), Some((102, 30, 200)));
        assert_eq!(parse_buy_tier("102:30"), None);
        assert_eq!(parse_buy_tier("0:30:200"), None);
        assert_eq!(parse_currency_pair("102:100"), Some((102, 100)));
        assert_eq!(parse_currency_pair("101:10000:1"), None);
    }

    #[test]
    fn lazy_recovery_respects_cap_and_overcap() {
        assert_eq!(compute_time_recovery(10, 100, 1000, 2250, 600), (12, 2200));
        assert_eq!(
            compute_time_recovery(150, 100, 1000, 2250, 600),
            (150, 2250)
        );
        assert_eq!(compute_time_recovery(99, 100, 1000, 5000, 600), (100, 5000));
    }

    #[test]
    fn supply_deadline_bounded() {
        let next = next_supply_deadline(42, 1_700_000_000, 10, 30).unwrap();
        assert!((1_700_000_600..=1_700_001_800).contains(&next));
        assert!(next_supply_deadline(42, MAX_SUPPLY_DEADLINE, 10, 30).is_err());
    }
}
