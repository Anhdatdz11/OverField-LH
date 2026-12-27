use crate::{SqliteRepository, SqliteStore, backend, state::col};
use lh_application::{
    handlers::gacha::{
        BannerState, GachaImport, GachaImportReceipt, GachaPityRow, GachaReader, GachaRecordRow,
        GachaRepository,
    },
    ports::StoreError,
};
use lh_types::PlayerId;
use sqlx::Row;

impl GachaReader for SqliteStore {
    async fn list_gacha_pity(&self, player: PlayerId) -> Result<Vec<GachaPityRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT pity_key, pity_count, sr_pity_count, big_guarantee_active
             FROM player_gacha_pity WHERE player_id = ? ORDER BY pity_key",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter().map(row_to_pity).collect()
    }

    async fn list_gacha_records_page(
        &self,
        player: PlayerId,
        gacha_id: u32,
        offset: u32,
        limit: u32,
    ) -> Result<(u32, Vec<GachaRecordRow>), StoreError> {
        let total: u32 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM player_gacha_records WHERE player_id = ? AND (? = 0 OR gacha_id = ?)",
        )
        .bind(player.0)
        .bind(gacha_id)
        .bind(gacha_id)
        .fetch_one(&self.pool)
        .await
        .map_err(backend)?;
        let rows = sqlx::query(
            "SELECT gacha_id, item_id, gacha_time
             FROM player_gacha_records
             WHERE player_id = ? AND (? = 0 OR gacha_id = ?)
             ORDER BY gacha_time DESC, record_id DESC LIMIT ? OFFSET ?",
        )
        .bind(player.0)
        .bind(gacha_id)
        .bind(gacha_id)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        let items = rows
            .into_iter()
            .map(|r| {
                Ok(GachaRecordRow {
                    gacha_id: col(&r, "gacha_id")?,
                    item_id: col(&r, "item_id")?,
                    gacha_time: col(&r, "gacha_time")?,
                })
            })
            .collect::<Result<Vec<_>, StoreError>>()?;
        Ok((total, items))
    }
}

