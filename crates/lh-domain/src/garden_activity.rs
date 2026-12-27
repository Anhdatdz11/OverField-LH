use crate::DomainError;

pub fn validate_garden_password(
    is_open: bool,
    password: &str,
    required_len: usize,
) -> Result<String, DomainError> {
    let trimmed = password.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    if !is_open
        || trimmed.chars().count() != required_len
        || !trimmed.chars().all(|c| c.is_ascii_digit())
    {
        return Err(DomainError::InvalidInput);
    }
    Ok(trimmed.to_owned())
}

pub fn validate_scheme_name(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return Err(DomainError::InvalidInput);
    }
    Ok(trimmed.to_owned())
}

pub fn validate_daily_like_cap(used_today: u32, daily_cap: u32) -> Result<u32, DomainError> {
    if used_today >= daily_cap {
        return Err(DomainError::LimitReached);
    }
    Ok(used_today + 1)
}

pub fn apply_battle_pass_exp(
    mut level: u32,
    mut current_exp: u32,
    add_exp: u32,
    exp_per_level: u32,
    max_level: u32,
) -> (u32, u32) {
    let step = exp_per_level.max(1);
    current_exp = current_exp.saturating_add(add_exp);
    while level < max_level && current_exp >= step {
        current_exp -= step;
        level += 1;
    }
    if level >= max_level {
        current_exp = current_exp.min(step.saturating_sub(1));
    }
    (level, current_exp)
}

pub fn validate_pet_name(raw: &str) -> Result<String, DomainError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return Err(DomainError::InvalidInput);
    }
    Ok(trimmed.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garden_bp_and_pet_rules_validate_bounds() {
        assert_eq!(validate_garden_password(true, "1234", 4), Ok("1234".into()));
        assert_eq!(
            validate_garden_password(true, "12a4", 4),
            Err(DomainError::InvalidInput)
        );
        assert_eq!(validate_daily_like_cap(9, 10), Ok(10));
        assert_eq!(
            validate_daily_like_cap(10, 10),
            Err(DomainError::LimitReached)
        );
        assert_eq!(apply_battle_pass_exp(1, 200, 1900, 1000, 70), (3, 100));
        assert_eq!(validate_pet_name("  "), Err(DomainError::InvalidInput));
        assert_eq!(validate_pet_name("Fluffy"), Ok("Fluffy".into()));
    }
}
