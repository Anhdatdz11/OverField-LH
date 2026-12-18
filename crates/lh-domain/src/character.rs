use crate::DomainError;
use std::collections::BTreeSet;

/// Advances character level & exp without exceeding `max_level` or `player_level` caps.
/// Returns `(new_level, new_exp, gold_cost)`.
pub fn apply_character_exp(
    mut level: u32,
    mut exp: u32,
    max_level: u32,
    player_level: u32,
    gain: u64,
    tier_fn: impl Fn(u32) -> Option<(u32, u32, f64)>,
) -> Result<(u32, u32, i64), DomainError> {
    if gain == 0 {
        return Err(DomainError::InvalidInput);
    }
    if level >= max_level {
        return Err(DomainError::MaxLevelReached);
    }
    let mut total = u64::from(exp).saturating_add(gain);
    let mut exp_to_coin = 0.0_f64;
    let mut consumed_exp = 0_u64;
    while level < max_level {
        let (need_player_lv, need_exp, ratio) = tier_fn(level).ok_or(DomainError::MissingConfig)?;
        if player_level < need_player_lv {
            if consumed_exp == 0 {
                return Err(DomainError::NotEligible);
            }
            break;
        }
        exp_to_coin = ratio;
        if need_exp == 0 || total < u64::from(need_exp) {
            break;
        }
        total -= u64::from(need_exp);
        consumed_exp = consumed_exp.saturating_add(u64::from(need_exp));
        level += 1;
    }
    let remaining_gain = if level >= max_level {
        0
    } else {
        u32::try_from(total).unwrap_or(u32::MAX)
    };
    let effective_gain = gain.saturating_sub(if level >= max_level { total } else { 0 });
    let gold_cost = (effective_gain as f64 * exp_to_coin).floor().max(0.0) as i64;
    exp = remaining_gain;
    Ok((level, exp, gold_cost))
}

pub fn validate_team(chars: [u32; 3], owned: &BTreeSet<u32>) -> Result<Vec<u32>, DomainError> {
    let mut result = Vec::with_capacity(3);
    let mut seen = BTreeSet::new();
    for id in chars {
        if id == 0 {
            continue;
        }
        if !owned.contains(&id) {
            return Err(DomainError::CharacterNotFound);
        }
        if !seen.insert(id) {
            return Err(DomainError::DuplicateItem);
        }
        result.push(id);
    }
    if result.is_empty() {
        return Err(DomainError::InvalidInput);
    }
    Ok(result)
}

pub fn validate_disassemble_batch(
    weapon_ids: &[u32],
    armor_ids: &[u32],
    max_count: usize,
) -> Result<(), DomainError> {
    let total = weapon_ids.len().saturating_add(armor_ids.len());
    if total == 0 || total > max_count {
        return Err(DomainError::InvalidInput);
    }
    let mut seen = BTreeSet::new();
    for &id in weapon_ids.iter().chain(armor_ids.iter()) {
        if id == 0 || !seen.insert(id) {
            return Err(DomainError::DuplicateItem);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_exp_and_team_validation() {
        let (lv, exp, gold) = apply_character_exp(1, 0, 20, 10, 2500, |l| match l {
            1 => Some((1, 1000, 0.02)),
            2 => Some((1, 1340, 0.02)),
            3 => Some((1, 1720, 0.02)),
            _ => None,
        })
        .unwrap();
        assert_eq!((lv, exp, gold), (3, 160, 50));

        let owned = BTreeSet::from([101001, 101002]);
        assert_eq!(
            validate_team([101001, 0, 101002], &owned),
            Ok(vec![101001, 101002])
        );
        assert_eq!(
            validate_team([101001, 101001, 0], &owned),
            Err(DomainError::DuplicateItem)
        );
        assert_eq!(
            validate_team([0, 0, 0], &owned),
            Err(DomainError::InvalidInput)
        );
    }
}