impl GachaRepository for SqliteRepository {
    async fn read_gacha_import(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<GachaImport>, StoreError> {
        let imported: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM import_section_receipts
             WHERE player_id=? AND section='gacha' AND mapping_version=1)",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if imported {
            return Ok(None);
        }
        let live_state: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM player_banner_state WHERE player_id=?1)
                OR EXISTS(SELECT 1 FROM player_gacha_pity WHERE player_id=?1)",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if live_state {
            return Err(backend(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "live gacha state has no import receipt",
            )));
        }
        let mut input = GachaImport::default();
        let retained: Vec<(String, String)> = sqlx::query_as(
            "SELECT section,body_json FROM canonical_retained_sections WHERE player_id=?
             AND section IN ('m1_boot_v1_1.gacha','canonical_dmp_v3.gacha_history')",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        for (section, raw) in retained {
            if section == "m1_boot_v1_1.gacha" {
                input.boot = Some(raw);
            } else {
                input.history = Some(raw);
            }
        }
        let rows =
            sqlx::query("SELECT * FROM legacy_gacha_pity_v22 WHERE player_id=? ORDER BY pity_key")
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
        for row in rows {
            let state = BannerState {
                gacha_id: col(&row, "pity_key")?,
                gacha_times: col(&row, "total_draws")?,
                has_full_pick: col(&row, "full_pick_claimed")?,
                optional_up_item: col(&row, "optional_up_item")?,
                optional_value: col(&row, "optional_value")?,
                choose_pool_id: col(&row, "choose_pool_id")?,
                is_free: false,
            };
            input.legacy.push((row_to_pity(row)?, state));
        }
        let counts: Vec<(u32, u32)> = sqlx::query_as(
            "SELECT gacha_id,COUNT(*) FROM player_gacha_records WHERE player_id=? GROUP BY gacha_id",
        ).bind(player.0).fetch_all(&mut *self.0).await.map_err(backend)?;
        input.record_counts = counts.into_iter().collect();
        Ok(Some(input))
    }

    async fn record_gacha_import(
        &mut self,
        player: PlayerId,
        receipt: &GachaImportReceipt,
    ) -> Result<(), StoreError> {
        let applied =
            receipt.history_rows + receipt.boot_rows + receipt.legacy_rows - receipt.already_equal;
        sqlx::query(
            "INSERT INTO import_section_receipts
            (player_id,section,mapping_version,history_rows,boot_rows,legacy_rows,applied,
             already_equal,source_sha256,catalog_sha256,normalized_sha256)
            VALUES(?,'gacha',1,?,?,?,?,?,?,?,?)",
        )
        .bind(player.0)
        .bind(receipt.history_rows)
        .bind(receipt.boot_rows)
        .bind(receipt.legacy_rows)
        .bind(applied)
        .bind(receipt.already_equal)
        .bind(&receipt.source_sha256)
        .bind(&receipt.catalog_sha256)
        .bind(&receipt.normalized_sha256)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_banner_state(
        &mut self,
        player: PlayerId,
        gacha_id: u32,
    ) -> Result<BannerState, StoreError> {
        sqlx::query("SELECT * FROM player_banner_state WHERE player_id=? AND gacha_id=?")
            .bind(player.0)
            .bind(gacha_id)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)?
            .map(row_to_banner)
            .transpose()
            .map(|row| {
                row.unwrap_or(BannerState {
                    gacha_id,
                    ..Default::default()
                })
            })
    }

    async fn save_banner_state(
        &mut self,
        player: PlayerId,
        state: &BannerState,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_banner_state
            (player_id,gacha_id,gacha_times,has_full_pick,is_free,optional_up_item,optional_value,choose_pool_id)
            VALUES (?,?,?,?,?,?,?,?)
            ON CONFLICT(player_id,gacha_id) DO UPDATE SET gacha_times=excluded.gacha_times,
                has_full_pick=excluded.has_full_pick, is_free=excluded.is_free,
                optional_up_item=excluded.optional_up_item, optional_value=excluded.optional_value,
                choose_pool_id=excluded.choose_pool_id")
            .bind(player.0).bind(state.gacha_id).bind(state.gacha_times).bind(state.has_full_pick)
            .bind(state.is_free).bind(state.optional_up_item).bind(state.optional_value).bind(state.choose_pool_id)
            .execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn load_gacha_pity(
        &mut self,
        player: PlayerId,
        pity_key: u32,
    ) -> Result<Option<GachaPityRow>, StoreError> {
        let row = sqlx::query(
            "SELECT pity_key, pity_count, sr_pity_count, big_guarantee_active
             FROM player_gacha_pity WHERE player_id = ? AND pity_key = ?",
        )
        .bind(player.0)
        .bind(pity_key)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(row_to_pity).transpose()
    }

    async fn save_gacha_pity(
        &mut self,
        player: PlayerId,
        row: &GachaPityRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_gacha_pity
                 (player_id,pity_key,pity_count,sr_pity_count,big_guarantee_active)
             VALUES (?,?,?,?,?)
             ON CONFLICT(player_id,pity_key) DO UPDATE SET pity_count=excluded.pity_count,
                 sr_pity_count=excluded.sr_pity_count,big_guarantee_active=excluded.big_guarantee_active",
        )
        .bind(player.0)
        .bind(row.pity_key)
        .bind(row.pity_count)
        .bind(row.sr_pity_count)
        .bind(row.big_guarantee_active)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn insert_gacha_record(
        &mut self,
        player: PlayerId,
        row: &GachaRecordRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_gacha_records (player_id, gacha_id, item_id, gacha_time)
             VALUES (?, ?, ?, ?)",
        )
        .bind(player.0)
        .bind(row.gacha_id)
        .bind(row.item_id)
        .bind(row.gacha_time)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn character_star(
        &mut self,
        player: PlayerId,
        character_id: u32,
    ) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT star FROM player_characters WHERE player_id = ? AND character_id = ?",
        )
        .bind(player.0)
        .bind(character_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn has_owned_poster(
        &mut self,
        player: PlayerId,
        poster_id: u32,
    ) -> Result<bool, StoreError> {
        sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM player_items_instanced WHERE player_id = ? AND lower(gear_category) = 'poster' AND config_id = ?)",
        )
        .bind(player.0)
        .bind(poster_id)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)
    }

    async fn list_gacha_records_all(
        &mut self,
        player: PlayerId,
    ) -> Result<Vec<GachaRecordRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT gacha_id, item_id, gacha_time
             FROM player_gacha_records
             WHERE player_id = ?
             ORDER BY gacha_time ASC, record_id ASC",
        )
        .bind(player.0)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(GachaRecordRow {
                    gacha_id: col(&r, "gacha_id")?,
                    item_id: col(&r, "item_id")?,
                    gacha_time: col(&r, "gacha_time")?,
                })
            })
            .collect()
    }

    async fn add_banner_draw_count(
        &mut self,
        player: PlayerId,
        gacha_id: u32,
        delta: u32,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_banner_state
                (player_id, gacha_id, gacha_times, has_full_pick, optional_up_item, optional_value, choose_pool_id, is_free)
             VALUES (?, ?, ?, FALSE, 0, 0, 0, FALSE)
             ON CONFLICT(player_id, gacha_id) DO UPDATE SET
                gacha_times = player_banner_state.gacha_times + excluded.gacha_times",
        )
        .bind(player.0)
        .bind(gacha_id)
        .bind(delta)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }
}

pub(crate) fn row_to_pity(r: sqlx::sqlite::SqliteRow) -> Result<GachaPityRow, StoreError> {
    let bool_col = |name: &str| r.try_get::<bool, _>(name).map_err(backend);
    Ok(GachaPityRow {
        pity_key: col(&r, "pity_key")?,
        pity_count: col(&r, "pity_count")?,
        sr_pity_count: col(&r, "sr_pity_count")?,
        big_guarantee_active: bool_col("big_guarantee_active")?,
    })
}

pub(crate) fn row_to_banner(r: sqlx::sqlite::SqliteRow) -> Result<BannerState, StoreError> {
    Ok(BannerState {
        gacha_id: col(&r, "gacha_id")?,
        gacha_times: col(&r, "gacha_times")?,
        has_full_pick: col(&r, "has_full_pick")?,
        optional_up_item: col(&r, "optional_up_item")?,
        optional_value: col(&r, "optional_value")?,
        choose_pool_id: col(&r, "choose_pool_id")?,
        is_free: col(&r, "is_free")?,
    })
}
