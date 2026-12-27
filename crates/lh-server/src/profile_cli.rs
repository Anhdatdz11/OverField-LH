use anyhow::{Context, Result, ensure};
use lh_application::{
    ProvisionPlayer,
    canonical::{CanonicalImport, import_canonical, seed_profile},
    ports::OsUidRandom,
};
use lh_catalog::Catalog;
use lh_domain::{GardenChannel, Profile};
use lh_store_sqlite::SqliteStore;
use lh_types::{PlayerId, UidTier, WorldLevelWire};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    path::Path,
};

use crate::service::VerifiedCatalog;

pub struct ProductionSeeder {
    rng: OsUidRandom,
}

impl ProductionSeeder {
    pub fn new() -> Self {
        Self { rng: OsUidRandom }
    }

    async fn seed(
        &mut self,
        store: &SqliteStore,
        catalog: &VerifiedCatalog,
        command: ProvisionPlayer,
    ) -> Result<Profile> {
        Ok(seed_profile(store, &catalog.0, &mut self.rng, command).await?)
    }
}

pub async fn import_command(args: &[OsString]) -> Result<()> {
    let options = options(args, &["--input", "--db", "--catalog"])?;
    let input = Path::new(required(&options, "--input")?);
    let db = Path::new(required(&options, "--db")?);
    let catalog = VerifiedCatalog(Catalog::load_cn_nov25(Path::new(required(
        &options,
        "--catalog",
    )?))?);
    let bytes = fs::read(input).context("read canonical JSON")?;
    import_new_file(&bytes, db, &catalog).await?;
    println!("Created schema v3 save at {}", db.display());
    Ok(())
}

pub async fn seed_command(args: &[OsString], tier: UidTier) -> Result<()> {
    let options = options(
        args,
        &[
            "--db",
            "--catalog",
            "--player-id",
            "--sdk-uid",
            "--name",
            "--account-type",
        ],
    )?;
    let db = Path::new(required(&options, "--db")?);
    let catalog = VerifiedCatalog(Catalog::load_cn_nov25(Path::new(required(
        &options,
        "--catalog",
    )?))?);
    let id = utf8(&options, "--player-id")?.parse::<u32>()?;
    let name = utf8(&options, "--name")?.to_owned();
    let sdk_uid = utf8(&options, "--sdk-uid")?.to_owned();
    let account_type = options.get("--account-type").map_or(Ok(0), |value| {
        Ok::<_, anyhow::Error>(
            value
                .to_str()
                .context("--account-type must be UTF-8")?
                .parse()?,
        )
    })?;
    ensure!(
        id != 0 && !name.trim().is_empty() && !sdk_uid.is_empty(),
        "nonzero player ID and nonempty name and SDK UID are required"
    );
    let store = SqliteStore::open(db, 1).await?;
    let utc = store.utc_now().await?;
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await?;
    let profile = ProductionSeeder::new()
        .seed(
            &store,
            &catalog,
            ProvisionPlayer {
                account_type,
                sdk_uid,
                player: PlayerId(id),
                name,
                tier,
                world_level: WorldLevelWire::try_from(0)?,
                scene: GardenChannel::SCENE,
                utc,
            },
        )
        .await?;
    println!(
        "Seeded player {} with label {} (tier {})",
        profile.id().0,
        profile.label().0,
        profile.tier() as u8
    );
    store.close().await;
    Ok(())
}

pub async fn init_account_slot_command(args: &[OsString]) -> Result<()> {
    let options = options(
        args,
        &[
            "--db",
            "--catalog",
            "--player-id",
            "--sdk-uid",
            "--name",
            "--account-type",
        ],
    )?;
    let db = Path::new(required(&options, "--db")?);
    let catalog = VerifiedCatalog(Catalog::load_cn_nov25(Path::new(required(
        &options,
        "--catalog",
    )?))?);
    let id = utf8(&options, "--player-id")?.parse::<u32>()?;
    let name = utf8(&options, "--name")?.to_owned();
    let sdk_uid = utf8(&options, "--sdk-uid")?.to_owned();
    let account_type = options.get("--account-type").map_or(Ok(0), |value| {
        Ok::<_, anyhow::Error>(
            value
                .to_str()
                .context("--account-type must be UTF-8")?
                .parse()?,
        )
    })?;
    ensure!(
        id != 0 && !name.trim().is_empty() && !sdk_uid.is_empty(),
        "nonzero player ID and nonempty name and SDK UID are required"
    );
    let store = SqliteStore::open(db, 1).await?;
    let utc = store.utc_now().await?;
    store
        .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
        .await?;
    let mut rng = OsUidRandom;
    let profile = lh_application::onboarding::provision_blank_slot(
        &store,
        &catalog.0,
        &mut rng,
        lh_application::onboarding::BlankSlotSpec {
            account_type,
            sdk_uid,
            player: PlayerId(id),
            name,
            utc,
        },
    )
    .await?;
    println!(
        "Initialized blank account slot {} with label {} (scene 100 pending_first_login)",
        profile.id().0,
        profile.label().0
    );
    store.close().await;
    Ok(())
}

