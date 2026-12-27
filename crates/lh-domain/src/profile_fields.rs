use crate::DomainError;

pub const fn is_unlock_config_id(id: u32) -> bool {
    id >= 100_000_000 && id <= 101_000_005
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PlayerTags(u32);

impl PlayerTags {
    pub const IS_GM: u32 = 0x04;

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits & Self::IS_GM)
    }

    pub const fn bits(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HideFlags(u32);

impl HideFlags {
    pub const ACCOUNT_TYPE: u32 = 1;
    pub const SIGN: u32 = 2;
    pub const ABYSS_RANK: u32 = 4;
    const MASK: u32 = Self::ACCOUNT_TYPE | Self::SIGN | Self::ABYSS_RANK;

    pub const fn from_bits(bits: u32) -> Self {
        Self(bits & Self::MASK)
    }
    pub const fn bits(self) -> u32 {
        self.0
    }

    pub fn toggle(self, flag: u32) -> Result<Self, DomainError> {
        match flag {
            Self::ACCOUNT_TYPE | Self::SIGN | Self::ABYSS_RANK => Ok(Self(self.0 ^ flag)),
            _ => Err(DomainError::InvalidHideFlag),
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct Birthday(String);

impl Birthday {
    /// Empty means a rename-only request. It never replaces a saved date.
    pub fn from_request(value: String, current_year: u32) -> Result<Option<Self>, DomainError> {
        if value.is_empty() {
            return Ok(None);
        }
        if let [year, month, day] = value.split('-').collect::<Vec<_>>().as_slice()
            && let (Some(year), Some(month), Some(day)) =
                (digits(year, 4), digits(month, 2), digits(day, 2))
            && (1900..=current_year).contains(&year)
            && valid_day(Some(year), month, day)
        {
            return Ok(Some(Self(value)));
        }
        Err(DomainError::InvalidBirthday)
    }

    /// A canonical month/day belongs in the save verbatim, without a fabricated year.
    pub fn from_source(value: String) -> Result<String, DomainError> {
        if value.is_empty() {
            return Ok(value);
        }
        if let Some((month, day)) = value.split_once('-')
            && let (Some(month), Some(day)) = (digits(month, 2), digits(day, 2))
            && valid_day(None, month, day)
        {
            return Ok(value);
        }
        Self::from_request(value, 9999).map(|date| date.expect("nonempty input").0)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether the CN calendar date (year, month, day) is the saved birthday, which may lack a year.
/// Somebody born on 29 February celebrates on the 28th in common years.
pub fn is_birthday(saved: &str, (year, month, day): (u32, u32, u32)) -> bool {
    let mut parts = saved.rsplitn(3, '-');
    let (Some(saved_day), Some(saved_month)) = (
        parts.next().and_then(|part| digits(part, 2)),
        parts.next().and_then(|part| digits(part, 2)),
    ) else {
        return false;
    };
    let today = (month, day);
    (saved_month, saved_day) == today
        || (saved_month, saved_day) == (2, 29) && today == (2, 28) && !valid_day(Some(year), 2, 29)
}

fn digits(part: &str, width: usize) -> Option<u32> {
    (part.len() == width && part.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| part.parse().ok())
        .flatten()
}

fn valid_day(year: Option<u32>, month: u32, day: u32) -> bool {
    let limit = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year.is_none_or(|year| {
            year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
        }) =>
        {
            29
        }
        2 => 28,
        _ => return false,
    };
    (1..=limit).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn birthday_matches_the_day_only() {
        assert!(is_birthday("2000-12-26", (2026, 12, 26)));
        assert!(is_birthday("12-26", (2026, 12, 26)));
        assert!(!is_birthday("2000-12-26", (2026, 12, 27)));
        assert!(!is_birthday("", (2026, 12, 26)));
        assert!(is_birthday("02-29", (2026, 2, 28)) && !is_birthday("02-29", (2028, 2, 28)));
        assert!(is_birthday("02-29", (2028, 2, 29)));
    }

    #[test]
    fn birthday_keeps_absence_and_canonical_month_day() {
        assert_eq!(Birthday::from_request(String::new(), 2026).unwrap(), None);
        assert_eq!(Birthday::from_source("02-29".into()).unwrap(), "02-29");
        assert_eq!(
            Birthday::from_request("2000-02-29".into(), 2026)
                .unwrap()
                .unwrap()
                .as_str(),
            "2000-02-29"
        );
        for invalid in [
            "02-29",
            "1900-02-29",
            "2027-01-01",
            "2026-4-01",
            "2026-04-31",
        ] {
            assert!(Birthday::from_request(invalid.into(), 2026).is_err());
        }
    }

    #[test]
    fn visibility_toggles_only_the_selected_bit_and_tags_preserve_gm() {
        let flags = HideFlags::from_bits(0xFF);
        assert_eq!(flags.bits(), 7);
        assert_eq!(flags.toggle(HideFlags::SIGN).unwrap().bits(), 5);
        assert!(flags.toggle(3).is_err());
        assert_eq!(PlayerTags::from_bits(0xFF).bits(), 4);
        assert_eq!(PlayerTags::default().bits(), 0);
    }
}
