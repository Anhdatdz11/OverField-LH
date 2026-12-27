//! One mutation boundary for legacy placement and scheme/hand operations.
use crate::{
    MutationEffect, ServiceError, finish,
    ports::{Repository, StoreError, UnitOfWork},
};
use lh_domain::{DomainError, GardenChannel, Placement, scene::SceneRoom};
use lh_types::PlayerId;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GardenAccessContext {
    Own(PlayerId),
    Visit(PlayerId),
    Public,
    Outside,
}

impl GardenAccessContext {
    pub fn resolve(player: PlayerId, room: Option<SceneRoom>) -> Self {
        match room {
            Some(r) if r.scene_id == GardenChannel::SCENE.0 => match r.garden_owner {
                Some(id) if id == player => Self::Own(id),
                Some(id) => Self::Visit(id),
                None => Self::Public,
            },
            _ => Self::Outside,
        }
    }
    pub fn read_owner(self) -> Option<PlayerId> {
        match self {
            Self::Own(p) | Self::Visit(p) => Some(p),
            _ => None,
        }
    }
    pub fn write_owner(self) -> Result<PlayerId, ServiceError> {
        match self {
            Self::Own(p) => Ok(p),
            _ => Err(DomainError::Placement.into()),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum LayoutEdit {
    Place(Placement),
    Take(i64, bool),
    Hold(u32),
    Cancel(i64),
    Clear,
    Save(u32),
    Apply(u32),
}

#[derive(Default)]
pub struct LayoutChange {
    /// Item of the piece this change put back in the bag. The client counts every other
    /// change by itself.
    pub returned: Option<u32>,
    pub points: u32,
    pub placements: Vec<Placement>,
    pub hand_id: i64,
    pub replay: bool,
    pub vacated: Vec<u32>,
}

// Missing point fields on known templates are protobuf zero (e.g. canonical 5043259).
pub trait FurnitureRules: Sync {
    fn points(&self, item: u32) -> Option<u32>;
    fn bag_tag(&self, item: u32) -> Result<u32, StoreError>;
    /// Points the garden may hold with these furniture-making skills, as (skill, level).
    /// Never below the `saved` limit.
    fn point_limit(&self, saved: u32, _skills: &[(u32, u32)]) -> u32 {
        saved
    }
}

impl FurnitureRules for lh_catalog::Catalog {
    fn bag_tag(&self, item: u32) -> Result<u32, StoreError> {
        self.item_tag(item)
            .and_then(|v| u32::try_from(v).ok())
            .ok_or(StoreError::MissingConfig)
    }
    fn points(&self, item: u32) -> Option<u32> {
        let row = self.home_item_row(item)?;
        match row.get("home_item_point_num") {
            Some(n) => u32::try_from(n.as_u64()?).ok(),
            None => Some(0),
        }
    }
    fn point_limit(&self, saved: u32, skills: &[(u32, u32)]) -> u32 {
        match self.garden_point_bonus(skills) {
            0 => saved,
            bonus => self
                .global_config_u32("HomeItemPointMax")
                .unwrap_or(saved)
                .saturating_add(bonus)
                .max(saved),
        }
    }
}

pub fn layout_points(
    rules: &dyn FurnitureRules,
    placements: &[Placement],
) -> Result<u32, StoreError> {
    placements.iter().try_fold(0_u32, |total, p| {
        let cost = rules.points(p.item().0).ok_or(StoreError::MissingConfig)?;
        total.checked_add(cost).ok_or(StoreError::PlacementConflict)
    })
}

// One signed difference per template, including paid reservations. An unpaid
// legacy hand has no effect on stock. This is also the check for scheme swaps.
pub fn layout_delta(
    before: &[Placement],
    after: &[Placement],
    held_change: Option<(u32, i64)>,
) -> BTreeMap<u32, i64> {
    let mut delta = BTreeMap::new();
    for p in before {
        *delta.entry(p.item().0).or_default() += 1;
    }
    for p in after {
        *delta.entry(p.item().0).or_default() -= 1;
    }
    if let Some((item, held)) = held_change {
        *delta.entry(item).or_default() -= held;
    }
    delta.retain(|_, change| *change != 0);
    delta
}

pub async fn edit_layout<S: UnitOfWork>(
    store: &S,
    owner: PlayerId,
    key: &str,
    edit: LayoutEdit,
    rules: &dyn FurnitureRules,
) -> Result<LayoutChange, ServiceError> {
    let mut data = Vec::new();
    let command = match edit {
        LayoutEdit::Place(p) => {
            data.extend(p.id().0.to_le_bytes());
            data.extend(p.item().0.to_le_bytes());
            data.extend(p.layer().to_le_bytes());
            for x in p.position().into_iter().chain(p.rotation()) {
                data.extend(x.to_le_bytes());
            }
            "place-furniture"
        }
        LayoutEdit::Take(id, pack) => {
            data.extend(id.to_le_bytes());
            data.push(pack as u8);
            "take-out-furniture"
        }
        LayoutEdit::Clear => "garden-clear",
        LayoutEdit::Save(id) => {
            data.extend(id.to_le_bytes());
            "garden-save"
        }
        LayoutEdit::Apply(id) => {
            data.extend(id.to_le_bytes());
            "garden-apply"
        }
        LayoutEdit::Hold(item) => {
            data.extend(item.to_le_bytes());
            "garden-hold"
        }
        LayoutEdit::Cancel(id) => {
            data.extend(id.to_le_bytes());
            "garden-cancel"
        }
    };
    let mut tx = store.begin().await?;
    let result = async {
        if tx.claim(owner, key, command, &data).await? == MutationEffect::AlreadyApplied {
            // Other replies are ACKs or echo the validated command. Never retransmit a stale layout.
            let hand_id = if matches!(edit, LayoutEdit::Hold(_)) {
                tx.replay_hand_id(owner, key).await?
            } else {
                0
            };
            return Ok(LayoutChange {
                replay: true,
                hand_id,
                ..Default::default()
            });
        }
        let change = tx.edit_layout(owner, key, edit, rules).await?;
        for p in &change.placements {
            crate::handlers::garden_and_housing::furniture_details(*p)?;
        }
        Ok(change)
    }
    .await;
    finish(tx, result).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use lh_types::{FurnitureInstanceId, ItemTemplateId};

    #[test]
    fn owner_is_authenticated_by_id_not_channel_label() {
        let player = PlayerId(42);
        let room = SceneRoom {
            scene_id: 9999,
            channel_id: 8150155,
            channel_label: 8150155,
            garden_owner: Some(player),
        };
        let access = |r| GardenAccessContext::resolve(player, Some(r));
        assert_eq!(access(room).write_owner().unwrap(), player);
        for other in [
            SceneRoom {
                garden_owner: Some(PlayerId(77)),
                ..room
            },
            SceneRoom {
                scene_id: 1000,
                garden_owner: None,
                ..room
            },
            SceneRoom {
                channel_id: 64,
                channel_label: 64,
                garden_owner: None,
                ..room
            },
        ] {
            assert!(access(other).write_owner().is_err());
        }
        assert!(
            GardenAccessContext::resolve(player, None)
                .write_owner()
                .is_err()
        );
    }

    #[test]
    fn transfers_conserve_owned_units_per_template() {
        let item = |id, kind| {
            Placement::new(
                FurnitureInstanceId(id),
                ItemTemplateId(kind),
                [0.; 3],
                [0.; 3],
                0,
            )
            .unwrap()
        };
        let chair = item(27_479_473_490_233_794, 9);
        let old = [chair, item(2, 9), item(3, 10)];
        let new = [chair, item(4, 11)];
        assert_eq!(
            layout_delta(&old, &new, None),
            BTreeMap::from([(9, 1), (10, 1), (11, -1)])
        );
        assert!(layout_delta(&[], &[chair], Some((9, -1))).is_empty());
        assert!(layout_delta(&[chair], &[], Some((9, 1))).is_empty());
    }
}
