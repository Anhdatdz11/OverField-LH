use crate::{
    SqliteRepository, SqliteStore, backend,
    scene::load_archive,
    state::{col, json},
};
use lh_application::{
    handlers::{
        fashion_and_appearance::{
            FashionAppearanceReader, FashionAppearanceRepository, FashionDyeSchemeRow,
            UnsavedDyeState,
        },
        world_and_scene::SceneRepository,
    },
    ports::StoreError,
};
use lh_domain::DyeColor;
use lh_types::PlayerId;
use sqlx::SqliteConnection;

impl FashionAppearanceReader for SqliteStore {
    async fn unlocked_heads(&self, player: PlayerId) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT head_id FROM player_unlocked_heads WHERE player_id = ? ORDER BY head_id",
        )
        .bind(player.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }

    async fn dye_pattern(&self, player: PlayerId, outfit_id: u32) -> Result<u32, StoreError> {
        load_dye_pattern(&self.pool, player, outfit_id).await
    }
}

fn dye_pattern_key(outfit_id: u32) -> String {
    format!("lh:dye_pattern:{outfit_id}")
}

async fn load_dye_pattern(
    source: impl sqlx::SqliteExecutor<'_>,
    player: PlayerId,
    outfit_id: u32,
) -> Result<u32, StoreError> {
    let saved = load_archive(source, player, &dye_pattern_key(outfit_id)).await?;
    Ok(saved.and_then(|value| value.parse().ok()).unwrap_or(0))
}

impl FashionAppearanceRepository for SqliteRepository {
    async fn set_player_sex(&mut self, player: PlayerId, sex: u8) -> Result<(), StoreError> {
        let res =
            sqlx::query("UPDATE players SET sex = ?, revision = revision + 1 WHERE player_id = ?")
                .bind(sex)
                .bind(player.0)
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
        if res.rows_affected() != 1 {
            return Err(StoreError::MissingPlayer);
        }
        Ok(())
    }

    async fn load_dye_schemes(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
    ) -> Result<Vec<FashionDyeSchemeRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT scheme_index, is_unlocked, colors_json
             FROM player_fashion_dye_schemes
             WHERE player_id = ? AND outfit_id = ?
             ORDER BY scheme_index",
        )
        .bind(player.0)
        .bind(outfit_id)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(FashionDyeSchemeRow {
                    scheme_index: col(&r, "scheme_index")?,
                    is_unlocked: col(&r, "is_unlocked")?,
                    colors: json(&r, "colors_json")?,
                })
            })
            .collect()
    }

    async fn save_dye_scheme(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
        scheme: &FashionDyeSchemeRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_fashion_dye_schemes (player_id, outfit_id, scheme_index, is_unlocked, colors_json)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT (player_id, outfit_id, scheme_index) DO UPDATE SET
                is_unlocked = excluded.is_unlocked,
                colors_json = excluded.colors_json",
        )
        .bind(player.0)
        .bind(outfit_id)
        .bind(scheme.scheme_index)
        .bind(scheme.is_unlocked)
        .bind(serde_json::to_string(&scheme.colors).map_err(backend)?)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn dye_pattern(&mut self, player: PlayerId, outfit_id: u32) -> Result<u32, StoreError> {
        load_dye_pattern(&mut *self.0, player, outfit_id).await
    }

    async fn save_dye_pattern(
        &mut self,
        player: PlayerId,
        outfit_id: u32,
        reroll: u32,
        now_ms: i64,
    ) -> Result<(), StoreError> {
        let key = dye_pattern_key(outfit_id);
        self.set_archive(player, &key, &reroll.to_string(), now_ms)
            .await
    }

    async fn load_unsaved_dye(&mut self, player: PlayerId) -> Result<UnsavedDyeState, StoreError> {
        load_unsaved_dye_conn(&mut self.0, player).await
    }

    async fn save_unsaved_dye(
        &mut self,
        player: PlayerId,
        state: &UnsavedDyeState,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_unsaved_dye_scheme (
                player_id, has_unsaved, outfit_id, scheme_index, pos, red, green, blue,
                dye_item_id, selected_colorant_id, total_guarantee_dye_num, selected_outfit_id
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                has_unsaved = excluded.has_unsaved,
                outfit_id = excluded.outfit_id,
                scheme_index = excluded.scheme_index,
                pos = excluded.pos,
                red = excluded.red,
                green = excluded.green,
                blue = excluded.blue,
                dye_item_id = excluded.dye_item_id,
                selected_colorant_id = excluded.selected_colorant_id,
                total_guarantee_dye_num = excluded.total_guarantee_dye_num,
                selected_outfit_id = excluded.selected_outfit_id",
        )
        .bind(player.0)
        .bind(state.has_unsaved)
        .bind(state.outfit_id)
        .bind(state.scheme_index)
        .bind(state.color.pos)
        .bind(state.color.red)
        .bind(state.color.green)
        .bind(state.color.blue)
        .bind(state.dye_item_id)
        .bind(state.selected_colorant_id)
        .bind(state.total_guarantee_dye_num)
        .bind(state.selected_outfit_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn update_player_appearance(
        &mut self,
        player: PlayerId,
        avatar_frame: u32,
        pendant: u32,
    ) -> Result<(), StoreError> {
        let conn = &mut *self.0;
        let frame_val = (avatar_frame != 0).then_some(avatar_frame);
        let res = sqlx::query(
            "UPDATE players SET avatar_frame_id = ?, revision = revision + 1 WHERE player_id = ?",
        )
        .bind(frame_val)
        .bind(player.0)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        if res.rows_affected() != 1 {
            return Err(StoreError::MissingPlayer);
        }
        sqlx::query(
            "INSERT INTO player_appearance_extras (player_id, pendant_id) VALUES (?, ?)
             ON CONFLICT (player_id) DO UPDATE SET pendant_id = excluded.pendant_id",
        )
        .bind(player.0)
        .bind(pendant)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn load_shared_photo_metadata(
        &mut self,
        code: i64,
    ) -> Result<Option<(u32, Vec<u8>)>, StoreError> {
        sqlx::query_as("SELECT owner, metadata FROM shared_photos WHERE code = ?")
            .bind(code)
            .fetch_optional(&mut *self.0)
            .await
            .map_err(backend)
    }
}

pub(crate) async fn load_unsaved_dye_conn(
    conn: &mut SqliteConnection,
    player: PlayerId,
) -> Result<UnsavedDyeState, StoreError> {
    let row = sqlx::query("SELECT * FROM player_unsaved_dye_scheme WHERE player_id = ?")
        .bind(player.0)
        .fetch_optional(conn)
        .await
        .map_err(backend)?;
    if let Some(r) = row {
        Ok(UnsavedDyeState {
            has_unsaved: col(&r, "has_unsaved")?,
            outfit_id: col(&r, "outfit_id")?,
            scheme_index: col(&r, "scheme_index")?,
            color: DyeColor {
                pos: col(&r, "pos")?,
                red: col(&r, "red")?,
                green: col(&r, "green")?,
                blue: col(&r, "blue")?,
            },
            dye_item_id: col(&r, "dye_item_id")?,
            selected_colorant_id: col(&r, "selected_colorant_id")?,
            selected_outfit_id: col(&r, "selected_outfit_id")?,
            total_guarantee_dye_num: col(&r, "total_guarantee_dye_num")?,
        })
    } else {
        Ok(UnsavedDyeState::default())
    }
}
