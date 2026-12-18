use super::{BannerState, GachaPityRow, GachaRepository, banner_ssr_cap};
use crate::{
    ServiceError, finish,
    ports::{StoreError, UnitOfWork},
};
use lh_catalog::{Catalog, sha256};
use lh_domain::gacha::{
    LocalRules, PITY_KEY_LIMITED_CHAR, PITY_KEY_LIMITED_POSTER, shared_pity_key,
};
use lh_types::PlayerId;
use serde::Deserialize;
use std::{collections::BTreeMap, io};

#[derive(Default)]
pub struct GachaImport {
    pub history: Option<String>,
    pub boot: Option<String>,
    pub legacy: Vec<(GachaPityRow, BannerState)>,
    pub record_counts: BTreeMap<u32, u32>,
}

pub struct GachaImportReceipt {
    pub history_rows: u32,
    pub boot_rows: u32,
    pub legacy_rows: u32,
    pub already_equal: u32,
    pub source_sha256: String,
    pub catalog_sha256: String,
    pub normalized_sha256: String,
}

#[derive(Deserialize)]
struct History {
    records: Vec<HistoryBanner>,
}

#[derive(Deserialize)]
struct HistoryBanner {
    gacha_id: u32,
    ui_gacha_type: u32,
    gacha_times: u32,
    is_pick: bool,
    is_free_state: bool,
    choose_pool_id: u32,
    guarantee_count: u32,
}

#[derive(Deserialize)]
struct BootBanner {
    #[serde(flatten)]
    state: BannerState,
    #[serde(default)]
    guarantee: u32,
}

#[derive(Deserialize)]
struct Boot {
    state: String,
    gachas: Vec<BootBanner>,
}

fn invalid(reason: impl std::fmt::Display) -> StoreError {
    StoreError::Backend(Box::new(io::Error::new(
        io::ErrorKind::InvalidData,
        format!("gacha section import: {reason}"),
    )))
}

fn banner_rule(
    catalog: &Catalog,
    id: u32,
    source_type: Option<u32>,
) -> Result<(u32, u32), StoreError> {
    if id == 0 || id == PITY_KEY_LIMITED_CHAR || id == PITY_KEY_LIMITED_POSTER {
        return Err(invalid(format!("invalid banner ID {id}")));
    }
    if let Some(banner) = catalog.gacha_banner(id) {
        if source_type.is_some_and(|kind| kind != banner.ui_gacha_type) {
            return Err(invalid(format!("catalog type disagrees for banner {id}")));
        }
        return Ok((
            shared_pity_key(id, banner.ui_gacha_type),
            banner_ssr_cap(&banner),
        ));
    }
    Ok((
        shared_pity_key(id, source_type.unwrap_or_default()),
        LocalRules::SSR_CAP_V1,
    ))
}

pub async fn reconcile_gacha<S>(
    store: &S,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), ServiceError>
where
    S: UnitOfWork,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let mut tx = store.begin().await?;
    let res = ensure_imported(&mut tx, catalog, player)
        .await
        .map_err(Into::into);
    finish(tx, res).await
}

