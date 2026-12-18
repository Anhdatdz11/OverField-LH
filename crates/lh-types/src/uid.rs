use crate::PlayerLabel;
use std::collections::BTreeSet;

pub const OWNER_LABEL: PlayerLabel = PlayerLabel(8_150_155);
pub const DEV_FIRST: u32 = 8_150_156;
pub const DEV_LAST: u32 = 8_150_199;
pub const STANDARD_FIRST: u32 = 1_000_000;
pub const STANDARD_LAST: u32 = 99_999_999;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum UidTier {
    Owner = 1,
    DevTest = 2,
    Standard = 3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UidAllocationError {
    InvalidAssignment,
    Exhausted,
    EntropyUnavailable,
}

impl std::fmt::Display for UidAllocationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidAssignment => f.write_str("invalid UID assignment"),
            Self::Exhausted => f.write_str("UID tier exhausted"),
            Self::EntropyUnavailable => f.write_str("UID entropy unavailable"),
        }
    }
}

impl std::error::Error for UidAllocationError {}

/// Production implementations must use a cryptographically secure random source.
pub trait UidRandom {
    fn next_u32(&mut self) -> Result<u32, UidAllocationError>;
}

pub struct UidPolicy;

impl UidPolicy {
    pub fn validate(
        tier: UidTier,
        name: &str,
        label: PlayerLabel,
    ) -> Result<(), UidAllocationError> {
        let valid = match tier {
            UidTier::Owner => name == "AnhDat" && label == OWNER_LABEL,
            UidTier::DevTest => name != "AnhDat" && (DEV_FIRST..=DEV_LAST).contains(&label.0),
            UidTier::Standard => name != "AnhDat" && standard(label.0),
        };
        if valid {
            Ok(())
        } else {
            Err(UidAllocationError::InvalidAssignment)
        }
    }

    pub fn allocate(
        tier: UidTier,
        name: &str,
        occupied: &BTreeSet<PlayerLabel>,
        forbidden: &BTreeSet<PlayerLabel>,
        random: &mut impl UidRandom,
    ) -> Result<PlayerLabel, UidAllocationError> {
        if (tier == UidTier::Owner) != (name == "AnhDat") {
            return Err(UidAllocationError::InvalidAssignment);
        }
        match tier {
            UidTier::Owner => (!occupied.contains(&OWNER_LABEL))
                .then_some(OWNER_LABEL)
                .ok_or(UidAllocationError::Exhausted),
            UidTier::DevTest => (DEV_FIRST..=DEV_LAST)
                .map(PlayerLabel)
                .find(|label| !occupied.contains(label))
                .ok_or(UidAllocationError::Exhausted),
            UidTier::Standard => {
                let blocked: BTreeSet<_> = occupied
                    .union(forbidden)
                    .filter(|label| standard(label.0))
                    .map(|label| label.0)
                    .chain(OWNER_LABEL.0..=DEV_LAST)
                    .collect();
                random_free(STANDARD_FIRST, STANDARD_LAST, &blocked, random).map(PlayerLabel)
            }
        }
    }
}

fn standard(id: u32) -> bool {
    (STANDARD_FIRST..=STANDARD_LAST).contains(&id) && !(OWNER_LABEL.0..=DEV_LAST).contains(&id)
}

