use crate::{
    MutationEffect, ServiceError, finish,
    handlers::{
        item_ops::{
            GrantOutcome, ITEM_STARSTONE, InventoryDebits, NewCharacter, OK, grant_items,
            map_status, push_grant_notices, reply_bytes, stack_detail,
        },
        progression::ProgressionRepository,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, OutboundCommand, Repository, StoreError,
        SubsystemHandler, UnitOfWork,
    },
    settlement::{SettlementReceiptRepository, replay},
};
use lh_catalog::{Catalog, GachaBannerTemplate};
use lh_domain::{
    DomainError,
    gacha::{
        GachaDrawInput, GachaDrawOutcome, GachaMechanism, GachaTier, LocalRules,
        draw_step_with_hard_up, shared_pity_key, validate_full_pick,
    },
};
use lh_proto::{commands as cmd, pb};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde_json::Value;
use std::future::Future;

mod import;
use import::ensure_imported;
pub use import::{GachaImport, GachaImportReceipt, reconcile_gacha};

pub struct Gacha;

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn ten_pull_entropy_is_distinct_for_every_roll_and_choice() {
        let values: BTreeSet<_> = (0..10)
            .flat_map(|ordinal| {
                let (tier, featured, item) = draw_entropy(17, ordinal);
                [tier, featured, item]
            })
            .collect();
        assert_eq!(values.len(), 30);
    }

    #[test]
    #[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
    fn pinned_limited_ten_pull_uses_sr_poster_pool_and_guaranteed_explorer() {
        let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&root).unwrap();
        let banner = catalog.gacha_banner(3023).unwrap();
        let sr_posters = catalog.gacha_reward_pool_items(100);
        let sr_explorers = catalog.gacha_reward_pool_items(300);
        let results: Vec<_> = (0..10)
            .map(|ordinal| {
                let (_, _, choice) = draw_entropy(17, ordinal);
                let tier = if ordinal == 9 {
                    GachaTier::Sr
                } else {
                    GachaTier::Common
                };
                pick_draw_item(&catalog, &banner, tier, false, 0, choice, Some(7), false).unwrap()
            })
            .collect();
        assert_eq!(results.len(), 10);
        assert!(results[..9].iter().all(|id| sr_posters.contains(id)));
        assert!(results[..9].iter().copied().collect::<BTreeSet<_>>().len() > 5);
        assert!(sr_explorers.contains(&results[9]));
        assert_eq!(
            pick_draw_item(
                &catalog,
                &banner,
                GachaTier::Ssr,
                true,
                0,
                17,
                Some(7),
                false
            )
            .unwrap(),
            202002
        );
    }

    #[test]
    fn sort_gacha_results_places_ssr_char_before_sr_char_and_posters() {
        let detail = |id: u32, tag: i32, q: u32| pb::ItemDetail {
            main_item: Some(pb::ItemInfo {
                item_id: id,
                item_tag: tag,
                ..Default::default()
            }),
            extra_quality: q,
            ..Default::default()
        };
        let mut cards = vec![
            detail(10_030, 5, 3),
            detail(102_001, 7, 3),
            detail(10_040, 5, 4),
            detail(202_002, 7, 4),
        ];
        sort_gacha_results(&mut cards);
        let ids: Vec<u32> = cards
            .iter()
            .map(|c| c.main_item.as_ref().unwrap().item_id)
            .collect();
        assert_eq!(ids, vec![202_002, 102_001, 10_040, 10_030]);
    }

    #[test]
    #[ignore = "requires the pinned CN Nov25 catalog via LH_TEST_CN_CATALOG"]
    fn pinned_gacha_contract_quality_defaults_vouchers_and_rewards() {
        let root = std::path::PathBuf::from(std::env::var_os("LH_TEST_CN_CATALOG").unwrap());
        let catalog = Catalog::load_cn_nov25(&root).unwrap();
        assert_eq!(item_quality(&catalog, 202_002), Some(4));
        assert_eq!(item_quality(&catalog, 102_001), Some(3));
        assert_eq!(catalog.character_max_star(202_002), 5);
        assert!(catalog.character_repeat_item(202_002).is_some());

        let (_max_level, hair, clothes, _hat, _orn, skills) =
            crate::character_projection::default_character_setup(&catalog, 202_002);
        assert!(hair > 0 && clothes > 0);
        assert!(!skills.is_empty());

        assert_eq!(
            catalog.gacha_fashion_voucher(3, true, false, 4),
            Some((107, 1500))
        );
        assert_eq!(
            catalog.gacha_fashion_voucher(3, true, false, 3),
            Some((107, 500))
        );
        assert_eq!(
            catalog.gacha_fashion_voucher(3, false, true, 4),
            Some((107, 500))
        );
        assert_eq!(
            catalog.gacha_fashion_voucher(3, false, true, 3),
            Some((107, 50))
        );
        assert_eq!(catalog.gacha_fashion_voucher(5, true, false, 4), None);

        assert_eq!(
            catalog.gacha_config_reward("Gacha_Character_Quality4_Reward"),
            Some((111, 16))
        );
        assert_eq!(
            catalog.gacha_config_reward("Gacha_Character_Quality3_Reward"),
            Some((111, 3))
        );
        assert_eq!(
            catalog.gacha_config_reward("Gacha_Character_FullStarQuality4_Reward"),
            Some((111, 40))
        );
        assert_eq!(
            catalog.gacha_config_reward("Gacha_Character_FullStarQuality3_Reward"),
            Some((111, 12))
        );
        assert_eq!(
            catalog.gacha_config_reward("Gacha_Poster_Quality4_Reward"),
            Some((111, 20))
        );
        assert_eq!(
            catalog.gacha_config_reward("Gacha_Poster_Quality3_Reward"),
            Some((112, 15))
        );
    }
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct GachaPityRow {
    pub pity_key: u32,
    pub pity_count: u32,
    pub sr_pity_count: u32,
    pub big_guarantee_active: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct BannerState {
    #[serde(rename = "gachaId")]
    pub gacha_id: u32,
    #[serde(rename = "gachaTimes", default)]
    pub gacha_times: u32,
    #[serde(rename = "hasFullPick", default)]
    pub has_full_pick: bool,
    #[serde(rename = "isFree", default)]
    pub is_free: bool,
    #[serde(rename = "optionalUpItem", default)]
    pub optional_up_item: u32,
    #[serde(rename = "optionalValue", default)]
    pub optional_value: u32,
    #[serde(default)]
    pub choose_pool_id: u32,
}

#[derive(Clone, Debug)]
pub struct GachaRecordRow {
    pub gacha_id: u32,
    pub item_id: u32,
    pub gacha_time: i64,
}

pub trait GachaReader: Sync {
    fn list_gacha_pity(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<GachaPityRow>, StoreError>> + Send;

    fn list_gacha_records_page(
        &self,
        player: PlayerId,
        gacha_id: u32,
        offset: u32,
        limit: u32,
    ) -> impl Future<Output = Result<(u32, Vec<GachaRecordRow>), StoreError>> + Send;
}

pub trait GachaRepository:
    crate::handlers::progression::ProgressionRepository + crate::settlement::SettlementReceiptRepository
{
    fn read_gacha_import(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Option<GachaImport>, StoreError>> + Send;

    fn record_gacha_import(
        &mut self,
        player: PlayerId,
        receipt: &GachaImportReceipt,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_banner_state(
        &mut self,
        player: PlayerId,
        gacha_id: u32,
    ) -> impl Future<Output = Result<BannerState, StoreError>> + Send;

    fn save_banner_state(
        &mut self,
        player: PlayerId,
        state: &BannerState,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn load_gacha_pity(
        &mut self,
        player: PlayerId,
        pity_key: u32,
    ) -> impl Future<Output = Result<Option<GachaPityRow>, StoreError>> + Send;

    fn save_gacha_pity(
        &mut self,
        player: PlayerId,
        row: &GachaPityRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn insert_gacha_record(
        &mut self,
        player: PlayerId,
        row: &GachaRecordRow,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn character_star(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> impl Future<Output = Result<Option<u32>, StoreError>> + Send;

    fn has_owned_poster(
        &mut self,
        player: PlayerId,
        poster_id: u32,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn list_gacha_records_all(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<GachaRecordRow>, StoreError>> + Send;

    fn add_banner_draw_count(
        &mut self,
        player: PlayerId,
        gacha_id: u32,
        delta: u32,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for Gacha
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    const REQUESTS: &'static [MsgId] = &[
        cmd::GACHA_REQ,
        cmd::GACHA_FULL_PICK_REQ,
        cmd::GACHA_RECORD_REQ,
        cmd::OPTIONAL_UP_POOL_ITEM_REQ,
        cmd::CHOOSE_GACHA_REQ,
    ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::GACHA_REQ => handle_gacha(ctx, frame).await,
            cmd::GACHA_FULL_PICK_REQ => handle_full_pick(ctx, frame).await,
            cmd::GACHA_RECORD_REQ => handle_record(ctx, frame).await,
            cmd::OPTIONAL_UP_POOL_ITEM_REQ => handle_optional_up(ctx, frame).await,
            cmd::CHOOSE_GACHA_REQ => handle_choose_gacha(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

fn gacha_info(state: &BannerState, guarantee: u32) -> pb::GachaInfo {
    pb::GachaInfo {
        gacha_id: state.gacha_id,
        gacha_times: state.gacha_times,
        has_full_pick: state.has_full_pick,
        is_free: state.is_free,
        optional_up_item: state.optional_up_item,
        optional_value: state.optional_value,
        guarantee,
        choose_pool_id: state.choose_pool_id,
    }
}

fn build_gacha_info(
    banner: &GachaBannerTemplate,
    pity: &GachaPityRow,
    state: &BannerState,
) -> pb::GachaInfo {
    gacha_info(
        state,
        banner_ssr_cap(banner).saturating_sub(pity.pity_count),
    )
}

pub(crate) fn project_list(
    catalog: &Catalog,
    pity: &[GachaPityRow],
    states: &[BannerState],
) -> pb::GachaListRsp {
    let banners = catalog.gacha_all_banners();
    let gachas = if banners.is_empty() {
        states
            .iter()
            .map(|state| {
                let remaining = pity
                    .iter()
                    .find(|p| p.pity_key == state.gacha_id)
                    .map_or(LocalRules::SSR_CAP_V1, |p| {
                        LocalRules::SSR_CAP_V1.saturating_sub(p.pity_count)
                    });
                gacha_info(state, remaining)
            })
            .collect()
    } else {
        banners
            .into_iter()
            .filter_map(|banner| {
                let id = banner.gacha_id;
                let fallback = BannerState {
                    gacha_id: id,
                    ..Default::default()
                };
                let state = states
                    .iter()
                    .find(|s| s.gacha_id == id)
                    .unwrap_or(&fallback);
                if !locally_available_with_state(catalog, &banner, state.gacha_times, None) {
                    return None;
                }
                let key = shared_pity_key(id, banner.ui_gacha_type);
                let empty = GachaPityRow {
                    pity_key: key,
                    ..Default::default()
                };
                let counters = pity.iter().find(|p| p.pity_key == key).unwrap_or(&empty);
                Some(build_gacha_info(&banner, counters, state))
            })
            .collect()
    };
    pb::GachaListRsp { status: OK, gachas }
}

fn banner_window_matches(
    catalog: &Catalog,
    gacha_id: u32,
    now_secs: Option<i64>,
    require_explicit: bool,
) -> bool {
    let (open, close) = catalog.gacha_banner_window(gacha_id);
    if require_explicit && (open.is_none() || close.is_none()) {
        return false;
    }
    let Some(now) = now_secs else {
        const LOCAL_GACHA_CUTOFF: &str = "2026-11-01";
        return gacha_id >= 900_000
            || catalog
                .row("Gacha", "info", gacha_id)
                .and_then(|r| r.get("closing_time"))
                .and_then(Value::as_str)
                .is_none_or(|closing| closing >= LOCAL_GACHA_CUTOFF);
    };
    open.is_none_or(|s| s <= now) && close.is_none_or(|e| e > now)
}

fn mechanism_is_visible(
    catalog: &Catalog,
    banner: &GachaBannerTemplate,
    gacha_times: u32,
    now_secs: Option<i64>,
) -> bool {
    match GachaMechanism::from_ui_type(banner.ui_gacha_type) {
        GachaMechanism::NoviceDiscount => {
            banner_window_matches(catalog, banner.gacha_id, now_secs, false)
                && (banner.max_times == 0 || gacha_times < banner.max_times)
        }
        GachaMechanism::NoviceSelector => {
            banner_window_matches(catalog, banner.gacha_id, now_secs, false)
                && (banner.max_times == 0 || gacha_times < banner.max_times)
        }
        GachaMechanism::StandardCharacter => {
            banner_window_matches(catalog, banner.gacha_id, now_secs, false)
        }
        GachaMechanism::LimitedCharacter | GachaMechanism::PosterGacha => banner_window_matches(
            catalog,
            banner.gacha_id,
            now_secs,
            banner.gacha_id < 900_000,
        ),
        GachaMechanism::SpecialPool => {
            let require_explicit = banner.ui_gacha_type != 5;
            banner_window_matches(catalog, banner.gacha_id, now_secs, require_explicit)
        }
    }
}

fn locally_available_with_state(
    catalog: &Catalog,
    banner: &GachaBannerTemplate,
    gacha_times: u32,
    now_secs: Option<i64>,
) -> bool {
    mechanism_is_visible(catalog, banner, gacha_times, now_secs)
}

pub fn locally_available_at(catalog: &Catalog, gacha_id: u32, now_secs: i64) -> bool {
    is_banner_visible(catalog, gacha_id, 0, now_secs)
}

pub fn is_banner_visible(
    catalog: &Catalog,
    gacha_id: u32,
    gacha_times: u32,
    now_secs: i64,
) -> bool {
    catalog.gacha_banner(gacha_id).is_some_and(|banner| {
        locally_available_with_state(catalog, &banner, gacha_times, Some(now_secs))
    })
}

fn window_open_for_draw(catalog: &Catalog, banner: &GachaBannerTemplate, now_secs: i64) -> bool {
    let require_explicit = banner.gacha_id < 900_000
        && (matches!(
            GachaMechanism::from_ui_type(banner.ui_gacha_type),
            GachaMechanism::LimitedCharacter | GachaMechanism::PosterGacha
        ) || !matches!(banner.ui_gacha_type, 1 | 2 | 5 | 6));
    banner_window_matches(catalog, banner.gacha_id, Some(now_secs), require_explicit)
}

pub(crate) fn novice_completed(banner: &GachaBannerTemplate, total_draws: u32) -> bool {
    matches!(
        GachaMechanism::from_ui_type(banner.ui_gacha_type),
        GachaMechanism::NoviceDiscount | GachaMechanism::NoviceSelector
    ) && banner.max_times > 0
        && total_draws >= banner.max_times
}

fn banner_ssr_cap(banner: &GachaBannerTemplate) -> u32 {
    match GachaMechanism::from_ui_type(banner.ui_gacha_type) {
        GachaMechanism::NoviceDiscount if banner.max_times > 0 => {
            banner.max_times.min(LocalRules::SSR_CAP_V1)
        }
        GachaMechanism::NoviceSelector if banner.max_times > 0 => {
            banner.max_times.min(LocalRules::SSR_CAP_V1)
        }
        _ => LocalRules::SSR_CAP_V1,
    }
}

fn check_limit_for_mechanism(
    banner: &GachaBannerTemplate,
    state: &BannerState,
    draw_count: u32,
) -> Result<(), DomainError> {
    match GachaMechanism::from_ui_type(banner.ui_gacha_type) {
        GachaMechanism::NoviceDiscount | GachaMechanism::NoviceSelector => {
            if banner.max_times > 0
                && state.gacha_times.saturating_add(draw_count) > banner.max_times
            {
                return Err(DomainError::LimitReached);
            }
            Ok(())
        }
        GachaMechanism::StandardCharacter
        | GachaMechanism::LimitedCharacter
        | GachaMechanism::PosterGacha
        | GachaMechanism::SpecialPool => {
            if banner.max_times > 0
                && state.gacha_times.saturating_add(draw_count) > banner.max_times
            {
                return Err(DomainError::LimitReached);
            }
            Ok(())
        }
    }
}

fn banner_primary_tag(catalog: &Catalog, banner: &GachaBannerTemplate) -> Option<i32> {
    match GachaMechanism::from_ui_type(banner.ui_gacha_type) {
        GachaMechanism::NoviceDiscount
        | GachaMechanism::LimitedCharacter
        | GachaMechanism::NoviceSelector => Some(7),
        GachaMechanism::PosterGacha => Some(5),
        GachaMechanism::StandardCharacter => catalog
            .gacha_reward_pool_items(banner.big_guarantee_pool_id)
            .first()
            .and_then(|&id| catalog.item_tag(id))
            .filter(|tag| matches!(tag, 5 | 7)),
        GachaMechanism::SpecialPool => None,
    }
}

fn resolve_pity_for_mechanism(
    mechanism: GachaMechanism,
    pity: &GachaPityRow,
    ssr_cap: u32,
    sr_cap: u32,
    roll_bps: u32,
    featured_bps: u32,
    limited_tag: bool,
) -> GachaDrawOutcome {
    let hard_up = matches!(
        mechanism,
        GachaMechanism::LimitedCharacter
            | GachaMechanism::PosterGacha
            | GachaMechanism::NoviceSelector
    );
    let mut out = draw_step_with_hard_up(
        GachaDrawInput {
            cur_ssr_pity: pity.pity_count,
            cur_sr_pity: pity.sr_pity_count,
            big_guarantee_active: pity.big_guarantee_active,
            ssr_cap,
            sr_cap,
            roll_bps,
            ssr_bps: LocalRules::SSR_BPS_V1,
            sr_bps: LocalRules::sr_bps_v1(limited_tag),
            featured_roll_bps: featured_bps,
        },
        hard_up,
    );
    if !hard_up && out.tier == GachaTier::Ssr {
        out.won_featured = false;
        out.next_big_guarantee = false;
    }
    out
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn draw_entropy(seed: u64, ordinal: u32) -> (u64, u64, u64) {
    let ordinal = u64::from(ordinal) * 3;
    (
        splitmix64(seed.wrapping_add(ordinal)),
        splitmix64(seed.wrapping_add(ordinal + 1)),
        splitmix64(seed.wrapping_add(ordinal + 2)),
    )
}

fn collect_pool_items(
    catalog: &Catalog,
    banner: &GachaBannerTemplate,
    now_secs: Option<i64>,
) -> Vec<u32> {
    let mut items = Vec::new();
    for sub in catalog.gacha_pool_subpools(banner.pool_id) {
        items.extend(catalog.gacha_reward_pool_items_at(sub, now_secs));
    }
    if items.is_empty() && banner.big_guarantee_pool_id != 0 {
        items.extend(catalog.gacha_reward_pool_items_at(banner.big_guarantee_pool_id, now_secs));
    }
    if items.is_empty()
        && let Some(featured) = banner.featured_item_id
    {
        items.push(featured);
    }
    items
}

fn pick_special_pool_item(
    catalog: &Catalog,
    banner: &GachaBannerTemplate,
    state: &mut BannerState,
    roll_bps: u32,
    choice_entropy: u64,
    need_fashion_guarantee: bool,
    now_secs: i64,
) -> Result<(u32, bool), StoreError> {
    // `招募说明` for `4000 罗塔优选`:
    // 40004 Fashion = 2% (200 bps), 40003 Gold Weapon = 4% (400 bps),
    // 40002 Purple Weapon = 35% (3500 bps), 40001 Furniture = 50% (5000 bps), 40000 Dye = 9% (900 bps).
    // Wishlist (`optional_up_item`): 500 bps * (optional_value + 1), accumulating +5% per miss in a 10-pull.
    if state.optional_up_item != 0 {
        let boost_bps = state
            .optional_value
            .saturating_add(1)
            .saturating_mul(500)
            .min(10_000);
        if roll_bps < boost_bps {
            state.optional_value = 0;
            let is_fashion = catalog.item_tag(state.optional_up_item) == Some(21);
            return Ok((state.optional_up_item, is_fashion));
        }
        state.optional_value = state.optional_value.saturating_add(1);
    }
    let subpools = catalog.gacha_pool_subpools(banner.pool_id);
    if need_fashion_guarantee || roll_bps < 200 {
        let fashion = subpools
            .iter()
            .find(|&&id| id == 40_004)
            .map(|&id| catalog.gacha_reward_pool_items_at(id, Some(now_secs)))
            .unwrap_or_default();
        if !fashion.is_empty() {
            let idx = usize::try_from(choice_entropy % (fashion.len() as u64)).unwrap_or(0);
            return Ok((fashion[idx], true));
        }
    }
    let target_sub = if roll_bps < 600 {
        40_003
    } else if roll_bps < 4_100 {
        40_002
    } else if roll_bps < 9_100 {
        40_001
    } else {
        40_000
    };
    let mut candidates = if subpools.contains(&target_sub) {
        catalog.gacha_reward_pool_items_at(target_sub, Some(now_secs))
    } else {
        Vec::new()
    };
    if candidates.is_empty() {
        candidates = collect_pool_items(catalog, banner, Some(now_secs));
    }
    if candidates.is_empty() {
        return Err(StoreError::MissingConfig);
    }
    let idx = usize::try_from(choice_entropy % (candidates.len() as u64)).unwrap_or(0);
    let chosen = candidates[idx];
    let is_fashion = catalog.item_tag(chosen) == Some(21);
    Ok((chosen, is_fashion))
}

fn is_stub_character(catalog: &Catalog, id: u32) -> bool {
    let Some(row) = catalog.character_row(id) else {
        return false;
    };
    row.get("asset_full_name")
        .and_then(Value::as_str)
        .is_some_and(str::is_empty)
        || row
            .get("spell_i_ds")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}

/// The limited item a banner is about, when the tables name one.
fn featured_item(catalog: &Catalog, banner: &GachaBannerTemplate) -> Option<u32> {
    banner.featured_item_id.or_else(|| {
        let pool = catalog.gacha_reward_pool_items(banner.big_guarantee_pool_id);
        (matches!(banner.ui_gacha_type, 3 | 4) && pool.len() == 1).then(|| pool[0])
    })
}

#[expect(clippy::too_many_arguments)]
fn pick_draw_item(
    catalog: &Catalog,
    banner: &GachaBannerTemplate,
    tier: GachaTier,
    won_featured: bool,
    optional_up_item: u32,
    entropy: u64,
    primary_tag: Option<i32>,
    secondary_ssr: bool,
) -> Result<u32, StoreError> {
    let guarantee_pool = catalog.gacha_reward_pool_items(banner.big_guarantee_pool_id);
    let featured = featured_item(catalog, banner);
    if tier == GachaTier::Ssr && won_featured {
        if let Some(featured) = featured {
            return Ok(featured);
        }
        if optional_up_item != 0 {
            return Ok(optional_up_item);
        }
    }
    let all = collect_pool_items(catalog, banner, None);
    let wanted_quality = match tier {
        GachaTier::Ssr => 4,
        GachaTier::Sr => 3,
        GachaTier::Common if primary_tag.is_some() => {
            if secondary_ssr {
                4
            } else {
                3
            }
        }
        GachaTier::Common => 2,
    };
    let wanted_tag = primary_tag.map(|tag| match tier {
        GachaTier::Ssr => tag,
        GachaTier::Sr => 7,
        GachaTier::Common if secondary_ssr => {
            if tag == 7 {
                5
            } else {
                7
            }
        }
        GachaTier::Common => 5,
    });
    let mut tier_candidates: Vec<u32> = all
        .iter()
        .copied()
        .filter(|&id| {
            item_quality(catalog, id) == Some(wanted_quality)
                && wanted_tag.is_none_or(|tag| catalog.item_tag(id) == Some(tag))
        })
        .collect();
    if tier_candidates.is_empty() && tier == GachaTier::Common && primary_tag.is_none() {
        // Coin banners (e.g. `4000`) use `quality == 1` common pools instead of `2`.
        tier_candidates = all
            .iter()
            .copied()
            .filter(|&id| item_quality(catalog, id).is_some_and(|q| q <= 2))
            .collect();
    }
    if tier == GachaTier::Ssr
        && !won_featured
        && let Some(featured) = featured
        && tier_candidates.iter().any(|&id| id != featured)
    {
        tier_candidates.retain(|&id| id != featured);
    }
    if tier_candidates.is_empty() && tier == GachaTier::Ssr && banner.big_guarantee_pool_id != 0 {
        tier_candidates = guarantee_pool;
    }
    if tier_candidates.is_empty() {
        tier_candidates = all;
    }
    let non_stubs: Vec<u32> = tier_candidates
        .iter()
        .copied()
        .filter(|&id| !is_stub_character(catalog, id))
        .collect();
    if !non_stubs.is_empty() {
        tier_candidates = non_stubs;
    }
    if tier_candidates.is_empty() {
        return Err(StoreError::MissingConfig);
    }
    let idx = usize::try_from(entropy % (tier_candidates.len() as u64)).unwrap_or(0);
    Ok(tier_candidates[idx])
}

fn item_quality(catalog: &Catalog, item_id: u32) -> Option<u32> {
    catalog.item_quality(item_id)
}

fn dup_character_fallback(quality: u32, full_star: bool) -> (u32, u32) {
    match (full_star, quality) {
        (true, q) if q >= 4 => (111, 40),
        (true, 3) => (111, 12),
        (false, q) if q >= 4 => (111, 16),
        (false, 3) => (111, 3),
        _ => (112, 1),
    }
}

fn dup_poster_fallback(quality: u32) -> (u32, u32) {
    if quality >= 4 {
        (111, 20)
    } else if quality == 3 {
        (112, 15)
    } else {
        (112, 1)
    }
}

async fn grant_extra_stack(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
    item_id: u32,
    count: u32,
    extras: &mut Vec<pb::ItemInfo>,
    outcome: &mut GrantOutcome,
) -> Result<(), ServiceError> {
    let mut g = grant_items(tx, catalog, player, &[(item_id, count)]).await?;
    for d in g.details.drain(..) {
        if let Some(info) = d.main_item {
            extras.push(info);
        }
    }
    outcome.pack_items.extend(g.pack_items);
    outcome.new_unlock_functions.extend(g.new_unlock_functions);
    if g.player_level_exp.is_some() {
        outcome.player_level_exp = g.player_level_exp;
    }
    Ok(())
}

fn sort_gacha_results(items: &mut [pb::ItemDetail]) {
    // Matches client UI_Gacha_ViewCtrl.Set_Gacha_Reward_Item:
    // primary entities (Character=7 / Fashion=21) first, then descending ShowQuality (extra_quality).
    items.sort_by(|a, b| {
        let key = |d: &pb::ItemDetail| {
            let is_primary = d
                .main_item
                .as_ref()
                .is_some_and(|m| matches!(m.item_tag, 7 | 21));
            (is_primary, d.extra_quality)
        };
        key(b).cmp(&key(a))
    });
}

async fn grant_drawn_item(
    tx: &mut impl GachaRepository,
    catalog: &Catalog,
    player: PlayerId,
    ui_gacha_type: u32,
    item_id: u32,
    outcome: &mut GrantOutcome,
) -> Result<(), ServiceError> {
    let is_character =
        catalog.character_row(item_id).is_some() || catalog.item_tag(item_id) == Some(7);
    let is_poster = !is_character && catalog.item_tag(item_id) == Some(5);
    let quality = item_quality(catalog, item_id).unwrap_or(3);

    if is_character {
        let existing_star = tx.character_star(player, item_id).await?;
        let (max_level, hair, clothes, hat, orn, skills) =
            crate::character_projection::default_character_setup(catalog, item_id);
        let nc = NewCharacter {
            character_id: item_id,
            max_level,
            hair,
            clothes,
            hat,
            orn,
            skills: &skills,
        };
        if existing_star.is_none() && tx.grant_character(player, &nc).await? {
            let char_info = pb::ItemInfo {
                item_id,
                item_tag: pb::EBagItemTag::Card as i32,
                is_new: true,
                temp_pack_index: 0,
                item: Some(pb::item_info::Item::Character(
                    crate::character_projection::new_character_wire(
                        item_id, max_level, hat, hair, clothes, orn, &skills,
                    ),
                )),
            };
            let mut detail = pb::ItemDetail {
                main_item: Some(char_info.clone()),
                extra_quality: quality,
                ..Default::default()
            };
            if let Some((v_id, v_cnt)) =
                catalog.gacha_fashion_voucher(ui_gacha_type, true, false, quality)
            {
                grant_extra_stack(
                    tx,
                    catalog,
                    player,
                    v_id,
                    v_cnt,
                    &mut detail.extras,
                    outcome,
                )
                .await?;
            }
            outcome.details.push(detail);
            let mut emitted_fashions = Vec::new();
            for fashion_id in [hat, hair, clothes, orn] {
                if fashion_id > 0 && !emitted_fashions.contains(&fashion_id) {
                    emitted_fashions.push(fashion_id);
                    outcome.pack_items.push(pb::ItemDetail {
                        main_item: Some(pb::ItemInfo {
                            item_id: fashion_id,
                            item_tag: pb::EBagItemTag::Fashion as i32,
                            is_new: true,
                            temp_pack_index: 0,
                            item: Some(pb::item_info::Item::Outfit(pb::Outfit {
                                outfit_id: fashion_id,
                                dye_schemes: tx
                                    .outfit_dye_plans(player, fashion_id)
                                    .await?
                                    .iter()
                                    .map(crate::character_projection::dye_scheme_to_wire)
                                    .collect(),
                            })),
                        }),
                        extra_quality: catalog.item_quality(fashion_id).unwrap_or(0),
                        ..Default::default()
                    });
                }
            }
            outcome.pack_items.push(pb::ItemDetail {
                main_item: Some(char_info),
                extra_quality: quality,
                ..Default::default()
            });
            return Ok(());
        }

        let star = existing_star.unwrap_or(0);
        let max_star = catalog.character_max_star(item_id);
        let full_star = star >= max_star;
        let q = quality.min(4);
        let mut detail = stack_detail(catalog, item_id, 1);
        detail.extra_quality = quality;

        if let Some((v_id, v_cnt)) =
            catalog.gacha_fashion_voucher(ui_gacha_type, true, false, quality)
        {
            grant_extra_stack(
                tx,
                catalog,
                player,
                v_id,
                v_cnt,
                &mut detail.extras,
                outcome,
            )
            .await?;
        }

        if full_star {
            let key = format!("Gacha_Character_FullStarQuality{q}_Reward");
            let (conv_id, conv_cnt) = catalog
                .gacha_config_reward(&key)
                .unwrap_or_else(|| dup_character_fallback(q, true));
            grant_extra_stack(
                tx,
                catalog,
                player,
                conv_id,
                conv_cnt,
                &mut detail.transformed_item,
                outcome,
            )
            .await?;
        } else {
            let repeat_id = catalog.character_repeat_item(item_id);
            if let Some(shard_id) = repeat_id {
                grant_extra_stack(
                    tx,
                    catalog,
                    player,
                    shard_id,
                    3,
                    &mut detail.transformed_item,
                    outcome,
                )
                .await?;
            }
            let key = format!("Gacha_Character_Quality{q}_Reward");
            let (bottle_id, bottle_cnt) = catalog
                .gacha_config_reward(&key)
                .unwrap_or_else(|| dup_character_fallback(q, false));
            let target = if repeat_id.is_some() {
                &mut detail.extras
            } else {
                &mut detail.transformed_item
            };
            grant_extra_stack(tx, catalog, player, bottle_id, bottle_cnt, target, outcome).await?;
        }
        outcome.details.push(detail);
        return Ok(());
    }

    if is_poster {
        let already_owned = tx.has_owned_poster(player, item_id).await?;
        let mut g = grant_items(tx, catalog, player, &[(item_id, 1)]).await?;
        let mut detail = g
            .details
            .pop()
            .unwrap_or_else(|| stack_detail(catalog, item_id, 1));
        detail.extra_quality = quality;
        if let Some(main) = detail.main_item.as_mut() {
            main.is_new = !already_owned;
        }
        for pack in &mut g.pack_items {
            pack.extra_quality = quality;
            if let Some(main) = pack.main_item.as_mut() {
                main.is_new = !already_owned;
            }
        }
        outcome.pack_items.extend(g.pack_items);
        outcome.new_unlock_functions.extend(g.new_unlock_functions);

        if let Some((v_id, v_cnt)) =
            catalog.gacha_fashion_voucher(ui_gacha_type, false, true, quality)
        {
            grant_extra_stack(
                tx,
                catalog,
                player,
                v_id,
                v_cnt,
                &mut detail.extras,
                outcome,
            )
            .await?;
        }
        if already_owned {
            let q = quality.min(4);
            let key = format!("Gacha_Poster_Quality{q}_Reward");
            let (conv_id, conv_cnt) = catalog
                .gacha_config_reward(&key)
                .unwrap_or_else(|| dup_poster_fallback(q));
            grant_extra_stack(
                tx,
                catalog,
                player,
                conv_id,
                conv_cnt,
                &mut detail.extras,
                outcome,
            )
            .await?;
        }
        outcome.details.push(detail);
        return Ok(());
    }

    let mut g = grant_items(tx, catalog, player, &[(item_id, 1)]).await?;
    for d in &mut g.details {
        d.extra_quality = quality;
    }
    merge_grant_outcome(outcome, g);
    Ok(())
}

fn merge_grant_outcome(dst: &mut GrantOutcome, src: GrantOutcome) {
    dst.details.extend(src.details);
    dst.pack_items.extend(src.pack_items);
    dst.new_unlock_functions.extend(src.new_unlock_functions);
    if src.player_level_exp.is_some() {
        dst.player_level_exp = src.player_level_exp;
    }
}

// F06 containment until W2A establishes banner ownership and shared counter provenance.
// All writers take this gate inside the same transaction, including optional selections.
async fn load_pity(
    tx: &mut impl GachaRepository,
    player: PlayerId,
    pity_key: u32,
) -> Result<GachaPityRow, StoreError> {
    Ok(tx
        .load_gacha_pity(player, pity_key)
        .await?
        .unwrap_or(GachaPityRow {
            pity_key,
            ..Default::default()
        }))
}

async fn handle_gacha<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let req = pb::GachaReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let now = ctx.clock.unix_seconds();
    let Some(base_banner) = ctx
        .catalog
        .gacha_banner(req.gacha_id)
        .filter(|banner| window_open_for_draw(ctx.catalog, banner, now))
    else {
        let rsp = pb::GachaRsp {
            status: map_status(&ServiceError::Domain(DomainError::MissingConfig)),
            ..Default::default()
        };
        return Ok(reply_bytes(cmd::GACHA_RSP, rsp.status, rsp.encode_to_vec()));
    };
    let mechanism = GachaMechanism::from_ui_type(base_banner.ui_gacha_type);
    let pity_key = shared_pity_key(base_banner.gacha_id, base_banner.ui_gacha_type);
    let mut tx = ctx.store.begin().await?;
    let mut debits = InventoryDebits::default();
    let res: Result<
        (
            pb::GachaRsp,
            Option<GrantOutcome>,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(ctx.player, ctx.request_key, "gacha_draw", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        ensure_imported(&mut tx, ctx.catalog, ctx.player).await?;
        crate::onboarding::reconcile_v2_deferred_state_tx(&mut tx, ctx.catalog, ctx.player).await?;
        let mut pity = load_pity(&mut tx, ctx.player, pity_key).await?;
        let mut state = tx.load_banner_state(ctx.player, req.gacha_id).await?;
        let mut onboarding_to_advance = None;
        // The tutorial wish always gives Shi (102001). Source: `Gacha_QuestUnlock` ties the wish to
        // quest 100013, whose closing dialogue (`Dialog100013_End_0`) is Shi introducing herself.
        // The project owner, who played on the original server, confirmed it on 2026-12-27.
        let mut tutorial_forced_shi = false;
        if let Some((unlock_quest_id, unlock_banner_id)) = ctx.catalog.gacha_quest_unlock()
            && let Some(mut onboarding) = tx.load_onboarding(ctx.player).await?
            && onboarding.origin == crate::onboarding::ORIGIN_NEW_DAY0
            && !tx
                .has_onboarding_effect(ctx.player, 1, crate::onboarding::EFFECT_TUTORIAL_GACHA_SHI)
                .await?
        {
            if !tx.has_unlock_function(ctx.player, 100_000_007).await? {
                return Err(DomainError::NotEligible.into());
            }
            match tx
                .get_quest(ctx.player, unlock_quest_id)
                .await?
                .map(|q| q.status)
            {
                Some(status) if status == lh_domain::progression::QUEST_STATUS_IN_PROGRESS => {
                    if req.gacha_id != unlock_banner_id || !req.is_single {
                        return Err(DomainError::NotEligible.into());
                    }
                    if state.gacha_times == 0
                        && tx
                            .claim_onboarding_effect(
                                ctx.player,
                                1,
                                crate::onboarding::EFFECT_TUTORIAL_GACHA_SHI,
                                r#"{"banner_id":2000,"item_id":102001}"#,
                            )
                            .await?
                    {
                        tutorial_forced_shi = true;
                        onboarding.phase = crate::onboarding::PHASE_POST_GACHA.to_owned();
                        onboarding.last_checkpoint = onboarding.last_checkpoint.max(20);
                        onboarding_to_advance = Some(onboarding);
                    }
                }
                Some(status) if status >= lh_domain::progression::QUEST_STATUS_FINISH => {}
                _ => return Err(DomainError::NotEligible.into()),
            }
        }
        if novice_completed(&base_banner, state.gacha_times) {
            return Err(DomainError::LimitReached.into());
        }
        let effective_banner = if state.choose_pool_id != 0 {
            ctx.catalog
                .gacha_banner(state.choose_pool_id)
                .ok_or(StoreError::MissingConfig)?
        } else {
            base_banner.clone()
        };
        if effective_banner.gacha_id != base_banner.gacha_id {
            let allowed_child = base_banner
                .card_pool_range
                .contains(&effective_banner.gacha_id);
            let same_pool_available =
                allowed_child || window_open_for_draw(ctx.catalog, &effective_banner, now);
            if !same_pool_available {
                return Err(DomainError::MissingConfig.into());
            }
        }
        let draw_count = if req.is_single {
            effective_banner.method1_count.max(1)
        } else {
            effective_banner.method2_count.max(10)
        };
        check_limit_for_mechanism(&base_banner, &state, draw_count)?;
        let (raw_cost_id, raw_cost_num) = if req.is_single {
            (effective_banner.cost1_id, effective_banner.cost1_num)
        } else {
            (effective_banner.cost2_id, effective_banner.cost2_num)
        };
        let cost_id = if raw_cost_id != 0 {
            raw_cost_id
        } else if effective_banner.cost2_id != 0 {
            effective_banner.cost2_id
        } else {
            ITEM_STARSTONE
        };
        let cost_num = i64::from(raw_cost_num.max(if req.is_single { 1 } else { 8 }));

        let ssr_cap = banner_ssr_cap(&base_banner);
        let sr_cap = LocalRules::SR_CAP_V1;
        let seed = getrandom::u64().map_err(|_| StoreError::InvalidSceneRequest)?;
        let primary_tag = banner_primary_tag(ctx.catalog, &effective_banner);
        let mut items = Vec::new();
        let mut special_saw_fashion = false;
        if tutorial_forced_shi {
            let guaranteed_item = 102_001_u32;
            if ctx.catalog.item_tag(guaranteed_item).is_none() {
                return Err(StoreError::MissingConfig.into());
            }
            state.gacha_times = state
                .gacha_times
                .checked_add(1)
                .ok_or(DomainError::LimitReached)?;
            pity.pity_count = pity.pity_count.saturating_add(1);
            pity.sr_pity_count = 0;
            items.push(guaranteed_item);
            if let Some(onboarding) = onboarding_to_advance.as_ref() {
                tx.upsert_onboarding(onboarding).await?;
            }
        } else {
            for step in 0..draw_count {
                let (h1, h2, choice) = draw_entropy(seed, step);
                let roll_bps = u32::try_from(h1 % 10_000).unwrap_or(0);
                let featured_bps = u32::try_from(h2 % 10_000).unwrap_or(0);
                if mechanism == GachaMechanism::SpecialPool && base_banner.ui_gacha_type == 5 {
                    state.gacha_times = state
                        .gacha_times
                        .checked_add(1)
                        .ok_or(DomainError::LimitReached)?;
                    let need_fashion =
                        draw_count >= 10 && step + 1 == draw_count && !special_saw_fashion;
                    let (item_id, got_fashion) = pick_special_pool_item(
                        ctx.catalog,
                        &effective_banner,
                        &mut state,
                        roll_bps,
                        choice,
                        need_fashion,
                        now,
                    )?;
                    special_saw_fashion |= got_fashion;
                    if ctx.catalog.item_tag(item_id).is_none() {
                        return Err(StoreError::MissingConfig.into());
                    }
                    items.push(item_id);
                    continue;
                }
                let step_out = resolve_pity_for_mechanism(
                    mechanism,
                    &pity,
                    ssr_cap,
                    sr_cap,
                    roll_bps,
                    featured_bps,
                    primary_tag.is_some(),
                );
                pity.pity_count = step_out.next_ssr_pity;
                pity.sr_pity_count = step_out.next_sr_pity;
                pity.big_guarantee_active = step_out.next_big_guarantee;
                state.gacha_times = state
                    .gacha_times
                    .checked_add(1)
                    .ok_or(DomainError::LimitReached)?;

                let item_id = pick_draw_item(
                    ctx.catalog,
                    &effective_banner,
                    step_out.tier,
                    step_out.won_featured,
                    state.optional_up_item,
                    choice,
                    primary_tag,
                    LocalRules::ALT_SR_TAG_ROLL_V1.contains(&roll_bps),
                )?;
                // The other half of the draw can still land on the limited item, for one the player
                // chose or a pool that holds nothing else. Drawing it is what ends the count.
                let limited = featured_item(ctx.catalog, &effective_banner)
                    .or_else(|| (state.optional_up_item != 0).then_some(state.optional_up_item));
                if step_out.tier == GachaTier::Ssr && limited.is_none_or(|id| id == item_id) {
                    pity.pity_count = 0;
                }
                if state.optional_up_item != 0 && step_out.tier == GachaTier::Ssr {
                    if item_id == state.optional_up_item {
                        state.optional_value = 0;
                    } else {
                        state.optional_value = state.optional_value.saturating_add(1);
                    }
                }
                if ctx.catalog.item_tag(item_id).is_none() {
                    return Err(StoreError::MissingConfig.into());
                }
                items.push(item_id);
            }
        }
        let free = req.is_single && state.is_free;
        if free {
            state.is_free = false;
        } else {
            debits.spend(&mut tx, ctx.player, cost_id, cost_num).await?;
        }
        let mut grant = GrantOutcome::default();
        for item_id in items {
            tx.insert_gacha_record(
                ctx.player,
                &GachaRecordRow {
                    gacha_id: base_banner.gacha_id,
                    item_id,
                    gacha_time: now,
                },
            )
            .await?;
            grant_drawn_item(
                &mut tx,
                ctx.catalog,
                ctx.player,
                effective_banner.ui_gacha_type,
                item_id,
                &mut grant,
            )
            .await?;
        }
        tx.save_gacha_pity(ctx.player, &pity).await?;
        sort_gacha_results(&mut grant.details);
        tx.save_banner_state(ctx.player, &state).await?;
        let info = build_gacha_info(&base_banner, &pity, &state);
        let rsp = pb::GachaRsp {
            status: OK,
            items: grant.details.clone(),
            info: Some(info),
        };
        let mut events = vec![lh_domain::progress_fact::ProgressEvent::GachaDrawn {
            banner_id: req.gacha_id,
            quantity: draw_count,
        }];
        events.extend(crate::handlers::item_ops::item_received_events(&grant));
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;

    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(cmd::GACHA_RSP, OK, rsp.encode_to_vec());
            let Some(grant) = grant else {
                return Ok(out);
            };
            if novice_completed(
                &base_banner,
                rsp.info.as_ref().map_or(0, |info| info.gacha_times),
            ) {
                out.notices.push(OutboundCommand::message(
                    cmd::MODULE_CLOSE_NOTICE,
                    OK,
                    &pb::ModuleCloseNotice {
                        status: OK,
                        data: vec![pb::CloseModuleData {
                            module_id: pb::ModuleCode::Gacha as u32,
                            event_id: vec![base_banner.gacha_id],
                        }],
                    },
                ));
            }
            debits.push_with_grants(&mut out, ctx.catalog, grant);
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = super::item_ops::map_limit_or_status(&err, pb::StatusCode::GachaNumMax);
            let rsp = pb::GachaRsp {
                status,
                ..Default::default()
            };
            Ok(reply_bytes(cmd::GACHA_RSP, status, rsp.encode_to_vec()))
        }
    }
}

async fn handle_full_pick<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let req =
        pb::GachaFullPickReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(banner) = ctx
        .catalog
        .gacha_banner(req.gacha_id)
        .filter(|b| locally_available_at(ctx.catalog, b.gacha_id, ctx.clock.unix_seconds()))
    else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::GACHA_FULL_PICK_RSP,
            status,
            pb::GachaFullPickRsp {
                status,
                ..Default::default()
            }
            .encode_to_vec(),
        ));
    };
    let mut tx = ctx.store.begin().await?;
    let res: Result<
        (
            pb::GachaFullPickRsp,
            Option<GrantOutcome>,
            crate::progress_engine::Delta,
        ),
        ServiceError,
    > = async {
        if tx
            .claim(
                ctx.player,
                ctx.request_key,
                "gacha_full_pick",
                frame.payload,
            )
            .await?
            == MutationEffect::AlreadyApplied
        {
            let rsp = replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or(DomainError::AlreadyClaimed)?;
            return Ok((rsp, None, Default::default()));
        }
        ensure_imported(&mut tx, ctx.catalog, ctx.player).await?;
        let mut state = tx.load_banner_state(ctx.player, req.gacha_id).await?;
        validate_full_pick(state.gacha_times, banner.optional_num, state.has_full_pick)?;
        let pool = ctx.catalog.gacha_reward_pool_items(banner.optional_pool_id);
        if pool.is_empty() {
            return Err(StoreError::MissingConfig.into());
        }
        if !pool.contains(&req.item_id) {
            return Err(DomainError::InvalidInput.into());
        }
        state.has_full_pick = true;
        let mut grant = GrantOutcome::default();
        grant_drawn_item(
            &mut tx,
            ctx.catalog,
            ctx.player,
            banner.ui_gacha_type,
            req.item_id,
            &mut grant,
        )
        .await?;
        tx.save_banner_state(ctx.player, &state).await?;
        let events = crate::handlers::item_ops::item_received_events(&grant);
        let progress =
            crate::progress_engine::consume(&mut tx, ctx, ctx.request_key, events).await?;
        let rsp = pb::GachaFullPickRsp {
            status: OK,
            item: grant.details.clone(),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok((rsp, Some(grant), progress))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant, progress)) => {
            let mut out = reply_bytes(cmd::GACHA_FULL_PICK_RSP, OK, rsp.encode_to_vec());
            if let Some(grant) = grant {
                push_grant_notices(&mut out, &grant);
            }
            crate::progress_engine::publish(&mut out, progress);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            let rsp = pb::GachaFullPickRsp {
                status,
                ..Default::default()
            };
            Ok(reply_bytes(
                cmd::GACHA_FULL_PICK_RSP,
                status,
                rsp.encode_to_vec(),
            ))
        }
    }
}

async fn handle_record<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let req =
        pb::GachaRecordReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let page_size = ctx
        .catalog
        .global_config_u32("Gacha_Record_Page_Count")
        .unwrap_or(5)
        .max(1);
    let page = req.page.max(1);
    let offset = (page - 1).saturating_mul(page_size);
    let (total, rows) = ctx
        .store
        .list_gacha_records_page(ctx.player, req.gacha_id, offset, page_size)
        .await?;
    let total_page = total.div_ceil(page_size).max(1);
    let rsp = pb::GachaRecordRsp {
        status: OK,
        gacha_id: req.gacha_id,
        page,
        total_page,
        records: rows
            .into_iter()
            .map(|r| pb::PlayerGachaRecord {
                gacha_id: r.gacha_id,
                item_id: r.item_id,
                gacha_time: r.gacha_time,
            })
            .collect(),
    };
    Ok(reply_bytes(cmd::GACHA_RECORD_RSP, OK, rsp.encode_to_vec()))
}

async fn handle_optional_up<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let req = pb::OptionalUpPoolItemReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let Some(banner) = ctx
        .catalog
        .gacha_banner(req.gacha_id)
        .filter(|b| locally_available_at(ctx.catalog, b.gacha_id, ctx.clock.unix_seconds()))
    else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::OPTIONAL_UP_POOL_ITEM_RSP,
            status,
            pb::OptionalUpPoolItemRsp { status, info: None }.encode_to_vec(),
        ));
    };
    let pity_key = shared_pity_key(banner.gacha_id, banner.ui_gacha_type);
    let mut tx = ctx.store.begin().await?;
    let res: Result<pb::OptionalUpPoolItemRsp, ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "gacha_optional", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return replay(&mut tx, ctx.player, ctx.request_key)
                .await?
                .ok_or_else(|| DomainError::AlreadyClaimed.into());
        }
        ensure_imported(&mut tx, ctx.catalog, ctx.player).await?;
        let pool = ctx.catalog.gacha_reward_pool_items(banner.optional_pool_id);
        if banner.optional_pool_id == 0 || pool.is_empty() {
            return Err(StoreError::MissingConfig.into());
        }
        if req.poo_id != banner.optional_pool_id || !pool.contains(&req.item_id) {
            return Err(DomainError::InvalidInput.into());
        }
        let pity = load_pity(&mut tx, ctx.player, pity_key).await?;
        let mut state = tx.load_banner_state(ctx.player, req.gacha_id).await?;
        if state.optional_up_item != req.item_id {
            state.optional_up_item = req.item_id;
            state.optional_value = 0;
            tx.save_banner_state(ctx.player, &state).await?;
        }
        let rsp = pb::OptionalUpPoolItemRsp {
            status: OK,
            info: Some(build_gacha_info(&banner, &pity, &state)),
        };
        tx.save_action_receipt(ctx.player, ctx.request_key, rsp.encode_to_vec())
            .await?;
        Ok(rsp)
    }
    .await;
    match finish(tx, res).await {
        Ok(rsp) => Ok(reply_bytes(
            cmd::OPTIONAL_UP_POOL_ITEM_RSP,
            OK,
            rsp.encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::OPTIONAL_UP_POOL_ITEM_RSP,
                status,
                pb::OptionalUpPoolItemRsp { status, info: None }.encode_to_vec(),
            ))
        }
    }
}