async fn import_new_file(
    bytes: &[u8],
    destination: &Path,
    catalog: &VerifiedCatalog,
) -> Result<()> {
    let destination = std::path::absolute(destination)?;
    match destination.symlink_metadata() {
        Ok(_) => anyhow::bail!("target database already exists"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut data = CanonicalImport::parse(bytes)?;
    data.unlock_function_ids =
        crate::m1::unlock_ids(&catalog.0, data.unlock_function_ids, &data.stackables);
    let parent = destination
        .parent()
        .context("target database has no parent directory")?;
    let staging = tempfile::Builder::new()
        .prefix(".lh-import-")
        .tempdir_in(parent)?;
    let path = staging.path().join("save.sqlite3");
    let store = SqliteStore::open(&path, 1).await?;
    let result = async {
        let utc = store.utc_now().await?;
        import_canonical(
            &store,
            &data,
            catalog.0.manifest_sha256(),
            &lh_catalog::sha256(bytes),
            &utc,
        )
        .await?;
        store.checkpoint_for_publication().await?;
        Ok::<_, anyhow::Error>(())
    }
    .await;
    store.close().await;
    result?;
    // Same-volume publication creates the destination atomically and preserves a concurrent writer's file.
    fs::hard_link(path, destination).context("publish canonical SQLite database")?;
    Ok(())
}

pub(crate) fn options<'a>(
    args: &'a [OsString],
    allowed: &[&str],
) -> Result<BTreeMap<&'a str, &'a OsStr>> {
    let mut options = BTreeMap::new();
    let (pairs, remainder) = args.as_chunks::<2>();
    ensure!(remainder.is_empty(), "each option requires a value");
    for [flag, value] in pairs {
        let flag = flag.to_str().context("option must be UTF-8")?;
        ensure!(allowed.contains(&flag), "unknown option {flag}");
        ensure!(
            options.insert(flag, value.as_os_str()).is_none(),
            "duplicate option {flag}"
        );
    }
    Ok(options)
}

pub(crate) fn required<'a>(options: &BTreeMap<&str, &'a OsStr>, flag: &str) -> Result<&'a OsStr> {
    options
        .get(flag)
        .copied()
        .with_context(|| format!("missing {flag}"))
}

