use crate::DomainError;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DungeonPhase {
    #[default]
    #[serde(alias = "ready", alias = "")]
    Entered,
    Fighting,
    #[serde(alias = "switch")]
    Switching,
    Ended,
    Cleared,
    Exited,
}

/// C04: Explicit per-mode dungeon clear policy separating timed Abyss validation
/// from legacy client-simulated modes where clients do not emit `DungeonOperateReq`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DungeonClearPolicy {
    TwoTeamTimed,
    SingleTeamTimed,
    ClientSimulatedLegacy,
}

impl DungeonPhase {
    pub fn end(self, needs_switch: bool) -> Result<Self, DomainError> {
        if self != Self::Fighting {
            return Err(DomainError::NotEligible);
        }
        Ok(if needs_switch {
            Self::Switching
        } else {
            Self::Ended
        })
    }

    pub fn can_clear_with_policy(self, policy: DungeonClearPolicy, part: u8) -> bool {
        match policy {
            DungeonClearPolicy::TwoTeamTimed => part == 1 && self == Self::Ended,
            DungeonClearPolicy::SingleTeamTimed => matches!(self, Self::Fighting | Self::Ended),
            DungeonClearPolicy::ClientSimulatedLegacy => {
                matches!(self, Self::Entered | Self::Fighting | Self::Ended)
            }
        }
    }

    pub fn can_clear(self, two_team: bool, part: u8) -> bool {
        let policy = if two_team {
            DungeonClearPolicy::TwoTeamTimed
        } else {
            DungeonClearPolicy::ClientSimulatedLegacy
        };
        self.can_clear_with_policy(policy, part)
    }

    pub fn can_change_vitals(self) -> bool {
        matches!(self, Self::Entered | Self::Fighting)
    }

