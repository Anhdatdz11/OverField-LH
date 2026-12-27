use crate::{SqliteStore, backend};
use lh_application::ports::StoreError;
use lh_types::PlayerId;
use sqlx::Row;

#[derive(Clone, Copy)]
pub enum FriendAction {
    Add,
    Delete,
    Block,
    Unblock,
    Accept,
    Decline,
}

pub struct Photo {
    pub code: i64,
    pub data: Vec<u8>,
    pub likes: u32,
    pub favorites: u32,
    pub liked: bool,
    pub saved: bool,
    pub downloads: u32,
}

impl SqliteStore {
    pub async fn photo_payload(&self, code: i64) -> Result<Option<Vec<u8>>, StoreError> {
        sqlx::query_scalar("SELECT payload FROM shared_photos WHERE code=?")
            .bind(code)
            .fetch_optional(&self.pool)
            .await
            .map_err(backend)
    }

    pub async fn social_search(&self, text: &str) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar("SELECT player_id FROM players WHERE player_name=? OR CAST(player_label AS TEXT)=? OR CAST(player_id AS TEXT)=? ORDER BY player_label=CAST(? AS INTEGER) DESC LIMIT 1")
            .bind(text).bind(text).bind(text).bind(text).fetch_optional(&self.pool).await.map_err(backend)
    }
    pub async fn links(&self, id: u32, kind: i32) -> Result<Vec<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT other FROM social_links WHERE player=? AND kind=? ORDER BY other",
        )
        .bind(id)
        .bind(kind)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }
    pub async fn link_status(&self, a: u32, b: u32) -> Result<i32, StoreError> {
        Ok(
            sqlx::query_scalar("SELECT kind FROM social_links WHERE player=? AND other=?")
                .bind(a)
                .bind(b)
                .fetch_optional(&self.pool)
                .await
                .map_err(backend)?
                .unwrap_or(0),
        )
    }
    pub async fn friendship(&self, a: u32, b: u32, op: FriendAction) -> Result<bool, StoreError> {
        if a == b || self.player(PlayerId(b)).await.is_err() {
            return Ok(false);
        }
        let mut tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(backend)?;
        let pair:Vec<(u32,i32)>=sqlx::query_as("SELECT player,kind FROM social_links WHERE (player=?1 AND other=?2) OR (player=?2 AND other=?1)")
            .bind(a).bind(b).fetch_all(&mut *tx).await.map_err(backend)?;
        let links = match op {
            FriendAction::Add if pair.is_empty() => vec![(b, a, 1)],
            FriendAction::Accept if pair.contains(&(a, 1)) => vec![(a, b, 2), (b, a, 2)],
            FriendAction::Decline if pair.contains(&(a, 1)) => vec![],
            FriendAction::Delete if pair.contains(&(a, 2)) => vec![],
            FriendAction::Block if !pair.contains(&(b, 3)) => vec![(a, b, 3)],
            FriendAction::Unblock if pair.contains(&(a, 3)) => vec![],
            _ => return Ok(false),
        };
        sqlx::query(
            "DELETE FROM social_links WHERE (player=?1 AND other=?2) OR (player=?2 AND other=?1)",
        )
        .bind(a)
        .bind(b)
        .execute(&mut *tx)
        .await
        .map_err(backend)?;
        for (player, other, kind) in links {
            sqlx::query("INSERT INTO social_links VALUES(?,?,?)")
                .bind(player)
                .bind(other)
                .bind(kind)
                .execute(&mut *tx)
                .await
                .map_err(backend)?;
        }
        tx.commit().await.map_err(backend)?;
        Ok(true)
    }
    pub async fn save_chat(
        &self,
        a: u32,
        b: u32,
        body: Vec<u8>,
        key: &str,
    ) -> Result<bool, StoreError> {
        Ok(sqlx::query("INSERT INTO private_messages(sender,recipient,payload,request_key) SELECT ?,?,?,? WHERE EXISTS(SELECT 1 FROM social_links WHERE player=? AND other=? AND kind=2) ON CONFLICT(request_key) DO NOTHING")
            .bind(a).bind(b).bind(body).bind(key).bind(a).bind(b).execute(&self.pool).await.map_err(backend)?.rows_affected()==1)
    }
    pub async fn chat_history(&self, a: u32, b: u32) -> Result<Vec<Vec<u8>>, StoreError> {
        let mut rows=sqlx::query_scalar("SELECT payload FROM private_messages WHERE (sender=?1 AND recipient=?2) OR (sender=?2 AND recipient=?1) ORDER BY id DESC LIMIT 32").bind(a).bind(b).fetch_all(&self.pool).await.map_err(backend)?;
        rows.reverse();
        Ok(rows)
    }
    pub async fn upload_photo(
        &self,
        owner: u32,
        created: i64,
        meta: Vec<u8>,
        file: Vec<u8>,
        key: &str,
        limit: u32,
    ) -> Result<Option<i64>, StoreError> {
        sqlx::query_scalar("INSERT INTO shared_photos(owner,created,metadata,payload,request_key) SELECT ?,?,?,?,? WHERE (SELECT count(*) FROM shared_photos WHERE owner=?)<? ON CONFLICT(request_key) DO UPDATE SET request_key=excluded.request_key RETURNING code")
            .bind(owner).bind(created).bind(meta).bind(file).bind(key).bind(owner).bind(limit).fetch_optional(&self.pool).await.map_err(backend)
    }
    pub async fn mark_photo(
        &self,
        id: u32,
        code: i64,
        op: i32,
        now: i64,
    ) -> Result<bool, StoreError> {
        let result=match op{
            1|3=>sqlx::query("INSERT OR IGNORE INTO photo_marks SELECT code,?,?,? FROM shared_photos WHERE code=?").bind(id).bind(op).bind(now).bind(code).execute(&self.pool).await,
            2|4=>sqlx::query("DELETE FROM photo_marks WHERE code=? AND player=? AND kind=?").bind(code).bind(id).bind(op-1).execute(&self.pool).await,
            5=>sqlx::query("DELETE FROM shared_photos WHERE code=? AND owner=?").bind(code).bind(id).execute(&self.pool).await,
            _=>return Ok(false)
        }.map_err(backend)?;
        Ok(result.rows_affected() > 0)
    }
    pub async fn photos(
        &self,
        id: u32,
        tab: i32,
        code: i64,
        day: i64,
    ) -> Result<Vec<Photo>, StoreError> {
        let rows = sqlx::query(
            "SELECT p.code,p.metadata,
        sum(CASE WHEN m.kind=1 THEN 1 ELSE 0 END) likes,
        sum(CASE WHEN m.kind=3 THEN 1 ELSE 0 END) favorites,
        max(CASE WHEN m.kind=1 AND m.player=?1 THEN 1 ELSE 0 END) liked,
        max(CASE WHEN m.kind=3 AND m.player=?1 THEN 1 ELSE 0 END) saved,
        (SELECT count(*) FROM applied_commands c WHERE c.command='photo_copy_dye:'||p.code) downloads,
        sum(CASE WHEN m.kind=1 AND m.created>=?2 THEN 1 ELSE 0 END) today
        FROM shared_photos p LEFT JOIN photo_marks m ON p.code=m.code
        WHERE (?3=0 OR p.code=?3) AND (?4<>7 OR p.owner=?1)
        GROUP BY p.code HAVING (?4<>6 OR saved=1)
        ORDER BY CASE WHEN ?4=1 THEN today WHEN ?4 IN(0,2) THEN likes ELSE 0 END DESC,p.code DESC",
        )
        .bind(id)
        .bind(day)
        .bind(code)
        .bind(tab)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(Photo {
                    code: r.try_get(0)?,
                    data: r.try_get(1)?,
                    likes: r.try_get(2)?,
                    favorites: r.try_get(3)?,
                    liked: r.try_get(4)?,
                    saved: r.try_get(5)?,
                    downloads: r.try_get(6)?,
                })
            })
            .collect::<Result<Vec<_>, sqlx::Error>>()
            .map_err(backend)
    }
}
