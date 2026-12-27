use crate::DomainError;

pub const QUEST_STATUS_LOCKED: i32 = 0;
pub const QUEST_STATUS_IN_PROGRESS: i32 = 1;
pub const QUEST_STATUS_COMPLETED: i32 = 2;
pub const QUEST_STATUS_FINISH: i32 = 3;

pub fn apply_player_exp(
    mut level: u32,
    mut exp: u32,
    gain: u64,
    max_level: u32,
    need_exp: impl Fn(u32) -> Option<u32>,
) -> (u32, u32) {
    let mut total = u64::from(exp).saturating_add(gain);
    while level < max_level {
        let Some(req) = need_exp(level) else {
            break;
        };
        if req == 0 || total < u64::from(req) {
            break;
        }
        total -= u64::from(req);
        level += 1;
    }
    if level >= max_level {
        exp = 0;
    } else {
        exp = u32::try_from(total).unwrap_or(u32::MAX);
    }
    (level, exp)
}

pub fn validate_quest_accept(status: Option<i32>) -> Result<(), DomainError> {
    match status {
        None | Some(QUEST_STATUS_LOCKED) => Ok(()),
        Some(_) => Err(DomainError::AlreadyClaimed),
    }
}

pub fn validate_quest_claim(status: Option<i32>) -> Result<(), DomainError> {
    match status {
        Some(QUEST_STATUS_COMPLETED) => Ok(()),
        Some(QUEST_STATUS_FINISH) => Err(DomainError::AlreadyClaimed),
        _ => Err(DomainError::NotEligible),
    }
}

/// C05: Quotes daily-task point exchange across an escalating per-step cost ladder.
/// Returns `(steps_to_exchange, total_cost)` guaranteed to satisfy `total_cost <= points`.
pub fn quote_daily_exchange(
    points: i64,
    step_costs: &[i64],
    exchange_all: bool,
    left: u32,
) -> Result<(u32, i64), DomainError> {
    if left == 0 || step_costs.is_empty() {
        return Err(DomainError::InsufficientItems);
    }
    let first_cost = step_costs[0];
    if first_cost <= 0 || points < first_cost {
        return Err(DomainError::InsufficientItems);
    }
    if !exchange_all {
        return Ok((1, first_cost));
    }
    let max_steps = usize::try_from(left)
        .unwrap_or(usize::MAX)
        .min(step_costs.len());
    let mut total_cost = 0_i64;
    let mut steps = 0_u32;
    for &cost in step_costs.iter().take(max_steps) {
        if cost <= 0 {
            break;
        }
        let Some(next_total) = total_cost.checked_add(cost) else {
            break;
        };
        if next_total > points {
            break;
        }
        total_cost = next_total;
        steps = steps.saturating_add(1);
    }
    if steps == 0 {
        return Err(DomainError::InsufficientItems);
    }
    Ok((steps, total_cost))
}

pub fn validate_daily_exchange(
    points: i64,
    cost_per_step: i64,
    exchange_all: bool,
    left: u32,
) -> Result<u32, DomainError> {
    if cost_per_step <= 0 || left == 0 || points < cost_per_step {
        return Err(DomainError::InsufficientItems);
    }
    let max_affordable = u32::try_from(points / cost_per_step).unwrap_or(u32::MAX);
    let steps = if exchange_all {
        max_affordable.min(left)
    } else {
        1
    };
    if steps == 0 {
        return Err(DomainError::InsufficientItems);
    }
    Ok(steps)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventSlotCandidate {
    pub quest_id: u32,
    pub complete_count: u32,
    pub bonus_times: u32,
    pub flag_id: u32,
    pub battle_id: u32,
}

/// LocalRules::EventRotationV1 (L): picks the candidate with the fewest prior
/// completions, breaking ties by lowest quest ID.
pub fn select_next_event_candidate(
    candidates: &[EventSlotCandidate],
) -> Option<EventSlotCandidate> {
    candidates
        .iter()
        .copied()
        .min_by_key(|c| (c.complete_count, c.quest_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_exp_levels_up_and_caps() {
        let (lv, exp) = apply_player_exp(1, 100, 900, 50, |l| match l {
            1 => Some(375),
            2 => Some(500),
            3 => Some(625),
            _ => None,
        });
        assert_eq!((lv, exp), (3, 125));
    }

    #[test]
    fn daily_exchange_respects_balance_and_cap() {
        assert_eq!(validate_daily_exchange(200, 60, true, 5), Ok(3));
        assert_eq!(validate_daily_exchange(200, 60, false, 5), Ok(1));
        assert_eq!(
            validate_daily_exchange(50, 60, false, 5),
            Err(DomainError::InsufficientItems)
        );
    }

    #[test]
    fn c05_quote_daily_exchange_handles_escalating_cn_ladder() {
        let ladder = [60, 60, 60, 60, 80, 80];
        assert_eq!(quote_daily_exchange(239, &ladder, true, 6), Ok((3, 180)));
        assert_eq!(quote_daily_exchange(240, &ladder, true, 6), Ok((4, 240)));
        assert_eq!(quote_daily_exchange(299, &ladder, true, 6), Ok((4, 240)));
        assert_eq!(quote_daily_exchange(300, &ladder, true, 6), Ok((4, 240)));
        assert_eq!(quote_daily_exchange(319, &ladder, true, 6), Ok((4, 240)));
        assert_eq!(quote_daily_exchange(320, &ladder, true, 6), Ok((5, 320)));
        assert_eq!(
            quote_daily_exchange(139, &ladder[3..], true, 3),
            Ok((1, 60))
        );
        assert_eq!(
            quote_daily_exchange(140, &ladder[3..], true, 3),
            Ok((2, 140))
        );
    }

    #[test]
    fn event_rotation_v1_picks_fewest_completions_then_lowest_id() {
        let candidates = [
            EventSlotCandidate {
                quest_id: 301003,
                complete_count: 1,
                bonus_times: 0,
                flag_id: 3,
                battle_id: 30,
            },
            EventSlotCandidate {
                quest_id: 301002,
                complete_count: 0,
                bonus_times: 0,
                flag_id: 2,
                battle_id: 20,
            },
            EventSlotCandidate {
                quest_id: 301001,
                complete_count: 0,
                bonus_times: 0,
                flag_id: 1,
                battle_id: 10,
            },
        ];
        assert_eq!(
            select_next_event_candidate(&candidates).map(|c| c.quest_id),
            Some(301001)
        );
        assert_eq!(
            select_next_event_candidate(&candidates[..2]).map(|c| c.quest_id),
            Some(301002)
        );
        assert_eq!(select_next_event_candidate(&[]), None);
    }
}