    pub fn can_record_monster_dead(self) -> bool {
        matches!(self, Self::Entered | Self::Fighting | Self::Ended)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BossRushPhase {
    #[default]
    Idle,
    Selected,
    TeamCommitted,
    Fighting,
}

pub fn validate_boss_result(
    damage: u64,
    win: bool,
    hp: u64,
    duration: lh_types::DurationMs,
) -> Result<(), DomainError> {
    if duration.0 == 0 || hp == 0 || damage > hp || win != (damage == hp) {
        return Err(DomainError::InvalidInput);
    }
    Ok(())
}

pub const BATTLE_STATE_START: i32 = 0;
pub const BATTLE_STATE_FINISH: i32 = 1;
pub const BATTLE_STATE_RESET: i32 = 2;
pub const BATTLE_STATE_FAIL: i32 = 3;
pub const BATTLE_STATE_CLOSE: i32 = 4;

pub fn validate_battle_transition(prev: Option<i32>, next: i32) -> Result<(), DomainError> {
    if !(BATTLE_STATE_START..=BATTLE_STATE_CLOSE).contains(&next) {
        return Err(DomainError::InvalidInput);
    }
    if prev == Some(BATTLE_STATE_FINISH) && next == BATTLE_STATE_FINISH {
        return Err(DomainError::AlreadyClaimed);
    }
    Ok(())
}

pub fn validate_challenge_transition(prev: Option<i32>, next: i32) -> Result<(), DomainError> {
    if !(BATTLE_STATE_START..=BATTLE_STATE_CLOSE).contains(&next) {
        return Err(DomainError::InvalidInput);
    }
    if next == BATTLE_STATE_FINISH {
        if prev == Some(BATTLE_STATE_FINISH) {
            return Err(DomainError::AlreadyClaimed);
        }
        if prev != Some(BATTLE_STATE_START) {
            return Err(DomainError::NotEligible);
        }
    }
    Ok(())
}

pub fn compute_dungeon_stars(elapsed_secs: u64, timers: [u32; 3]) -> u32 {
    if timers == [0, 0, 0] {
        return 0;
    }
    let mut stars = 1;
    if timers[2] > 0 && elapsed_secs <= u64::from(timers[2]) {
        stars = 3;
    } else if timers[1] > 0 && elapsed_secs <= u64::from(timers[1]) {
        stars = 2;
    } else if timers[0] > 0 && elapsed_secs <= u64::from(timers[0]) {
        stars = 1;
    }
    stars
}

pub fn compute_dungeon_stars_ms(elapsed_ms: u64, timers_secs: [u32; 3]) -> u32 {
    if timers_secs == [0, 0, 0] {
        return 0;
    }
    for (idx, &sec) in timers_secs.iter().enumerate().rev() {
        if sec > 0 && elapsed_ms <= u64::from(sec).saturating_mul(1_000) {
            return (idx as u32) + 1;
        }
    }
    0
}

pub fn compute_boss_rush_score(damage_hp: u64, max_hp: u64, win: bool) -> u64 {
    let cap = max_hp.max(1);
    let clamped = damage_hp.min(cap);
    if win { cap } else { clamped }
}

pub fn validate_boss_rush_stage_team(
    characters: &[u32],
    owned: &BTreeSet<u32>,
    used_elsewhere: &BTreeSet<u32>,
) -> Result<Vec<u32>, DomainError> {
    let mut seen = BTreeSet::new();
    let mut clean = Vec::new();
    for &cid in characters {
        if cid == 0 {
            continue;
        }
        if !owned.contains(&cid) || used_elsewhere.contains(&cid) || !seen.insert(cid) {
            return Err(DomainError::NotEligible);
        }
        clean.push(cid);
    }
    if clean.is_empty() || clean.len() > 3 {
        return Err(DomainError::InvalidInput);
    }
    Ok(clean)
}

pub fn validate_abyss_team(ids: [u32; 3], owned: &BTreeSet<u32>) -> Result<Vec<u32>, DomainError> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for cid in ids {
        if cid == 0 {
            continue;
        }
        if !owned.contains(&cid) || !seen.insert(cid) {
            return Err(DomainError::InvalidInput);
        }
        out.push(cid);
    }
    if out.is_empty() {
        return Err(DomainError::InvalidInput);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dungeon_stars_and_boss_rush_team_rules() {
        assert_eq!(compute_dungeon_stars(30, [90, 60, 40]), 3);
        assert_eq!(compute_dungeon_stars(55, [90, 60, 40]), 2);
        assert_eq!(compute_dungeon_stars(85, [90, 60, 40]), 1);
        assert_eq!(compute_dungeon_stars_ms(100_000, [200, 150, 100]), 3);
        assert_eq!(compute_dungeon_stars_ms(100_001, [200, 150, 100]), 2);
        assert_eq!(compute_dungeon_stars_ms(150_000, [200, 150, 100]), 2);
        assert_eq!(compute_dungeon_stars_ms(200_000, [200, 150, 100]), 1);
        assert_eq!(compute_dungeon_stars_ms(200_001, [200, 150, 100]), 0);
        assert_eq!(compute_dungeon_stars_ms(999_999, [0, 0, 0]), 0);
        assert_eq!(compute_dungeon_stars(999_999, [0, 0, 0]), 0);
        assert_eq!(compute_boss_rush_score(999_999, 500_000, false), 500_000);
        assert_eq!(compute_boss_rush_score(100, 500_000, true), 500_000);

        let owned: BTreeSet<u32> = [101, 102, 103].into_iter().collect();
        let locked: BTreeSet<u32> = [102].into_iter().collect();
        assert_eq!(
            validate_boss_rush_stage_team(&[101, 102], &owned, &locked),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_boss_rush_stage_team(&[101, 103], &owned, &locked).unwrap(),
            vec![101, 103]
        );
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    use lh_types::{CombatTick, DurationMs};

    #[test]
    fn dungeon_phases_and_boss_result_are_bounded() {
        use DungeonPhase::*;
        assert_eq!(Fighting.end(true), Ok(Switching));
        assert_eq!(Fighting.end(false), Ok(Ended));
        for stopped in [Entered, Switching, Ended, Cleared, Exited] {
            assert!(stopped.end(false).is_err());
        }
        assert!(!Ended.can_clear(true, 0));
        assert!(Ended.can_clear(true, 1));
        assert!(!Cleared.can_clear(false, 1));
        assert_eq!(
            CombatTick {
                clock_id: 9,
                millis: 7
            }
            .duration_since(CombatTick {
                clock_id: 8,
                millis: 2
            }),
            None
        );
        assert!(validate_boss_result(2_600_001, true, 2_600_000, DurationMs(500)).is_err());
        assert!(validate_boss_result(2_600_000, true, 2_600_000, DurationMs(0)).is_err());
        assert!(validate_boss_result(2_599_999, true, 2_600_000, DurationMs(500)).is_err());
        assert!(validate_boss_result(2_600_000, true, 2_600_000, DurationMs(500)).is_ok());
    }

    #[test]
    fn challenge_transition_requires_active_start_before_finish() {
        assert_eq!(
            validate_challenge_transition(None, BATTLE_STATE_START),
            Ok(())
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_START), BATTLE_STATE_FINISH),
            Ok(())
        );
        assert_eq!(
            validate_challenge_transition(None, BATTLE_STATE_FINISH),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_CLOSE), BATTLE_STATE_FINISH),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_FAIL), BATTLE_STATE_FINISH),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_RESET), BATTLE_STATE_FINISH),
            Err(DomainError::NotEligible)
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_FINISH), BATTLE_STATE_FINISH),
            Err(DomainError::AlreadyClaimed)
        );
        assert_eq!(
            validate_challenge_transition(Some(BATTLE_STATE_CLOSE), BATTLE_STATE_START),
            Ok(())
        );
    }
}
