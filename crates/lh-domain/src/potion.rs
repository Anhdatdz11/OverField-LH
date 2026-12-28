//! Potions that change how the player is shown: `Agentia`, item tag 29.
//!
//! `Item.relate_i_d` of 471, 481 and 491 names the effect in `GlobalBuff`; 482 to 485 and 492 to 495
//! are the same two potions with a longer time. No table holds the times. They are the ones the
//! potions promise in their own names (`string_item_text`): 10 minutes, then 1, 3, 7, 30 and 15 days.

use crate::food::FoodEffect;

const DAY: i64 = 86_400;

/// The effect of a potion and its length in seconds.
pub fn potion_effect(item_id: u32) -> Option<(u32, i64)> {
    let long = |index: u32| [1, 3, 7, 30, 15].get(index as usize).map(|days| days * DAY);
    match item_id {
        471 => Some((471, 600)),
        481..=485 => Some((481, long(item_id - 481)?)),
        491..=495 => Some((491, long(item_id - 491)?)),
        _ => None,
    }
}

/// Drinks `count` potions. Time left of the same effect stays, so each potion gives the time its
/// name promises.
pub fn drink_potion(
    running: &mut Vec<FoodEffect>,
    item_id: u32,
    count: u32,
    now: i64,
) -> Option<FoodEffect> {
    let (buff_id, seconds) = potion_effect(item_id)?;
    running.retain(|effect| effect.ends_at > now);
    let from = running
        .iter()
        .position(|effect| effect.buff_id == buff_id)
        .map_or(now, |index| running.remove(index).ends_at);
    let drunk = FoodEffect {
        buff_id,
        group: buff_id,
        ends_at: from.saturating_add(seconds.saturating_mul(i64::from(count))),
    };
    running.push(drunk);
    Some(drunk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn potions_last_as_long_as_their_names_say() {
        assert_eq!(potion_effect(471), Some((471, 600)));
        assert_eq!(potion_effect(481), Some((481, DAY)));
        assert_eq!(potion_effect(484), Some((481, 30 * DAY)));
        assert_eq!(potion_effect(485), Some((481, 15 * DAY)));
        assert_eq!(potion_effect(493), Some((491, 7 * DAY)));
        assert_eq!(potion_effect(486), None);
        assert_eq!(potion_effect(470), None);
    }

    #[test]
    fn a_second_potion_adds_its_time() {
        let mut running = Vec::new();
        let first = drink_potion(&mut running, 471, 1, 1_000).unwrap();
        assert_eq!(first.ends_at, 1_600);
        assert_eq!(
            drink_potion(&mut running, 471, 2, 1_100).unwrap().ends_at,
            2_800
        );
        drink_potion(&mut running, 481, 1, 1_100).unwrap();
        assert_eq!(running.len(), 2, "different effects run side by side");
        assert_eq!(
            drink_potion(&mut running, 471, 1, 5_000).unwrap().ends_at,
            5_600,
            "time that ran out is not added"
        );
        assert_eq!(drink_potion(&mut running, 131, 1, 5_000), None);
    }
}
