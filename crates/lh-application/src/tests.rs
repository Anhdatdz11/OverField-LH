use super::*;
use lh_types::{
    DEV_FIRST, DEV_LAST, FurnitureInstanceId, ItemTemplateId, OWNER_LABEL, PlayerLabel,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

#[derive(Clone, Default)]
struct Data {
    labels: BTreeSet<PlayerLabel>,
    claims: BTreeMap<String, (String, Vec<u8>)>,
    sign: String,
    furniture: Vec<Placement>,
}

#[derive(Default)]
struct Fake {
    data: Mutex<Data>,
    events: Mutex<Vec<&'static str>>,
    collide: bool,
    reject_write: bool,
    forbidden: BTreeSet<PlayerLabel>,
}

struct Transaction<'a> {
    fake: &'a Fake,
    data: Data,
    attempted: bool,
}

impl Fake {
    fn record(&self, event: &'static str) {
        self.events.lock().unwrap().push(event);
    }
}

impl CatalogProvider for Fake {
    fn forbidden_labels(&self) -> &BTreeSet<PlayerLabel> {
        &self.forbidden
    }
}

impl UnitOfWork for Fake {
    type Transaction<'a> = Transaction<'a>;

    async fn begin(&self) -> Result<Transaction<'_>, StoreError> {
        self.record("begin");
        Ok(Transaction {
            fake: self,
            data: self.data.lock().unwrap().clone(),
            attempted: false,
        })
    }
}

impl Repository for Transaction<'_> {
    async fn occupied_labels(&mut self) -> Result<BTreeSet<PlayerLabel>, StoreError> {
        Ok(self.data.labels.clone())
    }

    async fn insert_profile(
        &mut self,
        profile: &Profile,
        _: u32,
        _: &str,
        _: &str,
    ) -> Result<bool, StoreError> {
        self.fake.record("insert");
        if self.fake.collide && !std::mem::replace(&mut self.attempted, true) {
            return Ok(false);
        }
        Ok(self.data.labels.insert(profile.label()))
    }

    async fn claim(
        &mut self,
        _: PlayerId,
        key: &str,
        command: &str,
        payload: &[u8],
    ) -> Result<MutationEffect, StoreError> {
        if let Some((prior_command, prior_payload)) = self.data.claims.get(key) {
            if prior_command == command && prior_payload == payload {
                self.fake.record("already-applied");
                return Ok(MutationEffect::AlreadyApplied);
            }
            self.fake.record("conflict");
            return Err(StoreError::IdempotencyConflict);
        }
        self.fake.record("claimed");
        self.data
            .claims
            .insert(key.into(), (command.into(), payload.into()));
        Ok(MutationEffect::Applied)
    }

    async fn update_sign(&mut self, _: PlayerId, sign: &Sign) -> Result<(), StoreError> {
        self.fake.record("write-sign");
        self.data.sign = sign.as_str().into();
        if self.fake.reject_write {
            Err(StoreError::MissingPlayer)
        } else {
            Ok(())
        }
    }

    async fn edit_layout(
        &mut self,
        _: PlayerId,
        _: &str,
        edit: layout::LayoutEdit,
        _: &dyn layout::FurnitureRules,
    ) -> Result<layout::LayoutChange, StoreError> {
        let layout::LayoutEdit::Place(placement) = edit else {
            unreachable!()
        };
        self.fake.record("write-furniture");
        self.data.furniture.push(placement);
        if self.fake.reject_write {
            Err(StoreError::InsufficientFurniture)
        } else {
            Ok(Default::default())
        }
    }
    async fn replay_hand_id(&mut self, _: PlayerId, _: &str) -> Result<i64, StoreError> {
        unreachable!()
    }

    async fn commit(self) -> Result<(), StoreError> {
        self.fake.record("commit");
        *self.fake.data.lock().unwrap() = self.data;
        Ok(())
    }

    async fn rollback(self) -> Result<(), StoreError> {
        self.fake.record("rollback");
        Ok(())
    }
}

struct Fixed(Result<u32, UidAllocationError>);

impl ports::UidRandom for Fixed {
    fn next_u32(&mut self) -> Result<u32, UidAllocationError> {
        self.0
    }
}

fn request(tier: UidTier, name: &str) -> ProvisionPlayer {
    ProvisionPlayer {
        account_type: 0,
        sdk_uid: "synthetic".into(),
        player: PlayerId(1),
        name: name.into(),
        tier,
        world_level: 0.try_into().unwrap(),
        scene: SceneId(9999),
        utc: String::new(),
    }
}

#[tokio::test]
async fn provisioning_retries_a_reported_collision_inside_the_same_transaction() {
    let fake = Fake {
        collide: true,
        ..Default::default()
    };
    let profile = provision(
        &fake,
        &fake,
        &mut Fixed(Ok(u32::MAX)),
        request(UidTier::DevTest, "synthetic"),
    )
    .await
    .unwrap();
    assert_eq!(profile.label(), PlayerLabel(DEV_FIRST + 1));
    assert_eq!(
        *fake.events.lock().unwrap(),
        ["begin", "insert", "insert", "commit"]
    );
}

