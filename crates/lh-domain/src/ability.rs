use crate::DomainError;
use std::collections::BTreeSet;

pub fn validate_ability_next_level(
    current_level: u32,
    target_level: u32,
) -> Result<(), DomainError> {
    if target_level != current_level.saturating_add(1) {
        return Err(DomainError::InvalidInput);
    }
    Ok(())
}

pub fn validate_badge_box_activation(
    box_id: u32,
    active: &BTreeSet<u32>,
    related: &[u32],
) -> Result<(), DomainError> {
    if active.contains(&box_id) {
        return Err(DomainError::AlreadyClaimed);
    }
    if !related.is_empty() && !related.iter().any(|req| active.contains(req)) {
        return Err(DomainError::NotEligible);
    }
    Ok(())
}

pub fn validate_bless_tree_unlock(
    tree_id: u32,
    unlocked: &BTreeSet<u32>,
    parent_id: Option<u32>,
) -> Result<(), DomainError> {
    if unlocked.contains(&tree_id) {
        return Err(DomainError::AlreadyClaimed);
    }
    if let Some(parent) = parent_id
        && !unlocked.contains(&parent)
    {
        return Err(DomainError::NotEligible);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_and_bless_prerequisite_rules() {
        let mut active = BTreeSet::new();
        assert_eq!(
            validate_badge_box_activation(2, &active, &[1, 3]),
            Err(DomainError::NotEligible)
        );
        active.insert(1);
        assert_eq!(validate_badge_box_activation(2, &active, &[1, 3]), Ok(()));

        let mut tree = BTreeSet::new();
        assert_eq!(
            validate_bless_tree_unlock(20, &tree, Some(11)),
            Err(DomainError::NotEligible)
        );
        tree.insert(11);
        assert_eq!(validate_bless_tree_unlock(20, &tree, Some(11)), Ok(()));
    }
}
