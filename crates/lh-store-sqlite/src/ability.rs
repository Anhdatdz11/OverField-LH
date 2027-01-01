use crate::{
    SqliteRepository, backend,
    state::{col, json},
};
use lh_application::{
    handlers::ability_systems::{AbilitySystemsRepository, BadgePageRow},
    ports::StoreError,
};
use lh_types::PlayerId;

impl AbilitySystemsRepository for SqliteRepository {
    async fn ability_level(
        &mut self,
        player: PlayerId,
        ability_id: u32,
    ) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT level FROM player_ability_nodes WHERE player_id = ? AND node_id = ?",
        )
        .bind(player.0)
        .bind(ability_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn upsert_ability(
        &mut self,
        player: PlayerId,
        ability_id: u32,
        level: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_ability_nodes (player_id, node_id, level) VALUES (?, ?, ?)
             ON CONFLICT (player_id, node_id) DO UPDATE SET level = excluded.level",
        )
        .bind(player.0)
        .bind(ability_id)
        .bind(level)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_badge_page(
        &mut self,
        player: PlayerId,
        page_id: u32,
    ) -> Result<Option<BadgePageRow>, StoreError> {
        let row = sqlx::query(
            "SELECT page_id, is_rewarded, active_box_ids_json
             FROM player_ability_badge_pages WHERE player_id = ? AND page_id = ?",
        )
        .bind(player.0)
        .bind(page_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(BadgePageRow {
                page_id: col(&r, "page_id")?,
                is_rewarded: col(&r, "is_rewarded")?,
                active_box_ids: json(&r, "active_box_ids_json")?,
            })
        })
        .transpose()
    }

    async fn save_badge_page(
        &mut self,
        player: PlayerId,
        row: &BadgePageRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_ability_badge_pages (player_id, page_id, is_rewarded, active_box_ids_json)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id, page_id) DO UPDATE SET
                is_rewarded = excluded.is_rewarded,
                active_box_ids_json = excluded.active_box_ids_json",
        )
        .bind(player.0)
        .bind(row.page_id)
        .bind(row.is_rewarded)
        .bind(serde_json::to_string(&row.active_box_ids).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn past_requests(
        &mut self,
        player: PlayerId,
        command: &str,
    ) -> Result<Vec<Vec<u8>>, StoreError> {
        sqlx::query_scalar(
            "SELECT payload FROM applied_commands WHERE player_id = ? AND command = ? ORDER BY rowid",
        )
        .bind(player.0)
        .bind(command)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn claim_badge_achieve(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        let already: Option<bool> = sqlx::query_scalar(
            "SELECT rewarded FROM player_ability_badge_achieves WHERE player_id = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(achieve_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        if already == Some(true) {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO player_ability_badge_achieves (player_id, achieve_id, rewarded)
             VALUES (?, ?, TRUE)
             ON CONFLICT (player_id, achieve_id) DO UPDATE SET rewarded = TRUE",
        )
        .bind(player.0)
        .bind(achieve_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_achievements (player_id, achieve_id, count, finished, finish_time, rewarded)
             VALUES (?, ?, 1, TRUE, 0, TRUE)
             ON CONFLICT (player_id, achieve_id) DO UPDATE SET rewarded = TRUE, finished = TRUE",
        )
        .bind(player.0)
        .bind(achieve_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(true)
    }

    async fn is_achieve_finished(
        &mut self,
        player: PlayerId,
        achieve_id: u32,
    ) -> Result<bool, StoreError> {
        let finished: Option<bool> = sqlx::query_scalar(
            "SELECT finished FROM player_achievements WHERE player_id = ? AND achieve_id = ?",
        )
        .bind(player.0)
        .bind(achieve_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(finished.unwrap_or(false))
    }

    async fn list_bless_nodes(
        &mut self,
        player: PlayerId,
        def_id: u32,
    ) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT tree_id FROM player_bless_trees WHERE player_id = ? AND def_id = ? ORDER BY tree_id",
        )
        .bind(player.0)
        .bind(def_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn list_all_bless_nodes(
        &mut self,
        player: PlayerId,
    ) -> Result<std::collections::BTreeMap<u32, Vec<u32>>, StoreError> {
        let rows: Vec<(u32, u32)> = sqlx::query_as(
            "SELECT def_id, tree_id FROM player_bless_trees WHERE player_id = ? ORDER BY def_id, tree_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        let mut out = std::collections::BTreeMap::<u32, Vec<u32>>::new();
        for (def_id, tree_id) in rows {
            out.entry(def_id).or_default().push(tree_id);
        }
        Ok(out)
    }

    async fn insert_bless_node(
        &mut self,
        player: PlayerId,
        def_id: u32,
        tree_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_bless_trees (player_id, def_id, tree_id)
             VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        )
        .bind(player.0)
        .bind(def_id)
        .bind(tree_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn read_bless_tree_cutover_nodes(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<Vec<(u32, u32)>>, StoreError> {
        let imported: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM import_section_receipts
             WHERE player_id = ? AND section = 'bless_tree' AND mapping_version = 1)",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if imported {
            return Ok(None);
        }
        let rows: Vec<(u32, u32)> = sqlx::query_as(
            "SELECT def_id, level FROM player_bless_nodes
             WHERE player_id = ? AND unlocked = TRUE AND level > 0
             ORDER BY def_id",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(Some(rows))
    }

    async fn record_bless_tree_cutover(
        &mut self,
        player: PlayerId,
        source_rows: usize,
        applied: usize,
        already_equal: usize,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO import_section_receipts
             (player_id, section, mapping_version, history_rows, boot_rows, legacy_rows,
              applied, already_equal, source_sha256, catalog_sha256, normalized_sha256)
             VALUES (?, 'bless_tree', 1, 0, 0, ?, ?, ?, '', '', '')
             ON CONFLICT (player_id, section, mapping_version) DO NOTHING",
        )
        .bind(player.0)
        .bind(i64::try_from(source_rows).map_err(backend)?)
        .bind(i64::try_from(applied).map_err(backend)?)
        .bind(i64::try_from(already_equal).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }
}