#[tokio::test]
async fn provisioning_enforces_all_tiers_and_rolls_back_exhaustion() {
    let fake = Fake::default();
    let mut rng = Fixed(Ok(u32::MAX));
    let owner = provision(&fake, &fake, &mut rng, request(UidTier::Owner, "AnhDat"))
        .await
        .unwrap();
    assert_eq!(owner.label(), OWNER_LABEL);
    assert!(matches!(
        provision(&fake, &fake, &mut rng, request(UidTier::Owner, "synthetic")).await,
        Err(ServiceError::Uid(UidAllocationError::InvalidAssignment))
    ));
    assert!(matches!(
        provision(&fake, &fake, &mut rng, request(UidTier::Owner, "AnhDat")).await,
        Err(ServiceError::Uid(UidAllocationError::Exhausted))
    ));
    let standard = provision(
        &fake,
        &fake,
        &mut rng,
        request(UidTier::Standard, "synthetic"),
    )
    .await
    .unwrap();
    assert!((1_000_000..=99_999_999).contains(&standard.label().0));
    assert!(!(OWNER_LABEL.0..=DEV_LAST).contains(&standard.label().0));
    let mut fake = fake;
    fake.forbidden.insert(standard.label());
    fake.data.lock().unwrap().labels.remove(&standard.label());
    let next = provision(
        &fake,
        &fake,
        &mut rng,
        request(UidTier::Standard, "synthetic"),
    )
    .await
    .unwrap();
    assert_ne!(next.label(), standard.label());
    fake.data
        .lock()
        .unwrap()
        .labels
        .extend((DEV_FIRST..=DEV_LAST).map(PlayerLabel));
    assert!(matches!(
        provision(
            &fake,
            &fake,
            &mut rng,
            request(UidTier::DevTest, "synthetic")
        )
        .await,
        Err(ServiceError::Uid(UidAllocationError::Exhausted))
    ));
    assert!(matches!(
        provision(
            &fake,
            &fake,
            &mut Fixed(Err(UidAllocationError::EntropyUnavailable)),
            request(UidTier::Standard, "synthetic")
        )
        .await,
        Err(ServiceError::Uid(UidAllocationError::EntropyUnavailable))
    ));
    assert_eq!(
        fake.events
            .lock()
            .unwrap()
            .iter()
            .filter(|&&event| event == "rollback")
            .count(),
        4
    );
}

fn placement(item: u32) -> Placement {
    Placement::new(
        FurnitureInstanceId(6),
        ItemTemplateId(item),
        [0.; 3],
        [0.; 3],
        0,
    )
    .unwrap()
}

#[tokio::test]
async fn change_sign_commits_claim_and_write_together_and_skips_replay() {
    let fake = Fake::default();
    let change = |sign: &str| change_sign(&fake, PlayerId(1), "request", sign.to_owned());
    assert_eq!(change("first").await.unwrap(), MutationEffect::Applied);
    assert_eq!(
        change("first").await.unwrap(),
        MutationEffect::AlreadyApplied
    );
    assert!(matches!(
        change("other").await,
        Err(ServiceError::Store(StoreError::IdempotencyConflict))
    ));
    assert_eq!(fake.data.lock().unwrap().sign, "first");
    assert_eq!(
        *fake.events.lock().unwrap(),
        [
            "begin",
            "claimed",
            "write-sign",
            "commit",
            "begin",
            "already-applied",
            "commit",
            "begin",
            "conflict",
            "rollback"
        ]
    );
}

#[tokio::test]
async fn furniture_commits_claim_and_write_together_and_skips_replay() {
    let fake = Fake::default();
    let place = |item| place_furniture(&fake, PlayerId(1), "request", placement(item), &TestRules);
    assert_eq!(place(1).await.unwrap(), MutationEffect::Applied);
    assert_eq!(place(1).await.unwrap(), MutationEffect::AlreadyApplied);
    assert!(matches!(
        place(2).await,
        Err(ServiceError::Store(StoreError::IdempotencyConflict))
    ));
    assert_eq!(fake.data.lock().unwrap().furniture, [placement(1)]);
    assert_eq!(
        *fake.events.lock().unwrap(),
        [
            "begin",
            "claimed",
            "write-furniture",
            "commit",
            "begin",
            "already-applied",
            "commit",
            "begin",
            "conflict",
            "rollback"
        ]
    );
}

#[tokio::test]
async fn failed_writes_discard_claims_and_staged_changes() {
    let fake = Fake {
        reject_write: true,
        ..Default::default()
    };
    assert!(
        change_sign(&fake, PlayerId(1), "sign", "first".into())
            .await
            .is_err()
    );
    assert!(
        place_furniture(&fake, PlayerId(1), "furniture", placement(1), &TestRules)
            .await
            .is_err()
    );
    let data = fake.data.lock().unwrap();
    assert!(data.claims.is_empty() && data.sign.is_empty() && data.furniture.is_empty());
    assert_eq!(
        *fake.events.lock().unwrap(),
        [
            "begin",
            "claimed",
            "write-sign",
            "rollback",
            "begin",
            "claimed",
            "write-furniture",
            "rollback"
        ]
    );
}

struct TestRules;
impl layout::FurnitureRules for TestRules {
    fn points(&self, _: u32) -> Option<u32> {
        Some(1)
    }
    fn bag_tag(&self, _: u32) -> Result<u32, StoreError> {
        Ok(1)
    }
}