pub(crate) fn utf8<'a>(options: &BTreeMap<&str, &'a OsStr>, flag: &str) -> Result<&'a str> {
    required(options, flag)?
        .to_str()
        .with_context(|| format!("{flag} must be UTF-8"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixture;
    use lh_application::ports::UidRandom;

    #[test]
    fn production_seeder_constructs_the_os_random_adapter() {
        let seeder = ProductionSeeder::new();
        let mut source: OsUidRandom = seeder.rng;
        assert!(source.next_u32().is_ok());
    }

    fn synthetic_catalog(dir: &Path) -> VerifiedCatalog {
        let root = dir.join("catalog");
        let pin = fixture::write_catalog(&root).unwrap();
        VerifiedCatalog(Catalog::load(&root, &pin, "m0_synthetic").unwrap())
    }

    #[tokio::test]
    async fn synthetic_owner_scale_import_round_trips_and_refuses_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("owner.sqlite3");
        let catalog = synthetic_catalog(dir.path());
        let bytes = fixture::synthetic_canonical(27, 3, 4096, 4396, 29);
        let source = CanonicalImport::parse(&bytes).unwrap();
        import_new_file(&bytes, &path, &catalog).await.unwrap();
        let before = lh_catalog::sha256(&fs::read(&path).unwrap());
        assert!(
            import_new_file(&bytes, &path, &catalog)
                .await
                .unwrap_err()
                .to_string()
                .contains("already exists")
        );
        assert_eq!(before, lh_catalog::sha256(&fs::read(&path).unwrap()));

        let store = SqliteStore::open(&path, 1).await.unwrap();
        let id = PlayerId(42);
        let snapshot = store.snapshot(id).await.unwrap();
        assert_eq!(snapshot.player.label, lh_types::OWNER_LABEL);
        assert_eq!(snapshot.player.world.current.get(), 5);
        assert!(snapshot.player.birthday.is_empty());
        assert_eq!(snapshot.characters, source.characters);
        assert_eq!(snapshot.characters.len(), 27);
        assert_eq!(
            snapshot
                .characters
                .iter()
                .map(|c| c.outfits.len())
                .sum::<usize>(),
            81
        );
        assert_eq!(
            snapshot
                .characters
                .iter()
                .map(|c| c.equipment.len())
                .sum::<usize>(),
            81
        );
        assert_eq!(snapshot.garden.unwrap(), source.garden);
        assert_eq!(source.garden.furniture.len(), 29);
        assert_eq!(snapshot.unlock_function_ids, source.unlock_function_ids);
        assert_eq!(snapshot.active_team.as_ref(), source.teams.first());
        let inventory = store.inventory(id).await.unwrap();
        assert_eq!(inventory.gear.len(), 4096);
        assert_eq!(inventory.stackables.len(), 4396);
        assert_eq!(inventory.stackables, source.stackables);
        assert_eq!(inventory.gear, source.gear);
        assert!(matches!(
            import_canonical(
                &store,
                &source,
                catalog.0.manifest_sha256(),
                "synthetic",
                "2026-12-08T00:00:00Z"
            )
            .await,
            Err(lh_application::canonical::ImportError::Store(
                lh_application::ports::StoreError::AlreadyImported
            ))
        ));
        store.close().await;
    }

    #[tokio::test]
    async fn canonical_import_discards_staging_on_foreign_key_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.sqlite3");
        let catalog = synthetic_catalog(dir.path());
        let mut bytes: serde_json::Value =
            serde_json::from_slice(&fixture::synthetic_canonical(1, 3, 2, 1, 1)).unwrap();
        bytes["equipment_and_loadouts"]["instanced_gear"][0]["equipped_character_id"] = 999.into();
        assert!(
            import_new_file(&serde_json::to_vec(&bytes).unwrap(), &path, &catalog)
                .await
                .is_err()
        );
        assert!(!path.exists());
        let entries = fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(entries, 1); // The synthetic catalog is the sole remaining entry.
    }

    #[tokio::test]
    async fn fresh_standard_profile_passes_boot_and_sqlite_checks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("catalog");
        let pin = fixture::write_catalog_with_unlocks(&root, &[]).unwrap();
        let catalog = VerifiedCatalog(Catalog::load(&root, &pin, "m0_synthetic").unwrap());
        let path = dir.path().join("fresh.sqlite3");
        let store = SqliteStore::open(&path, 1).await.unwrap();
        let utc = store.utc_now().await.unwrap();
        store
            .set_metadata(catalog.0.manifest_sha256(), "none", &utc)
            .await
            .unwrap();
        let profile = ProductionSeeder::new()
            .seed(
                &store,
                &catalog,
                ProvisionPlayer {
                    account_type: 30114,
                    sdk_uid: "beta-seed-test".into(),
                    player: PlayerId(1),
                    name: "BetaSeedTest".into(),
                    tier: UidTier::Standard,
                    world_level: 0.try_into().unwrap(),
                    scene: GardenChannel::SCENE,
                    utc,
                },
            )
            .await
            .unwrap();
        store.check_integrity().await.unwrap();
        store.close().await;
        crate::runtime::check_boot_with_catalog(&path, &catalog.0, profile.label(), dir.path())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn production_seeder_creates_separate_devtest_and_standard_accounts() {
        let dir = tempfile::tempdir().unwrap();
        let catalog = synthetic_catalog(dir.path());
        let store = SqliteStore::open(&dir.path().join("seed.sqlite3"), 1)
            .await
            .unwrap();
        let mut seeder = ProductionSeeder::new();
        for (tier, id) in [(UidTier::DevTest, 1), (UidTier::Standard, 2)] {
            let sdk_uid = format!("synthetic-{id}");
            let profile = seeder
                .seed(
                    &store,
                    &catalog,
                    ProvisionPlayer {
                        account_type: 0,
                        sdk_uid: sdk_uid.clone(),
                        player: PlayerId(id),
                        name: format!("Synthetic {id}"),
                        tier,
                        world_level: 0.try_into().unwrap(),
                        scene: GardenChannel::SCENE,
                        utc: "2026-12-08T00:00:00Z".into(),
                    },
                )
                .await
                .unwrap();
            lh_types::UidPolicy::validate(tier, profile.name(), profile.label()).unwrap();
            assert_eq!(
                store.account(0, &sdk_uid).await.unwrap().unwrap().player,
                PlayerId(id)
            );
            assert!(store.garden(PlayerId(id)).await.unwrap().is_some());
        }
        store.close().await;
    }
}
