//! Effects of eaten food.
//!
//! Which effect a food has and how long it lasts comes from `Cooking.cook_affect`. The client keeps
//! running effects by `new_cook_food_affect_type` (`TeamLifeBuffData`), so each group holds one.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoodEffect {
    pub buff_id: u32,
    pub group: u32,
    /// Unix seconds.
    pub ends_at: i64,
}

/// Seconds an effect lasts with the learned cooking skill "吃货", whose bonus is a share of 1.
pub fn food_effect_seconds(seconds: i64, bonus_bps: u32) -> i64 {
    seconds.saturating_mul(10_000 + i64::from(bonus_bps)) / 10_000
}

/// Starts an effect and returns the one it takes the place of.
///
/// Eating the same food again starts its time anew.
pub fn start_food_effect(
    running: &mut Vec<FoodEffect>,
    eaten: FoodEffect,
    now: i64,
) -> Option<FoodEffect> {
    running.retain(|effect| effect.ends_at > now);
    let replaced = running
        .iter()
        .position(|effect| effect.group == eaten.group)
        .map(|index| running.remove(index))
        .filter(|effect| effect.buff_id != eaten.buff_id);
    running.push(eaten);
    replaced
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effect(buff_id: u32, group: u32, ends_at: i64) -> FoodEffect {
        FoodEffect {
            buff_id,
            group,
            ends_at,
        }
    }

    #[test]
    fn a_group_holds_one_effect() {
        let mut running = Vec::new();
        assert_eq!(start_food_effect(&mut running, effect(1, 2, 900), 0), None);
        assert_eq!(start_food_effect(&mut running, effect(9, 3, 950), 50), None);
        assert_eq!(
            start_food_effect(&mut running, effect(1, 2, 1_000), 100),
            None,
            "the same food only starts its time anew"
        );
        assert_eq!(
            start_food_effect(&mut running, effect(5, 2, 1_100), 200),
            Some(effect(1, 2, 1_000))
        );
        assert_eq!(running, [effect(9, 3, 950), effect(5, 2, 1_100)]);
    }

    #[test]
    fn ended_effects_are_forgotten() {
        let mut running = vec![effect(1, 2, 900)];
        assert_eq!(
            start_food_effect(&mut running, effect(5, 2, 1_800), 900),
            None
        );
        assert_eq!(running, [effect(5, 2, 1_800)]);
    }

    #[test]
    fn the_skill_makes_effects_longer() {
        assert_eq!(food_effect_seconds(900, 0), 900);
        assert_eq!(food_effect_seconds(900, 5_500), 1_395);
    }
}
