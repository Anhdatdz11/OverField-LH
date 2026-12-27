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

/// Deterministic draw number `index` of a seed.
fn draw(seed: u64, index: u64) -> u64 {
    let mut x = seed.wrapping_add((index + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn hits(seed: u64, index: u64, chance_bps: u32) -> bool {
    draw(seed, index) % 10_000 < u64::from(chance_bps)
}

/// What the learned skills change for one craft.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CraftBonus {
    pub success_bps: u32,
    /// Share of the materials saved.
    pub material_cut: f32,
    pub extra_product_bps: u32,
    pub return_bps: u32,
    pub return_count: u32,
    pub restore_energy: u32,
}

impl CraftBonus {
    /// The client shows and checks exactly this amount, so the rounding has to match.
    pub fn material_need(&self, count: u32) -> u32 {
        f64::from(count as f32 * (1.0 - self.material_cut)).ceil() as u32
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CraftOutcomeV1 {
    pub is_success: bool,
    /// Proficiency when no level quest pays for this craft.
    pub base_proficiency: u32,
    pub product_count: u32,
    pub skill_return_items: Vec<(u32, u32)>,
    pub is_lucky_return: bool,
}

/// `materials` are the amounts really consumed; no more than that can come back.
pub fn evaluate_craft_outcome_v1(
    success_prob_bps: u32,
    bonus: &CraftBonus,
    materials: &[(u32, u32)],
    entropy_seed: u64,
) -> CraftOutcomeV1 {
    if !hits(
        entropy_seed,
        0,
        success_prob_bps.saturating_add(bonus.success_bps),
    ) {
        return CraftOutcomeV1 {
            is_success: false,
            base_proficiency: 2,
            product_count: 0,
            skill_return_items: Vec::new(),
            is_lucky_return: false,
        };
    }
    let extra = hits(entropy_seed, 1, bonus.extra_product_bps);
    let mut returned: Vec<(u32, u32)> = Vec::new();
    if hits(entropy_seed, 2, bonus.return_bps) {
        let mut left = materials.to_vec();
        for unit in 0..u64::from(bonus.return_count) {
            let total: u64 = left.iter().map(|&(_, n)| u64::from(n)).sum();
            if total == 0 {
                break;
            }
            let mut pick = draw(entropy_seed, 3 + unit) % total;
            for (id, n) in &mut left {
                if pick < u64::from(*n) {
                    *n -= 1;
                    match returned.iter_mut().find(|(have, _)| have == id) {
                        Some((_, count)) => *count += 1,
                        None => returned.push((*id, 1)),
                    }
                    break;
                }
                pick -= u64::from(*n);
            }
        }
    }
    CraftOutcomeV1 {
        is_success: true,
        base_proficiency: 10,
        product_count: 1 + u32::from(extra),
        is_lucky_return: extra || !returned.is_empty(),
        skill_return_items: returned,
    }
}

/// What the learned skills change for one cast.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FishingBonus {
    pub success_bps: u32,
    pub extra_catch_bps: u32,
    pub time_cut: f32,
    /// Small, medium, large.
    pub size_bps: [u32; 3],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FishCandidate {
    pub item_id: u32,
    /// `1` small, `2` medium, `3` large; `0` for anything that is not a fish.
    pub size_type: u32,
    pub is_junk: bool,
    pub min_size: f32,
    pub max_size: f32,
}

impl FishCandidate {
    /// LocalRules::FishingResultV1 (L): the game data has no weights and no failed casts. Every
    /// candidate starts equal, "fishing success" makes junk rarer, and the size skills raise the
    /// share of their size.
    fn weight(&self, bonus: &FishingBonus) -> u64 {
        if self.is_junk {
            return u64::from(10_000_u32.saturating_sub(bonus.success_bps));
        }
        let size = (self.size_type as usize)
            .checked_sub(1)
            .and_then(|i| bonus.size_bps.get(i));
        10_000 + u64::from(size.copied().unwrap_or(0))
    }

    fn length(&self, entropy: u64) -> f32 {
        let span = f64::from((self.max_size - self.min_size).max(0.0));
        let share = (entropy % 10_001) as f64 / 10_000.0;
        ((f64::from(self.min_size) + span * share) * 10.0).round() as f32 / 10.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FishingCatch {
    pub fish: FishCandidate,
    /// One entry per fish caught.
    pub lengths: Vec<f32>,
    pub seconds: u32,
}

pub fn evaluate_fishing_cast_v1(
    candidates: &[FishCandidate],
    bonus: &FishingBonus,
    seed: u64,
) -> Option<FishingCatch> {
    let total: u64 = candidates.iter().map(|c| c.weight(bonus)).sum();
    if total == 0 {
        return None;
    }
    let mut pick = draw(seed, 0) % total;
    let fish = *candidates.iter().find(|c| {
        let weight = c.weight(bonus);
        if pick < weight {
            return true;
        }
        pick -= weight;
        false
    })?;
    let count = 1 + u64::from(hits(seed, 1, bonus.extra_catch_bps));
    let base = 5 + draw(seed, 2) % 8;
    Some(FishingCatch {
        fish,
        lengths: (0..count).map(|i| fish.length(draw(seed, 3 + i))).collect(),
        seconds: ((base as f32 * (1.0 - bonus.time_cut)).ceil() as u32).max(1),
    })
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

        assert!(!evaluate_treasure_dig_v1(500, 500));
        assert!(evaluate_treasure_dig_v1(500, 499));
        assert!(evaluate_treasure_dig_v1(1000, 999));
    }

    #[test]
    fn craft_success_adds_the_skill_rate_and_only_success_returns_anything() {
        let rate = |bonus: &CraftBonus| {
            (0..20_000)
                .filter(|&s| evaluate_craft_outcome_v1(7_000, bonus, &[(1, 3)], s).is_success)
                .count()
        };
        assert!((13_700..14_300).contains(&rate(&CraftBonus::default())));
        let skilled = CraftBonus {
            success_bps: 1_000,
            ..CraftBonus::default()
        };
        assert!((15_700..16_300).contains(&rate(&skilled)));
        let certain = CraftBonus {
            success_bps: 5_000,
            extra_product_bps: 10_000,
            return_bps: 10_000,
            return_count: 5,
            ..CraftBonus::default()
        };
        for seed in 0..500 {
            let out = evaluate_craft_outcome_v1(7_000, &certain, &[(1, 2), (2, 1)], seed);
            assert_eq!((out.is_success, out.product_count), (true, 2));
            let mut back = out.skill_return_items;
            back.sort_unstable();
            assert_eq!(back, [(1, 2), (2, 1)], "never more than was used");
            let failed = evaluate_craft_outcome_v1(
                0,
                &CraftBonus {
                    success_bps: 0,
                    ..certain
                },
                &[(1, 2)],
                seed,
            );
            assert!(!failed.is_success && failed.skill_return_items.is_empty());
        }
    }

    #[test]
    fn material_need_rounds_up_like_the_client() {
        let cut = |material_cut| CraftBonus {
            material_cut,
            ..CraftBonus::default()
        };
        assert_eq!(cut(0.0).material_need(7), 7);
        assert_eq!(cut(0.05).material_need(10), 10);
        assert_eq!(cut(0.1).material_need(10), 9);
        assert_eq!(cut(0.5).material_need(3), 2);
        assert_eq!(cut(0.5).material_need(1), 1);
    }

    #[test]
    fn fishing_uses_the_size_range_and_the_skills() {
        let fish = |item_id, size_type, is_junk| FishCandidate {
            item_id,
            size_type,
            is_junk,
            min_size: 45.0,
            max_size: 55.0,
        };
        let pool = [fish(1, 1, false), fish(2, 3, false), fish(3, 0, true)];
        let cast = |bonus: &FishingBonus| {
            (0..30_000)
                .map(|s| evaluate_fishing_cast_v1(&pool, bonus, s).unwrap())
                .collect::<Vec<_>>()
        };
        let plain = cast(&FishingBonus::default());
        assert!(plain.iter().all(|c| {
            c.lengths.len() == 1
                && (45.0..=55.0).contains(&c.lengths[0])
                && (5..=12).contains(&c.seconds)
        }));
        assert!(plain.iter().any(|c| c.lengths[0] < 46.0));
        assert!(plain.iter().any(|c| c.lengths[0] > 54.0));
        let share = |casts: &[FishingCatch], id| {
            casts.iter().filter(|c| c.fish.item_id == id).count() as f64 / casts.len() as f64
        };
        assert!((share(&plain, 1) - 0.333).abs() < 0.02);
        let skilled = cast(&FishingBonus {
            success_bps: 2_800,
            extra_catch_bps: 1_400,
            time_cut: 0.28,
            size_bps: [0, 0, 5_000],
        });
        assert!((share(&skilled, 2) - 1.5 / 3.22).abs() < 0.02);
        assert!((share(&skilled, 3) - 0.72 / 3.22).abs() < 0.02);
        assert!(skilled.iter().all(|c| (4..=9).contains(&c.seconds)));
        let doubles = skilled.iter().filter(|c| c.lengths.len() == 2).count();
        assert!((3_900..4_500).contains(&doubles));
        assert_eq!(
            evaluate_fishing_cast_v1(&[], &FishingBonus::default(), 1),
            None
        );
    }
}
