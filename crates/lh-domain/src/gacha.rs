use crate::DomainError;

pub const PITY_KEY_LIMITED_CHAR: u32 = 3_000_000;
pub const PITY_KEY_LIMITED_POSTER: u32 = 4_000_000;
/// LocalRules Gacha V1 (L). Rate and shared-family choices are local policy.
pub struct LocalRules;

impl LocalRules {
    pub const SSR_CAP_V1: u32 = 70;
    pub const SR_CAP_V1: u32 = 10;
    pub const SSR_BPS_V1: u32 = 100;
    pub const FEATURED_BPS_V1: u32 = 5_000;
    pub const ALT_SR_TAG_ROLL_V1: std::ops::Range<u32> = 700..780;

    pub const fn sr_bps_v1(limited_tag: bool) -> u32 {
        if limited_tag { 600 } else { 900 }
    }

    pub const fn pity_key_v1(gacha_id: u32, ui_gacha_type: u32) -> u32 {
        match ui_gacha_type {
            3 => PITY_KEY_LIMITED_CHAR,
            4 => PITY_KEY_LIMITED_POSTER,
            _ => gacha_id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GachaMechanism {
    NoviceDiscount,
    StandardCharacter,
    LimitedCharacter,
    PosterGacha,
    SpecialPool,
    NoviceSelector,
}

impl GachaMechanism {
    pub const fn from_ui_type(ui_gacha_type: u32) -> Self {
        match ui_gacha_type {
            1 => Self::NoviceDiscount,
            2 => Self::StandardCharacter,
            3 => Self::LimitedCharacter,
            4 => Self::PosterGacha,
            6 => Self::NoviceSelector,
            _ => Self::SpecialPool,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GachaTier {
    Common,
    Sr,
    Ssr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaDrawOutcome {
    pub tier: GachaTier,
    pub next_ssr_pity: u32,
    pub next_sr_pity: u32,
    pub next_big_guarantee: bool,
    pub won_featured: bool,
}

pub const fn shared_pity_key(gacha_id: u32, ui_gacha_type: u32) -> u32 {
    LocalRules::pity_key_v1(gacha_id, ui_gacha_type)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GachaDrawInput {
    pub cur_ssr_pity: u32,
    pub cur_sr_pity: u32,
    pub big_guarantee_active: bool,
    pub ssr_cap: u32,
    pub sr_cap: u32,
    pub roll_bps: u32,
    pub ssr_bps: u32,
    pub sr_bps: u32,
    pub featured_roll_bps: u32,
}

/// Evaluates one draw step strictly enforcing `cur_pity + 1 >= ssr_cap` (off-by-one fix)
/// and independent 10-pull SR guarantee (`cur_sr_pity + 1 >= sr_cap`).
pub fn draw_step(input: GachaDrawInput) -> GachaDrawOutcome {
    draw_step_with_hard_up(input, false)
}

/// Evaluates one draw step where Limited/Poster/NoviceSelector hard pity (`cur_ssr_pity + 1 >= ssr_cap`)
/// guarantees the featured UP target when `hard_pity_guarantees_featured` is enabled.
///
/// The rules those banners print in the game (`String_Simplified.string_gacha`) say that each SSR
/// has a 50% chance of being the featured one, that the featured one is certain within 70 draws,
/// and that the count goes back to zero when the featured one is drawn. So another SSR keeps the
/// count running. The rules promise nothing about the SSR after it, so no new guarantee is given;
/// one a save still holds from before W6.2.1 is honoured once.
pub fn draw_step_with_hard_up(
    input: GachaDrawInput,
    hard_pity_guarantees_featured: bool,
) -> GachaDrawOutcome {
    let ssr_cap = input.ssr_cap.max(1);
    let sr_cap = input.sr_cap.max(1);
    let hard_ssr = input.cur_ssr_pity.saturating_add(1) >= ssr_cap;
    let hit_ssr = hard_ssr || input.roll_bps < input.ssr_bps;
    if hit_ssr {
        let won_featured = (hard_pity_guarantees_featured && hard_ssr)
            || input.big_guarantee_active
            || input.featured_roll_bps < LocalRules::FEATURED_BPS_V1;
        return GachaDrawOutcome {
            tier: GachaTier::Ssr,
            next_ssr_pity: if hard_pity_guarantees_featured && !won_featured {
                input.cur_ssr_pity.saturating_add(1)
            } else {
                0
            },
            next_sr_pity: 0,
            next_big_guarantee: false,
            won_featured,
        };
    }
    let hit_sr = input.cur_sr_pity.saturating_add(1) >= sr_cap
        || input.roll_bps < input.ssr_bps.saturating_add(input.sr_bps);
    if hit_sr {
        return GachaDrawOutcome {
            tier: GachaTier::Sr,
            next_ssr_pity: input.cur_ssr_pity.saturating_add(1),
            next_sr_pity: 0,
            next_big_guarantee: input.big_guarantee_active,
            won_featured: false,
        };
    }
    GachaDrawOutcome {
        tier: GachaTier::Common,
        next_ssr_pity: input.cur_ssr_pity.saturating_add(1),
        next_sr_pity: input.cur_sr_pity.saturating_add(1),
        next_big_guarantee: input.big_guarantee_active,
        won_featured: false,
    }
}

pub fn validate_full_pick(
    total_draws: u32,
    optional_num: u32,
    already_claimed: bool,
) -> Result<(), DomainError> {
    if already_claimed {
        return Err(DomainError::AlreadyClaimed);
    }
    if optional_num == 0 || total_draws < optional_num {
        return Err(DomainError::NotEligible);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_pity_and_exact_cap_offset_trigger_at_cur_plus_one() {
        assert_eq!(shared_pity_key(903_000, 3), 3_000_000);
        assert_eq!(shared_pity_key(3_021, 3), 3_000_000);
        assert_eq!(shared_pity_key(5_001, 4), 4_000_000);
        assert_eq!(shared_pity_key(1_000, 1), 1_000);

        // At cur_pity = 68 (69th draw), no SSR on high roll; at cur_pity = 69 (70th draw), guarantees SSR
        let draw_69 = draw_step(GachaDrawInput {
            cur_ssr_pity: 68,
            cur_sr_pity: 0,
            big_guarantee_active: false,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9_999,
            ssr_bps: 60,
            sr_bps: 510,
            featured_roll_bps: 5_000,
        });
        assert_eq!(draw_69.tier, GachaTier::Common);
        assert_eq!(draw_69.next_ssr_pity, 69);

        let draw_70 = draw_step(GachaDrawInput {
            cur_ssr_pity: 69,
            cur_sr_pity: 9,
            big_guarantee_active: false,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9_999,
            ssr_bps: 60,
            sr_bps: 510,
            featured_roll_bps: 8_000,
        });
        assert_eq!(draw_70.tier, GachaTier::Ssr);
        assert_eq!(draw_70.next_ssr_pity, 0);
        assert!(!draw_70.won_featured);
        assert!(!draw_70.next_big_guarantee);

        // With a guarantee kept from an older save, next SSR wins featured unconditionally
        let draw_guaranteed = draw_step(GachaDrawInput {
            cur_ssr_pity: 69,
            cur_sr_pity: 0,
            big_guarantee_active: true,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9_999,
            ssr_bps: 60,
            sr_bps: 510,
            featured_roll_bps: 9_999,
        });
        assert!(draw_guaranteed.won_featured);
        assert!(!draw_guaranteed.next_big_guarantee);

        // Independent 10-pull SR guarantee at cur_sr_pity = 9
        let sr = draw_step(GachaDrawInput {
            cur_ssr_pity: 5,
            cur_sr_pity: 9,
            big_guarantee_active: false,
            ssr_cap: 70,
            sr_cap: 10,
            roll_bps: 9_999,
            ssr_bps: 60,
            sr_bps: 510,
            featured_roll_bps: 5_000,
        });
        assert_eq!(sr.tier, GachaTier::Sr);
        assert_eq!(sr.next_sr_pity, 0);
        assert_eq!(sr.next_ssr_pity, 6);
    }

    /// What a limited banner prints in the game: at most 70 draws to the limited item, however many
    /// other SSRs come before it, and only the limited item starts the count again.
    #[test]
    fn a_lost_half_keeps_the_count_of_a_limited_banner() {
        let draw = |count, kept_guarantee, roll_bps, featured_roll_bps| {
            draw_step_with_hard_up(
                GachaDrawInput {
                    cur_ssr_pity: count,
                    cur_sr_pity: 0,
                    big_guarantee_active: kept_guarantee,
                    ssr_cap: 70,
                    sr_cap: 10,
                    roll_bps,
                    ssr_bps: 100,
                    sr_bps: 600,
                    featured_roll_bps,
                },
                true,
            )
        };
        // The worst luck there is: every draw before the last is another SSR.
        let mut count = 0;
        for drawn in 1..70 {
            let out = draw(count, false, 0, 9_999);
            assert_eq!((out.tier, out.won_featured), (GachaTier::Ssr, false));
            assert_eq!((out.next_ssr_pity, out.next_big_guarantee), (drawn, false));
            count = out.next_ssr_pity;
        }
        let last = draw(count, false, 9_999, 9_999);
        assert_eq!((last.tier, last.won_featured), (GachaTier::Ssr, true));
        assert_eq!(last.next_ssr_pity, 0);

        // The SSR after a lost one is an even chance again.
        assert!(draw(11, false, 0, 4_999).won_featured);
        assert!(!draw(11, false, 0, 5_000).won_featured);

        // A guarantee from an older save waits for the next SSR, and is used up by it.
        let waiting = draw(3, true, 9_999, 9_999);
        assert_eq!(
            (waiting.next_ssr_pity, waiting.next_big_guarantee),
            (4, true)
        );
        let used = draw(4, true, 0, 9_999);
        assert!(used.won_featured);
        assert_eq!((used.next_ssr_pity, used.next_big_guarantee), (0, false));
    }

    #[test]
    fn full_pick_requires_threshold_and_single_claim() {
        assert_eq!(
            validate_full_pick(299, 300, false),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_full_pick(300, 300, true),
            Err(DomainError::AlreadyClaimed)
        );
        assert_eq!(validate_full_pick(300, 300, false), Ok(()));
    }
}
