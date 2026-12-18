use crate::DomainError;

pub const LIFE_TYPE_MIN: i32 = 1;
pub const LIFE_TYPE_MAX: i32 = 6;

pub fn validate_life_type(life_type: i32) -> Result<u32, DomainError> {
    if !(LIFE_TYPE_MIN..=LIFE_TYPE_MAX).contains(&life_type) {
        return Err(DomainError::InvalidInput);
    }
    Ok(life_type as u32)
}

pub fn validate_life_level_up(
    cur_level: u32,
    cur_proficiency: u32,
    need_proficiency: u32,
) -> Result<(u32, u32), DomainError> {
    if cur_proficiency < need_proficiency {
        return Err(DomainError::NotEligible);
    }
    Ok((
        cur_level.saturating_add(1),
        cur_proficiency.saturating_sub(need_proficiency),
    ))
}

pub const TREASURE_DIG_PERMILLE_DENOM_V1: u32 = 1_000;

pub fn validate_life_skill_upgrade(
    cur_skill_level: u32,
    need_life_level: u32,
    cur_life_level: u32,
) -> Result<u32, DomainError> {
    if cur_life_level < need_life_level {
        return Err(DomainError::NotEligible);
    }
    Ok(cur_skill_level.saturating_add(1))
}

/// LocalRules::LifeSkillForceStudyV1 (L): 10 Starstone per commenced 30-minute block.
pub fn force_study_cost_v1(remaining_secs: i64) -> u32 {
    if remaining_secs <= 0 {
        return 0;
    }
    let blocks = (remaining_secs + 1_799) / 1_800;
    u32::try_from(blocks.saturating_mul(10)).unwrap_or(u32::MAX)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CraftOutcomeV1 {
    pub is_success: bool,
    pub proficiency_gain: u32,
    pub skill_return_items: Vec<(u32, u32)>,
    pub is_lucky_return: bool,
}

/// LocalRules::LifeCraftOutcomeV1 (L): uses catalog `successful_probability`
/// with bounded local campfire/effective-skill bonuses and deterministic seeded rolls.
pub fn evaluate_craft_outcome_v1(
    life_type: u32,
    success_prob_bps: u32,
    has_camp_fire: bool,
    effective_skill_levels: &[(u32, u32)],
    ingredients: &[(u32, u32)],
    entropy_seed: u64,
) -> CraftOutcomeV1 {
    let campfire_bps = if life_type == 1 && has_camp_fire {
        500_u32
    } else {
        0
    };
    let total_skill_lv: u32 = effective_skill_levels
        .iter()
        .map(|&(_, lv)| lv)
        .fold(0_u32, u32::saturating_add);
    let skill_bonus_bps = total_skill_lv.saturating_mul(100).min(1_500);
    let effective_bps = success_prob_bps
        .saturating_add(campfire_bps)
        .saturating_add(skill_bonus_bps)
        .min(10_000);
    let roll = (entropy_seed % 10_000) as u32;
    let is_success = effective_bps >= 10_000 || roll < effective_bps;
    let proficiency_gain = if is_success { 10 } else { 2 };

    let mut skill_return_items = Vec::new();
    let mut is_lucky_return = false;
    if total_skill_lv > 0
        && let Some(&(first_mat, first_cnt)) = ingredients.first()
        && first_mat != 0
        && first_cnt > 0
    {
        let return_bps = total_skill_lv.saturating_mul(300).min(3_000);
        let return_roll = (entropy_seed.rotate_right(17) % 10_000) as u32;
        if return_roll < return_bps {
            skill_return_items.push((first_mat, 1));
            is_lucky_return = true;
        }
    }

    CraftOutcomeV1 {
        is_success,
        proficiency_gain,
        skill_return_items,
        is_lucky_return,
    }
}

/// LocalRules::TreasureDigV1 (L): interprets Shovel `success_rate` over permille `[0..1000)`.
pub fn evaluate_treasure_dig_v1(success_rate: u32, entropy_seed: u64) -> bool {
    if success_rate >= TREASURE_DIG_PERMILLE_DENOM_V1 {
        return true;
    }
    ((entropy_seed % u64::from(TREASURE_DIG_PERMILLE_DENOM_V1)) as u32) < success_rate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn life_validation_checks_type_proficiency_and_force_study() {
        assert_eq!(validate_life_type(0), Err(DomainError::InvalidInput));
        assert_eq!(validate_life_type(7), Err(DomainError::InvalidInput));
        assert_eq!(validate_life_type(1), Ok(1));

        assert_eq!(
            validate_life_level_up(1, 900, 1000),
            Err(DomainError::NotEligible)
        );
        assert_eq!(validate_life_level_up(1, 1200, 1000), Ok((2, 200)));

        // Force-study accelerates time; it never bypasses profession level prereq.
        assert_eq!(
            validate_life_skill_upgrade(0, 3, 2),
            Err(DomainError::NotEligible)
        );
        assert_eq!(validate_life_skill_upgrade(0, 3, 3), Ok(1));
        assert_eq!(force_study_cost_v1(0), 0);
        assert_eq!(force_study_cost_v1(1), 10);
        assert_eq!(force_study_cost_v1(3600), 20);
        assert_eq!(force_study_cost_v1(3601), 30);

        let full = evaluate_craft_outcome_v1(1, 10_000, false, &[], &[(5011004, 2)], 9999);
        assert!(full.is_success);
        assert_eq!(full.proficiency_gain, 10);
        let fail = evaluate_craft_outcome_v1(1, 6_500, false, &[], &[(5011004, 2)], 9_999);
        assert!(!fail.is_success);
        assert_eq!(fail.proficiency_gain, 2);
        assert!(!evaluate_treasure_dig_v1(500, 500));
        assert!(evaluate_treasure_dig_v1(500, 499));
        assert!(evaluate_treasure_dig_v1(1000, 999));
    }
}