fn random_free(
    first: u32,
    last: u32,
    blocked: &BTreeSet<u32>,
    random: &mut impl UidRandom,
) -> Result<u32, UidAllocationError> {
    let blocked_count = u32::try_from(blocked.len()).expect("blocked labels fit in u32");
    let size = last - first + 1 - blocked_count;
    if size == 0 {
        return Err(UidAllocationError::Exhausted);
    }
    // Reject the incomplete lower residue interval before taking a modulus.
    let threshold = size.wrapping_neg() % size;
    let rank = loop {
        let draw = random.next_u32()?;
        if draw >= threshold {
            break draw % size;
        }
    };
    let mut candidate = first + rank;
    for &label in blocked {
        if label > candidate {
            break;
        }
        candidate += 1;
    }
    Ok(candidate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    struct Fixed(u32);

    impl UidRandom for Fixed {
        fn next_u32(&mut self) -> Result<u32, UidAllocationError> {
            Ok(self.0)
        }
    }

    proptest! {
        #[test]
        fn tier_acceptance_is_exclusive(label in prop_oneof![
            STANDARD_FIRST..=STANDARD_LAST, OWNER_LABEL.0..=DEV_LAST, any::<u32>()
        ]) {
            let label = PlayerLabel(label);
            let count = [(UidTier::Owner, "AnhDat"), (UidTier::DevTest, "Fixture"), (UidTier::Standard, "Fixture")]
                .into_iter().filter(|(tier, name)| UidPolicy::validate(*tier, name, label).is_ok()).count();
            prop_assert_eq!(count, usize::from((STANDARD_FIRST..=STANDARD_LAST).contains(&label.0)));
            prop_assert!(UidPolicy::validate(UidTier::Owner, "Fixture", label).is_err());
        }

        #[test]
        fn dev_pool_is_sequential_and_exhausts(used in 0..=44u32) {
            let occupied = (DEV_FIRST..DEV_FIRST + used).map(PlayerLabel).collect();
            let got = UidPolicy::allocate(UidTier::DevTest, "Fixture", &occupied, &BTreeSet::new(), &mut Fixed(u32::MAX));
            let expected = if used == 44 { Err(UidAllocationError::Exhausted) } else { Ok(PlayerLabel(DEV_FIRST + used)) };
            prop_assert_eq!(got, expected);
        }

        #[test]
        fn standard_skips_collisions_and_forbidden(draw in 100_000_000..=u32::MAX) {
            let baseline = UidPolicy::allocate(UidTier::Standard, "Fixture", &BTreeSet::new(), &BTreeSet::new(), &mut Fixed(draw)).unwrap();
            let occupied = BTreeSet::from([baseline]);
            let next = UidPolicy::allocate(UidTier::Standard, "Fixture", &occupied, &BTreeSet::from([OWNER_LABEL]), &mut Fixed(draw)).unwrap();
            prop_assert_ne!(next, baseline);
            prop_assert_ne!(UidPolicy::allocate(UidTier::Standard, "Fixture", &BTreeSet::new(), &occupied, &mut Fixed(draw)).unwrap(), baseline);
            prop_assert!(standard(next.0));
        }

        #[test]
        fn free_rank_matches_reference_and_exhaustion(mask in prop_oneof![Just(u16::MAX), any::<u16>()], draw in 16..=u32::MAX) {
            let blocked: BTreeSet<_> = (0..16).filter(|&bit| mask & (1 << bit) != 0).map(|bit| 100 + bit).collect();
            let free: Vec<_> = (100..116).filter(|label| !blocked.contains(label)).collect();
            let got = random_free(100, 115, &blocked, &mut Fixed(draw));
            let expected = if free.is_empty() { Err(UidAllocationError::Exhausted) } else { Ok(free[draw as usize % free.len()]) };
            prop_assert_eq!(got, expected);
        }
    }

    #[test]
    fn owner_is_pinned_and_never_reallocated() {
        let alloc = |name, occupied: &BTreeSet<_>| {
            UidPolicy::allocate(
                UidTier::Owner,
                name,
                occupied,
                &BTreeSet::new(),
                &mut Fixed(0),
            )
        };
        assert_eq!(alloc("AnhDat", &BTreeSet::new()), Ok(OWNER_LABEL));
        assert_eq!(
            alloc("Fixture", &BTreeSet::new()),
            Err(UidAllocationError::InvalidAssignment)
        );
        assert_eq!(
            alloc("AnhDat", &BTreeSet::from([OWNER_LABEL])),
            Err(UidAllocationError::Exhausted)
        );
    }
}
