use crate::{SqliteStore, backend};
use lh_application::{handlers::progression::QuestConditionRow, ports::StoreError};
use lh_types::PlayerId;
use serde::Deserialize;

const PROVENANCE: &str = "canonical_dmp_v3.provenance_ledger";
const CAPTURE_APPLIED: &str = "canonical_dmp_v3.runtime_supplement_v1";
const CHARACTER_CAPTURE_APPLIED: &str = "canonical_dmp_v3.character_events_v1";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureState {
    pub player_id: u32,
    pub catalog_manifest_sha256: String,
    pub dmp_sha256: String,
    pub observed_at: i64,
    pub quests: Vec<CapturedQuest>,
    pub shop_grids: Vec<CapturedShopGrid>,
    #[serde(default)]
    pub base_supplement_sha256: Option<String>,
    #[serde(default)]
    pub character_achievements: Vec<CapturedCharacterAchievement>,
    #[serde(default)]
    pub moonstone_prerequisites: Vec<(u32, u32, i32)>,
    #[serde(default)]
    pub guide_archive: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
pub struct CapturedCharacterAchievement {
    pub character_id: u32,
    pub achieve_id: u32,
    pub count: i64,
    pub status: i32,
    pub finish_time: i64,
}

#[derive(Deserialize)]
pub struct CapturedQuest {
    pub quest_id: u32,
    pub status: i32,
    pub complete_count: u32,
    pub bonus_times: u32,
    pub conditions: Vec<QuestConditionRow>,
}

#[derive(Deserialize)]
pub struct CapturedShopGrid {
    pub shop_id: u32,
    pub grid_id: u32,
    pub pool_id: u32,
    pub pool_index: u32,
    pub buy_times: u32,
    pub expires_at: i64,
}

impl SqliteStore {
    pub async fn apply_capture_state(
        &self,
        player: PlayerId,
        capture: &CaptureState,
        digest: &str,
    ) -> Result<bool, StoreError> {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let provenance: Option<(String, String)> = sqlx::query_as(
            "SELECT json_extract(body_json, '$.source_lineage.dmp_sha256'),
                    json_extract(body_json, '$.source_lineage.catalog_manifest_sha256')
             FROM canonical_retained_sections WHERE player_id = ? AND section = ?",
        )
        .bind(player.0)
        .bind(PROVENANCE)
        .fetch_optional(&mut *tx)
        .await
        .map_err(backend)?;
        if player.0 != capture.player_id
            || !provenance.is_some_and(|(dmp, catalog)| {
                dmp.eq_ignore_ascii_case(&capture.dmp_sha256)
                    && catalog.eq_ignore_ascii_case(&capture.catalog_manifest_sha256)
            })
        {
            return Ok(false);
        }
        let prior: Option<String> = sqlx::query_scalar(
            "SELECT json_extract(body_json, '$.sha256') FROM canonical_retained_sections
             WHERE player_id = ? AND section = ?",
        )
        .bind(player.0)
        .bind(CAPTURE_APPLIED)
        .fetch_optional(&mut *tx)
        .await
        .map_err(backend)?;
        let base_digest = capture.base_supplement_sha256.as_deref().unwrap_or(digest);
        if prior.as_deref().is_some_and(|saved| saved != base_digest) {
            return Err(backend(std::io::Error::other(
                "a different capture state has already been applied",
            )));
        }
        if prior.is_none() {
            for quest in &capture.quests {
                sqlx::query(
                "UPDATE player_quests SET complete_count = ?, bonus_times = ?, conditions_json = ?
                 WHERE player_id = ? AND quest_id = ? AND status = ?
                   AND conditions_json = '[]' AND complete_count = 0 AND bonus_times = 0
                   AND quest_type = 0 AND activity_id = 0",
            )
            .bind(quest.complete_count)
            .bind(quest.bonus_times)
            .bind(serde_json::to_string(&quest.conditions).map_err(backend)?)
            .bind(player.0)
            .bind(quest.quest_id)
            .bind(quest.status)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
            }
            for grid in &capture.shop_grids {
                sqlx::query(
                    "INSERT INTO player_shop_purchases (player_id, shop_id, grid_id, buy_times,
                     pool_id, pool_index, expires_at, update_time) VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                 ON CONFLICT (player_id, shop_id, grid_id) DO NOTHING",
                )
                .bind(player.0)
                .bind(grid.shop_id)
                .bind(grid.grid_id)
                .bind(grid.buy_times)
                .bind(grid.pool_id)
                .bind(grid.pool_index)
                .bind(grid.expires_at)
                .bind(capture.observed_at)
                .execute(&mut *tx)
                .await
                .map_err(backend)?;
            }
            sqlx::query(
                "INSERT INTO canonical_retained_sections (player_id, section, body_json)
                     VALUES (?, ?, json_object('sha256', ?))",
            )
            .bind(player.0)
            .bind(CAPTURE_APPLIED)
            .bind(base_digest)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
        }
        if !capture.character_achievements.is_empty() {
            let staged = sqlx::query(
                "INSERT INTO canonical_retained_sections (player_id, section, body_json)
                 VALUES (?, ?, json_object('sha256', ?)) ON CONFLICT DO NOTHING",
            )
            .bind(player.0)
            .bind(CHARACTER_CAPTURE_APPLIED)
            .bind(digest)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
            if staged.rows_affected() != 0 {
                for event in &capture.character_achievements {
                    sqlx::query(
                        "INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
                         SELECT ?, ?, ?, ?, ?, ? WHERE EXISTS (
                             SELECT 1 FROM player_characters WHERE player_id = ? AND character_id = ?
                         ) ON CONFLICT (player_id, achieve_id) DO UPDATE SET
                           count = max(count, excluded.count), finished = max(finished, excluded.finished),
                           finish_time = CASE WHEN finish_time > 0 THEN finish_time ELSE excluded.finish_time END,
                           rewarded = max(rewarded, excluded.rewarded)",
                    ).bind(player.0).bind(event.achieve_id).bind(event.count)
                        .bind(event.status >= 2).bind(event.finish_time).bind(event.status == 3)
                        .bind(player.0).bind(event.character_id).execute(&mut *tx).await.map_err(backend)?;
                    if event.status == 3 {
                        sqlx::query(
                            "INSERT INTO player_character_achieve_claims (player_id, character_id, claim_kind, claim_id)
                             SELECT ?, ?, 'badge', ? WHERE EXISTS (
                                SELECT 1 FROM player_characters WHERE player_id = ? AND character_id = ?
                             ) ON CONFLICT DO NOTHING",
                        ).bind(player.0).bind(event.character_id).bind(event.achieve_id)
                            .bind(player.0).bind(event.character_id).execute(&mut *tx).await.map_err(backend)?;
                    }
                }
            }
        }
        for &(id, count, status) in &capture.moonstone_prerequisites {
            sqlx::query(
                "INSERT INTO player_achievements (player_id, achieve_id, count, finished)
                 VALUES (?, ?, ?, ?) ON CONFLICT (player_id, achieve_id) DO UPDATE SET
                    count = MAX(count, excluded.count), finished = MAX(finished, excluded.finished)",
            ).bind(player.0).bind(id).bind(count).bind(status >= 2)
                .execute(&mut *tx).await.map_err(backend)?;
        }
        for (key, value) in &capture.guide_archive {
            sqlx::query(
                "INSERT INTO player_archive_kv (player_id, key, value, updated_utc)
                VALUES (?, ?, ?, strftime('%Y-%m-%dT%H:%M:%fZ','now')) ON CONFLICT DO NOTHING",
            )
            .bind(player.0)
            .bind(key)
            .bind(value)
            .execute(&mut *tx)
            .await
            .map_err(backend)?;
        }
        tx.commit().await.map_err(backend)?;
        Ok(true)
    }

    pub async fn restored_shop_ids(&self, player: PlayerId) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT DISTINCT shop_id FROM player_shop_purchases WHERE player_id = ?1
             AND EXISTS (SELECT 1 FROM canonical_retained_sections WHERE player_id = ?1 AND section = ?2)
             ORDER BY shop_id",
        )
        .bind(player.0)
        .bind(CAPTURE_APPLIED)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }
}
