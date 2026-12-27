use crate::{SqliteRepository, SqliteStore, backend, state::col};
use lh_application::{
    handlers::account_and_social::{AccountSocialReader, AccountSocialRepository, MailRow},
    ports::StoreError,
};
use lh_types::PlayerId;
use serde_json::Value;
use sqlx::Row;

impl AccountSocialReader for SqliteStore {
    async fn list_mails(&self, player: PlayerId) -> Result<Vec<MailRow>, StoreError> {
        list_mails_conn(&self.pool, player).await
    }
}

impl AccountSocialRepository for SqliteRepository {
    async fn list_mails_tx(&mut self, player: PlayerId) -> Result<Vec<MailRow>, StoreError> {
        // Retained mail can be mixed with persisted rows. The insert keeps persisted state on conflicts.
        sqlx::query(
            "INSERT INTO player_mails (
                 player_id, mail_id, model_id, mail_state, sender, send_time, content_type,
                 title, content, overdue_day, reward_json, items_json,
                 is_questionnaire, collect_status, is_gem_duel, deleted
             )
             SELECT crs.player_id,
                    json_extract(m.value, '$.mail_id'),
                    COALESCE(json_extract(m.value, '$.model_id'), 0),
                    COALESCE(json_extract(m.value, '$.mail_state'), 0),
                    COALESCE(json_extract(m.value, '$.sender'), ''),
                    COALESCE(json_extract(m.value, '$.send_time'), 0),
                    COALESCE(json_extract(m.value, '$.content_type'), 0),
                    COALESCE(json_extract(m.value, '$.title'), ''),
                    COALESCE(json_extract(m.value, '$.content'), ''),
                    COALESCE(json_extract(m.value, '$.overdueDay'), 0),
                    COALESCE(json_extract(m.value, '$.reward'), '[]'),
                    COALESCE(json_extract(m.value, '$.items'), '[]'),
                    COALESCE(json_extract(m.value, '$.is_questionnaire') = 1, 0),
                    COALESCE(json_extract(m.value, '$.collect_status') = 1, 0),
                    COALESCE(json_extract(m.value, '$.is_gem_duel') = 1, 0),
                    FALSE
             FROM canonical_retained_sections crs,
                  json_each(CASE
                      WHEN json_valid(crs.body_json)
                           AND json_extract(crs.body_json, '$.state') = 'known'
                           AND json_type(crs.body_json, '$.mails') = 'array'
                      THEN json_extract(crs.body_json, '$.mails')
                      ELSE '[]'
                  END) AS m
             WHERE crs.player_id = ?
               AND crs.section = 'm1_boot_v1_2.mails'
               AND json_type(m.value, '$.mail_id') = 'integer'
               AND json_extract(m.value, '$.mail_id') > 0
             ON CONFLICT (player_id, mail_id) DO NOTHING",
        )
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        list_mails_conn(&mut *self.0, player).await
    }

    async fn insert_mail_tx(&mut self, player: PlayerId, mail: &MailRow) -> Result<(), StoreError> {
        let items: Vec<_> = mail
            .items
            .iter()
            .map(|&(id, num)| serde_json::json!({"itemId": id, "num": num}))
            .collect();
        sqlx::query(
            "INSERT INTO player_mails (
                 player_id, mail_id, model_id, mail_state, sender, send_time, content_type,
                 title, content, overdue_day, reward_json, items_json
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(player.0)
        .bind(mail.mail_id)
        .bind(mail.model_id)
        .bind(mail.mail_state)
        .bind(&mail.sender)
        .bind(mail.send_time)
        .bind(mail.content_type)
        .bind(&mail.title)
        .bind(&mail.content)
        .bind(mail.overdue_day)
        .bind(&mail.reward_json)
        .bind(Value::Array(items).to_string())
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn update_mail_state_tx(
        &mut self,
        player: PlayerId,
        mail_id: u32,
        mail_state: i32,
        collect_status: bool,
        deleted: bool,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE player_mails
             SET mail_state = ?, collect_status = ?, deleted = ?
             WHERE player_id = ? AND mail_id = ?",
        )
        .bind(mail_state)
        .bind(collect_status)
        .bind(deleted)
        .bind(player.0)
        .bind(mail_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn try_redeem_code_tx(
        &mut self,
        player: PlayerId,
        code: &str,
        now: i64,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "INSERT INTO player_redemption_codes (player_id, code, redeemed_at)
             VALUES (?, ?, ?) ON CONFLICT (player_id, code) DO NOTHING",
        )
        .bind(player.0)
        .bind(code)
        .bind(now)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() == 1)
    }
}