pub(super) async fn ensure_imported(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
) -> Result<(), StoreError> {
    let Some(input) = tx.read_gacha_import(player).await? else {
        return Ok(());
    };
    let source_sha256 = digest(&(
        &input.history,
        &input.boot,
        &input.legacy,
        &input.record_counts,
    ))?;
    let history = input
        .history
        .as_deref()
        .map(serde_json::from_str::<History>)
        .transpose()
        .map_err(invalid)?
        .map_or_else(Vec::new, |h| h.records);
    let boot = input
        .boot
        .as_deref()
        .map(serde_json::from_str::<Boot>)
        .transpose()
        .map_err(invalid)?;
    if boot.as_ref().is_some_and(|b| b.state != "known") {
        return Err(invalid("boot state is unavailable"));
    }
    let boot = boot.map_or_else(Vec::new, |b| b.gachas);
    let counts = (
        history.len() as u32,
        boot.len() as u32,
        input.legacy.len() as u32,
    );
    let mut captured = BTreeMap::new();
    for row in history {
        let state = BannerState {
            gacha_id: row.gacha_id,
            gacha_times: row.gacha_times,
            has_full_pick: row.is_pick,
            is_free: row.is_free_state,
            choose_pool_id: row.choose_pool_id,
            ..Default::default()
        };
        if captured
            .insert(
                row.gacha_id,
                (state, row.guarantee_count, Some(row.ui_gacha_type)),
            )
            .is_some()
        {
            return Err(invalid(format!(
                "duplicate history banner {}",
                row.gacha_id
            )));
        }
    }
    let mut already_equal = 0;
    let mut seen_boot = std::collections::BTreeSet::new();
    for row in boot {
        let state = row.state;
        let id = state.gacha_id;
        if !seen_boot.insert(id) {
            return Err(invalid(format!("duplicate boot banner {id}")));
        }
        let kind = if let Some((old, guarantee, kind)) = captured.get(&id) {
            if (
                old.gacha_times,
                old.has_full_pick,
                old.is_free,
                old.choose_pool_id,
                *guarantee,
            ) != (
                state.gacha_times,
                state.has_full_pick,
                state.is_free,
                state.choose_pool_id,
                row.guarantee,
            ) {
                return Err(invalid(format!(
                    "boot and history disagree for banner {id}"
                )));
            }
            if old == &state {
                already_equal += 1;
            }
            *kind
        } else {
            None
        };
        captured.insert(id, (state, row.guarantee, kind));
    }

    let mut pity = BTreeMap::<u32, GachaPityRow>::new();
    let mut banners = BTreeMap::<u32, BannerState>::new();
    for (id, (state, remaining, kind)) in captured {
        let (key, cap) = banner_rule(catalog, id, kind)?;
        // Zero remaining on an untouched banner supplies no pity observation.
        if state.gacha_times != 0 || remaining != 0 {
            let count = cap
                .checked_sub(remaining)
                .ok_or_else(|| invalid(format!("guarantee exceeds cap for banner {id}")))?;
            if pity.get(&key).is_some_and(|p| p.pity_count != count) {
                return Err(invalid(format!("conflicting retained pity for key {key}")));
            }
            pity.insert(
                key,
                GachaPityRow {
                    pity_key: key,
                    pity_count: count,
                    ..Default::default()
                },
            );
        }
        banners.insert(id, state);
    }

    // V22 never merged retained draws into its runtime totals. Legacy direct
    // counters belong to their banner. Shared totals need an exact record split.
    let mut records = input.record_counts;
    for (counters, old_state) in input.legacy {
        let key = counters.pity_key;
        let attributed = if matches!(key, PITY_KEY_LIMITED_CHAR | PITY_KEY_LIMITED_POSTER) {
            let grouped: Vec<_> = records
                .iter()
                .filter_map(|(&id, &count)| {
                    (banner_rule(catalog, id, None).ok()?.0 == key).then_some((id, count))
                })
                .collect();
            if grouped.iter().map(|&(_, n)| u64::from(n)).sum::<u64>()
                != u64::from(old_state.gacha_times)
                || (grouped.len() != 1
                    && (old_state.has_full_pick
                        || old_state.optional_up_item != 0
                        || old_state.optional_value != 0
                        || old_state.choose_pool_id != 0))
            {
                return Err(invalid(format!(
                    "cannot attribute legacy shared state {key} to banners"
                )));
            }
            grouped
        } else {
            vec![(key, old_state.gacha_times)]
        };
        for (id, draws) in attributed {
            if records.remove(&id).is_some_and(|n| n > draws) {
                return Err(invalid(format!(
                    "legacy records exceed counter for banner {id}"
                )));
            }
            let state = banners.entry(id).or_insert_with(|| BannerState {
                gacha_id: id,
                ..Default::default()
            });
            state.gacha_times = state
                .gacha_times
                .checked_add(draws)
                .ok_or_else(|| invalid("draw total overflow"))?;
            state.has_full_pick |= old_state.has_full_pick;
            if old_state.optional_up_item != 0 || old_state.optional_value != 0 {
                state.optional_up_item = old_state.optional_up_item;
                state.optional_value = old_state.optional_value;
            }
            if old_state.choose_pool_id != 0 {
                state.choose_pool_id = old_state.choose_pool_id;
            }
        }
        if old_state.gacha_times != 0 || !pity.contains_key(&key) {
            pity.insert(key, counters);
        }
    }
    if !records.is_empty() {
        return Err(invalid("legacy draw records have no attributable state"));
    }
    for state in banners.values() {
        tx.save_banner_state(player, state).await?;
    }
    for counters in pity.values() {
        tx.save_gacha_pity(player, counters).await?;
    }
    let receipt = GachaImportReceipt {
        history_rows: counts.0,
        boot_rows: counts.1,
        legacy_rows: counts.2,
        already_equal,
        source_sha256,
        catalog_sha256: catalog.manifest_sha256().to_owned(),
        normalized_sha256: digest(&(&banners, &pity))?,
    };
    tx.record_gacha_import(player, &receipt).await
}

fn digest(value: &impl serde::Serialize) -> Result<String, StoreError> {
    serde_json::to_vec(value)
        .map(|bytes| sha256(&bytes))
        .map_err(invalid)
}
