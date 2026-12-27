use crate::{SqliteRepository, backend, scene::load_archive};
use lh_application::{
    boot::Query,
    handlers::{
        wish_list::{ARCHIVE_KEY, WishListRepository, WishRow},
        world_and_scene::SceneRepository,
    },
    ports::StoreError,
};
use lh_types::PlayerId;
use serde_json::{Value, json};

/// The list as last edited here. `None` until the player first changes it.
pub(crate) async fn load_edited(
    source: impl sqlx::SqliteExecutor<'_>,
    player: PlayerId,
) -> Result<Option<Vec<WishRow>>, StoreError> {
    load_archive(source, player, ARCHIVE_KEY)
        .await?
        .map(|value| serde_json::from_str(&value).map_err(backend))
        .transpose()
}

/// Replaces the player's own entry in the imported section.
pub(crate) fn merge_boot(
    existing: Option<&str>,
    player: PlayerId,
    rows: &[WishRow],
) -> Option<String> {
    let mut doc = match crate::boot::known_doc_with(existing, &[("players", json!({}))]) {
        Ok(doc) => doc,
        Err(original) => return original,
    };
    if let Some(Value::Object(players)) = doc.get_mut("players") {
        players.insert(
            player.0.to_string(),
            json!({"playerId": player.0, "wishList": rows, "weekSendCount": 0}),
        );
    }
    Some(Value::Object(doc).to_string())
}

impl WishListRepository for SqliteRepository {
    async fn load_wish_list(&mut self, player: PlayerId) -> Result<Vec<WishRow>, StoreError> {
        if let Some(rows) = load_edited(&mut *self.0, player).await? {
            return Ok(rows);
        }
        // First edit: start from the list that came with the imported save.
        let imported: Option<String> = sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = ? AND section = ?",
        )
        .bind(player.0)
        .bind(Query::Wish(0).section())
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        let imported = imported
            .as_deref()
            .map(serde_json::from_str::<Value>)
            .transpose()
            .map_err(backend)?;
        let rows = imported
            .as_ref()
            .and_then(|doc| doc["players"][player.0.to_string()].get("wishList"));
        match rows {
            Some(rows) => serde_json::from_value(rows.clone()).map_err(backend),
            None => Ok(Vec::new()),
        }
    }

    async fn save_wish_list(
        &mut self,
        player: PlayerId,
        rows: &[WishRow],
        now_ms: i64,
    ) -> Result<(), StoreError> {
        let value = serde_json::to_string(rows).map_err(backend)?;
        self.set_archive(player, ARCHIVE_KEY, &value, now_ms).await
    }
}