pub(crate) async fn list_mails_conn<'e, E: sqlx::SqliteExecutor<'e>>(
    exec: E,
    player: PlayerId,
) -> Result<Vec<MailRow>, StoreError> {
    let rows = sqlx::query(
        "SELECT mail_id, model_id, mail_state, sender, send_time, content_type,
                title, content, overdue_day, items_json, reward_json,
                is_questionnaire, collect_status, is_gem_duel, deleted
         FROM player_mails WHERE player_id = ? ORDER BY mail_id",
    )
    .bind(player.0)
    .fetch_all(exec)
    .await
    .map_err(backend)?;
    rows.into_iter().map(row_to_mail).collect()
}

fn parse_base_items(items_j: &str) -> Vec<(u32, i64)> {
    let Ok(Value::Array(arr)) = serde_json::from_str(items_j) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            let id = v
                .get("itemId")
                .or_else(|| v.get("item_id"))
                .and_then(Value::as_u64)
                .and_then(|x| u32::try_from(x).ok())?;
            let num = v
                .get("num")
                .or_else(|| v.get("count"))
                .and_then(Value::as_i64)
                .filter(|&n| n >= 0)
                .unwrap_or(1);
            Some((id, num))
        })
        .collect()
}

fn parse_reward_detail_items(reward_j: &str) -> Vec<(u32, u32)> {
    let Ok(Value::Array(arr)) = serde_json::from_str(reward_j) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            if let Some(main) = v.get("mainItem") {
                if let Some(base) = main.get("baseItem") {
                    let id = base
                        .get("itemId")
                        .or_else(|| base.get("item_id"))
                        .and_then(Value::as_u64)
                        .and_then(|x| u32::try_from(x).ok())?;
                    let num = base
                        .get("num")
                        .and_then(Value::as_u64)
                        .and_then(|x| u32::try_from(x).ok())
                        .unwrap_or(1)
                        .max(1);
                    return Some((id, num));
                }
                let id = main
                    .get("itemId")
                    .or_else(|| main.get("item_id"))
                    .and_then(Value::as_u64)
                    .and_then(|x| u32::try_from(x).ok())?;
                return Some((id, 1));
            }
            let id = v
                .get("itemId")
                .or_else(|| v.get("item_id"))
                .and_then(Value::as_u64)
                .and_then(|x| u32::try_from(x).ok())?;
            let num = v
                .get("num")
                .or_else(|| v.get("count"))
                .and_then(Value::as_u64)
                .and_then(|x| u32::try_from(x).ok())
                .unwrap_or(1)
                .max(1);
            Some((id, num))
        })
        .collect()
}

fn row_to_mail(r: sqlx::sqlite::SqliteRow) -> Result<MailRow, StoreError> {
    let str_col = |name: &str| r.try_get::<String, _>(name).map_err(backend);
    let bool_col = |name: &str| r.try_get::<bool, _>(name).map_err(backend);
    let items_j = str_col("items_json")?;
    let reward_j = str_col("reward_json")?;
    let items = parse_base_items(&items_j);
    let rewards: Vec<(u32, u32)> = if !items.is_empty() {
        items
            .iter()
            .filter_map(|&(id, num)| u32::try_from(num).ok().filter(|&c| c > 0).map(|c| (id, c)))
            .collect()
    } else {
        parse_reward_detail_items(&reward_j)
    };
    let reward_json = match serde_json::from_str::<Value>(&reward_j) {
        Ok(Value::Array(_)) => reward_j,
        _ => "[]".to_owned(),
    };
    Ok(MailRow {
        mail_id: col(&r, "mail_id")?,
        model_id: col(&r, "model_id")?,
        mail_state: col(&r, "mail_state")?,
        sender: str_col("sender")?,
        send_time: col(&r, "send_time")?,
        content_type: col(&r, "content_type")?,
        title: str_col("title")?,
        content: str_col("content")?,
        overdue_day: col(&r, "overdue_day")?,
        items,
        reward_json,
        rewards,
        is_questionnaire: bool_col("is_questionnaire")?,
        collect_status: bool_col("collect_status")?,
        is_gem_duel: bool_col("is_gem_duel")?,
        deleted: bool_col("deleted")?,
    })
}
