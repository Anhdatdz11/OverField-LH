use crate::{SqliteRepository, backend};
use lh_application::{ports::StoreError, settlement::SettlementReceiptRepository};
use lh_types::PlayerId;

impl SettlementReceiptRepository for SqliteRepository {
    async fn load_scoped_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
        run_id: Option<&str>,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let row:Option<(i32,Vec<u8>)>=sqlx::query_as(
            "SELECT outcome_version,outcome FROM settlement_action_receipts WHERE player_id=? AND request_key=? AND run_id IS ?"
        ).bind(player.0).bind(key).bind(run_id).fetch_optional(&mut *self.0).await.map_err(backend)?;
        match row {
            None => Ok(None),
            Some((1, bytes)) => Ok(Some(bytes)),
            Some(_) => Err(StoreError::InvalidSceneRequest),
        }
    }

    async fn save_scoped_receipt(
        &mut self,
        player: PlayerId,
        key: &str,
        run_id: Option<&str>,
        outcome: Vec<u8>,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO settlement_action_receipts(player_id,request_key,outcome_version,outcome,run_id) VALUES(?,?,1,?,?)")
            .bind(player.0)
            .bind(key)
            .bind(outcome)
            .bind(run_id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        Ok(())
    }
}
