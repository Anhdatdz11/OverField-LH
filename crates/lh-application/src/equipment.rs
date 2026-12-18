use crate::state::{EquipmentItem, Gear};
use lh_catalog::Catalog;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ArmorProjectionError {
    #[error("armor preset references an unowned or non-armor instance")]
    Ownership,
    #[error("armor instance template has no verified catalog slot")]
    Template,
    #[error("stored armor slot disagrees with the catalog")]
    SlotMismatch,
    #[error("armor preset contains conflicting slot references")]
    SlotConflict,
}

pub fn armor_slots(
    catalog: &Catalog,
    inventory: &BTreeMap<u32, &Gear>,
    references: Vec<EquipmentItem>,
) -> Result<BTreeMap<i32, u32>, ArmorProjectionError> {
    use ArmorProjectionError::*;
    let mut slots = BTreeMap::new();
    for reference in references {
        let (explicit, id) = match reference {
            EquipmentItem::Slotted { slot, instance_id } => (Some(slot), instance_id),
            EquipmentItem::Id(id) => (None, id),
        };
        let owned = inventory
            .get(&id)
            .filter(|gear| gear.gear_category.eq_ignore_ascii_case("armor"))
            .ok_or(Ownership)?;
        let slot = catalog.armor_slot(owned.config_id).ok_or(Template)?;
        if explicit.is_some_and(|explicit| explicit != slot) {
            return Err(SlotMismatch);
        }
        if slots.insert(slot, id).is_some() {
            return Err(SlotConflict);
        }
    }
    Ok(slots)
}