async fn handle_choose_gacha<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + GachaReader,
    for<'a> S::Transaction<'a>: GachaRepository,
{
    let req =
        pb::ChooseGachaReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let now_secs = ctx.clock.unix_seconds();
    let Some(banner) = ctx
        .catalog
        .gacha_banner(req.gacha_id)
        .filter(|b| locally_available_at(ctx.catalog, b.gacha_id, now_secs))
    else {
        let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
        return Ok(reply_bytes(
            cmd::CHOOSE_GACHA_RSP,
            status,
            pb::ChooseGachaRsp {
                status,
                choose_gacha_pool: req.choose_gacha_pool,
                gacha_id: req.gacha_id,
            }
            .encode_to_vec(),
        ));
    };
    if req.choose_gacha_pool != req.gacha_id
        && (!banner.card_pool_range.contains(&req.choose_gacha_pool)
            || ctx.catalog.gacha_banner(req.choose_gacha_pool).is_none())
    {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::CHOOSE_GACHA_RSP,
            status,
            pb::ChooseGachaRsp {
                status,
                choose_gacha_pool: req.choose_gacha_pool,
                gacha_id: req.gacha_id,
            }
            .encode_to_vec(),
        ));
    }
    let mut tx = ctx.store.begin().await?;
    let res: Result<(), ServiceError> = async {
        if tx
            .claim(ctx.player, ctx.request_key, "gacha_choose", frame.payload)
            .await?
            == MutationEffect::AlreadyApplied
        {
            return Ok(());
        }
        ensure_imported(&mut tx, ctx.catalog, ctx.player).await?;
        crate::onboarding::reconcile_v2_deferred_state_tx(&mut tx, ctx.catalog, ctx.player).await?;
        let mut state = tx.load_banner_state(ctx.player, req.gacha_id).await?;
        if !is_banner_visible(ctx.catalog, req.gacha_id, state.gacha_times, now_secs) {
            return Err(DomainError::LimitReached.into());
        }
        state.choose_pool_id = req.choose_gacha_pool;
        tx.save_banner_state(ctx.player, &state).await?;
        Ok(())
    }
    .await;
    match finish(tx, res).await {
        Ok(()) => Ok(reply_bytes(
            cmd::CHOOSE_GACHA_RSP,
            OK,
            pb::ChooseGachaRsp {
                status: OK,
                choose_gacha_pool: req.choose_gacha_pool,
                gacha_id: req.gacha_id,
            }
            .encode_to_vec(),
        )),
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::CHOOSE_GACHA_RSP,
                status,
                pb::ChooseGachaRsp {
                    status,
                    choose_gacha_pool: req.choose_gacha_pool,
                    gacha_id: req.gacha_id,
                }
                .encode_to_vec(),
            ))
        }
    }
}
