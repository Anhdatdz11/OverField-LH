use crate::{SqliteRepository, SqliteStore, backend, state::col};
use lh_application::{
    handlers::garden_and_housing::{GardenLikeRecord, GardenReader, GardenRepository},
    ports::StoreError,
    state::GardenAccess,
};
use lh_application::{
    handlers::item_ops::BatchInventoryRepository,
    layout::{FurnitureRules, LayoutChange, LayoutEdit, layout_points},
};
use lh_domain::Placement;
use lh_types::PlayerId;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use std::collections::BTreeMap;

#[derive(Serialize, Deserialize)]
struct SavedPlacement {
    instance_id: i64,
    item_id: u32,
    pos_x: f64,
    pos_y: f64,
    pos_z: f64,
    rot_x: f64,
    rot_y: f64,
    rot_z: f64,
    layer_num: u32,
    #[serde(default)]
    seats: Option<Vec<(u32, i32)>>,
}

impl SqliteStore {
    pub async fn garden_view(
        &self,
        owner: PlayerId,
    ) -> Result<
        Option<(
            lh_application::state::Garden,
            Vec<(i64, u32)>,
            Vec<(u32, lh_domain::scene::SceneSeat)>,
        )>,
        StoreError,
    > {
        let mut tx = self.pool.begin().await.map_err(backend)?;
        let Some(garden) = crate::state::read_garden(&mut tx, owner).await? else {
            return Ok(None);
        };
        let held=sqlx::query_as("SELECT furniture_id,item_id FROM player_handing_furniture WHERE player_id=? AND debited=1 ORDER BY furniture_id")
            .bind(owner.0).fetch_all(&mut *tx).await.map_err(backend)?;
        let rows: Vec<(u32,i64,i32)>=sqlx::query_as("SELECT character_id,furniture_id,seat_id FROM garden_character_seats WHERE player_id=? ORDER BY character_id")
            .bind(owner.0).fetch_all(&mut *tx).await.map_err(backend)?;
        let seats = rows
            .into_iter()
            .map(|(actor, furniture_id, seat_id)| {
                (
                    actor,
                    lh_domain::scene::SceneSeat {
                        furniture_id,
                        seat_id,
                    },
                )
            })
            .collect();
        tx.commit().await.map_err(backend)?;
        Ok(Some((garden, held, seats)))
    }
}

const FURNITURE_MAKING: u32 = lh_application::handlers::garden_and_housing::FURNITURE_MAKING;

async fn point_limit(
    conn: &mut sqlx::SqliteConnection,
    owner: PlayerId,
    saved: u32,
    rules: &dyn FurnitureRules,
) -> Result<u32, StoreError> {
    let skills = furniture_skills(conn, owner).await?;
    Ok(rules.point_limit(saved, &skills))
}

async fn furniture_skills(
    conn: &mut sqlx::SqliteConnection,
    owner: PlayerId,
) -> Result<Vec<(u32, u32)>, StoreError> {
    sqlx::query_as(
        "SELECT skill_id, level FROM player_life_skills WHERE player_id=? AND life_type=?",
    )
    .bind(owner.0)
    .bind(FURNITURE_MAKING)
    .fetch_all(conn)
    .await
    .map_err(backend)
}

impl SqliteStore {
    /// The decoration limit in force, including the bonus of learned skills.
    pub async fn garden_point_limit(
        &self,
        owner: PlayerId,
        saved: u32,
        rules: &dyn FurnitureRules,
    ) -> Result<u32, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        point_limit(&mut conn, owner, saved, rules).await
    }

    /// Item of the furniture piece the player picked up last and still carries.
    pub async fn carried_furniture(&self, player: PlayerId) -> Result<Option<u32>, StoreError> {
        sqlx::query_scalar(
            "SELECT item_id FROM player_handing_furniture
             WHERE player_id=? AND debited=1 ORDER BY rowid DESC LIMIT 1",
        )
        .bind(player.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)
    }
}

impl GardenReader for SqliteStore {
    async fn garden_access(&self, owner: PlayerId) -> Result<Option<GardenAccess>, StoreError> {
        let row = sqlx::query(
            "SELECT is_open, password_hash, password_expire_time
             FROM player_gardens WHERE player_id = ?",
        )
        .bind(owner.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(GardenAccess {
                owner,
                is_open: r.try_get("is_open").map_err(backend)?,
                password_hash: r.try_get("password_hash").map_err(backend)?,
                password_expire_time: col(&r, "password_expire_time")?,
            })
        })
        .transpose()
    }

    async fn garden_like_records(
        &self,
        owner: PlayerId,
    ) -> Result<Vec<GardenLikeRecord>, StoreError> {
        let rows = sqlx::query(
            "SELECT l.player_id, SUM(l.like_count) AS total_likes,
                    COALESCE(p.player_name, '') AS name,
                    COALESCE(p.head_id, 0) AS head_id,
                    COALESCE(p.sign, '') AS sign
             FROM player_garden_likes l
             LEFT JOIN players p ON p.player_id = l.player_id
             WHERE l.target_player_id = ?
             GROUP BY l.player_id
             ORDER BY MAX(l.updated_at) DESC",
        )
        .bind(owner.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(GardenLikeRecord {
                    player_id: PlayerId(col(&r, "player_id")?),
                    name: r.try_get("name").map_err(backend)?,
                    head_id: col(&r, "head_id")?,
                    like_num: col(&r, "total_likes")?,
                    sign: r.try_get("sign").map_err(backend)?,
                })
            })
            .collect()
    }

    async fn list_garden_schemes(
        &self,
        owner: PlayerId,
    ) -> Result<BTreeMap<u32, String>, StoreError> {
        let rows: Vec<(u32, String)> = sqlx::query_as(
            "SELECT scheme_id, scheme_name FROM garden_schemes WHERE player_id = ? ORDER BY scheme_id",
        )
        .bind(owner.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn list_scheme_furniture_items(
        &self,
        owner: PlayerId,
        scheme_id: u32,
    ) -> Result<Vec<u32>, StoreError> {
        let raw: Option<String> = sqlx::query_scalar(
            "SELECT items_json FROM garden_schemes WHERE player_id = ? AND scheme_id = ?",
        )
        .bind(owner.0)
        .bind(scheme_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        let Some(raw) = raw else {
            return Ok(Vec::new());
        };
        let entries: Vec<SavedPlacement> = serde_json::from_str(&raw).map_err(backend)?;
        Ok(entries.into_iter().map(|e| e.item_id).collect())
    }
}

impl GardenRepository for SqliteRepository {
    async fn set_garden_access(
        &mut self,
        owner: PlayerId,
        is_open: bool,
        password: &str,
        expire_time: i64,
    ) -> Result<(), StoreError> {
        ensure_player_garden(&mut self.0, owner).await?;
        sqlx::query(
            "UPDATE player_gardens
             SET is_open = ?, password_hash = ?, password_expire_time = ?
             WHERE player_id = ?",
        )
        .bind(is_open)
        .bind(password)
        .bind(expire_time)
        .bind(owner.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn furniture_skills(&mut self, player: PlayerId) -> Result<Vec<(u32, u32)>, StoreError> {
        furniture_skills(&mut self.0, player).await
    }

    async fn record_garden_like(
        &mut self,
        actor: PlayerId,
        target_owner: PlayerId,
        like_day: i64,
        daily_cap: u32,
        now: i64,
    ) -> Result<Option<(u32, i64)>, StoreError> {
        ensure_player_garden(&mut self.0, target_owner).await?;
        let used_today: u32 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(like_count), 0)
             FROM player_garden_likes WHERE player_id = ? AND like_day = ?",
        )
        .bind(actor.0)
        .bind(like_day)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if used_today >= daily_cap {
            return Ok(None);
        }
        sqlx::query(
            "INSERT INTO player_garden_likes (player_id, target_player_id, like_day, like_count, updated_at)
             VALUES (?, ?, ?, 1, ?)
             ON CONFLICT (player_id, target_player_id, like_day) DO UPDATE SET
                 like_count = like_count + 1,
                 updated_at = excluded.updated_at",
        )
        .bind(actor.0)
        .bind(target_owner.0)
        .bind(like_day)
        .bind(now)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        sqlx::query("UPDATE player_gardens SET like_num = like_num + 1 WHERE player_id = ?")
            .bind(target_owner.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        let total_likes: i64 =
            sqlx::query_scalar("SELECT like_num FROM player_gardens WHERE player_id = ?")
                .bind(target_owner.0)
                .fetch_one(&mut *self.0)
                .await
                .map_err(backend)?;
        Ok(Some((used_today.saturating_add(1), total_likes)))
    }

    async fn rename_garden_scheme(
        &mut self,
        owner: PlayerId,
        scheme_id: u32,
        name: &str,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "UPDATE garden_schemes SET scheme_name = ? WHERE player_id = ? AND scheme_id = ?",
        )
        .bind(name)
        .bind(owner.0)
        .bind(scheme_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }

    async fn replace_room_decor(
        &mut self,
        owner: PlayerId,
        entries: &[(u32, u32, u32)],
    ) -> Result<(), StoreError> {
        sqlx::query("DELETE FROM player_room_decor WHERE player_id = ?")
            .bind(owner.0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        for &(decor_id, pos_id, item_id) in entries {
            sqlx::query(
                "INSERT INTO player_room_decor (player_id, decor_id, pos_id, item_id)
                 VALUES (?, ?, ?, ?)",
            )
            .bind(owner.0)
            .bind(decor_id)
            .bind(pos_id)
            .bind(item_id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }
}

async fn ensure_player_garden(
    conn: &mut sqlx::SqliteConnection,
    owner: PlayerId,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO player_gardens (player_id, garden_name) VALUES (?, '')
         ON CONFLICT (player_id) DO NOTHING",
    )
    .bind(owner.0)
    .execute(conn)
    .await
    .map_err(backend)?;
    Ok(())
}

impl SqliteRepository {
    async fn save_layout(
        &mut self,
        player: PlayerId,
        scheme: u32,
        furniture: &[Placement],
        seats: &[(u32, i64, i32)],
    ) -> Result<(), StoreError> {
        let mut entries = Vec::new();
        for &p in furniture {
            let [pos_x, pos_y, pos_z] = p.position();
            let [rot_x, rot_y, rot_z] = p.rotation();
            entries.push(SavedPlacement {
                instance_id: p.id().0,
                item_id: p.item().0,
                pos_x,
                pos_y,
                pos_z,
                rot_x,
                rot_y,
                rot_z,
                layer_num: p.layer(),
                seats: Some(
                    seats
                        .iter()
                        .filter(|v| v.1 == p.id().0)
                        .map(|v| (v.0, v.2))
                        .collect(),
                ),
            });
        }
        sqlx::query("INSERT INTO garden_schemes(player_id,scheme_id,scheme_name,items_json) VALUES (?,?,?,?)
                     ON CONFLICT(player_id,scheme_id) DO UPDATE SET items_json=excluded.items_json")
            .bind(player.0).bind(scheme).bind(format!("Scheme {scheme}"))
            .bind(serde_json::to_string(&entries).map_err(backend)?)
            .execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn insert_held(
        &mut self,
        player: PlayerId,
        id: i64,
        item: u32,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_handing_furniture(player_id,furniture_id,item_id,debited) VALUES(?,?,?,1)")
            .bind(player.0).bind(id).bind(item).execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn release_held(
        &mut self,
        player: PlayerId,
        id: i64,
    ) -> Result<Option<(u32, bool)>, StoreError> {
        sqlx::query_as("DELETE FROM player_handing_furniture WHERE player_id=? AND furniture_id=? RETURNING item_id,debited")
            .bind(player.0).bind(id).fetch_optional(&mut *self.0).await.map_err(backend)
    }

    pub(super) async fn change_layout(
        &mut self,
        player: PlayerId,
        key: &str,
        edit: LayoutEdit,
        rules: &dyn FurnitureRules,
    ) -> Result<LayoutChange, StoreError> {
        use StoreError::{MissingConfig, PlacementConflict as Conflict};
        let garden = crate::state::read_garden(&mut self.0, player)
            .await?
            .ok_or(StoreError::MissingPlayer)?;
        let mut result = LayoutChange::default();
        let mut held_change = None;
        let before: Vec<(u32,i64,i32)> = sqlx::query_as(
            "SELECT character_id,furniture_id,seat_id FROM garden_character_seats WHERE player_id=? ORDER BY character_id"
        ).bind(player.0).fetch_all(&mut *self.0).await.map_err(backend)?;
        let mut target = BTreeMap::new();
        for &p in &garden.furniture {
            target.insert(p.id().0, p);
        }
        let mut restore = Vec::new();
        match edit {
            LayoutEdit::Save(id) => {
                self.save_layout(player, id, &garden.furniture, &before)
                    .await?;
                return Ok(result);
            }
            LayoutEdit::Clear => target.clear(),
            LayoutEdit::Apply(id) => {
                let raw: String = sqlx::query_scalar(
                    "SELECT items_json FROM garden_schemes WHERE player_id=? AND scheme_id=?",
                )
                .bind(player.0)
                .bind(id)
                .fetch_optional(&mut *self.0)
                .await
                .map_err(backend)?
                .ok_or(MissingConfig)?;
                let entries: Vec<SavedPlacement> = serde_json::from_str(&raw).map_err(backend)?;
                let held: Vec<i64> = sqlx::query_scalar(
                    "SELECT furniture_id FROM player_handing_furniture WHERE player_id=?",
                )
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
                target.clear();
                for e in entries {
                    let p = Placement::new(
                        lh_types::FurnitureInstanceId(e.instance_id),
                        lh_types::ItemTemplateId(e.item_id),
                        [e.pos_x, e.pos_y, e.pos_z],
                        [e.rot_x, e.rot_y, e.rot_z],
                        e.layer_num,
                    )
                    .map_err(|_| Conflict)?;
                    if held.contains(&e.instance_id) || target.insert(e.instance_id, p).is_some() {
                        return Err(Conflict);
                    }
                    let seats = e.seats.unwrap_or_else(|| {
                        before
                            .iter()
                            .filter(|v| v.1 == e.instance_id)
                            .map(|v| (v.0, v.2))
                            .collect()
                    });
                    for (actor, seat) in seats {
                        restore.push((actor, e.instance_id, seat));
                    }
                }
            }
            LayoutEdit::Place(p) => {
                if target.insert(p.id().0, p).is_some() {
                    return Err(Conflict);
                }
                if let Some((item, debited)) = self.release_held(player, p.id().0).await? {
                    if item != p.item().0 {
                        return Err(Conflict);
                    }
                    if debited {
                        held_change = Some((item, -1));
                    }
                }
            }
            LayoutEdit::Take(id, pack) => {
                let taken = if let Some(p) = target.remove(&id) {
                    if !pack {
                        self.insert_held(player, id, p.item().0).await?;
                        held_change = Some((p.item().0, 1));
                    }
                    p.item().0
                } else {
                    // The client leaves a refused piece standing. It is still in hand here.
                    let (item, debited) = self.release_held(player, id).await?.ok_or(Conflict)?;
                    if !pack {
                        self.insert_held(player, id, item).await?;
                        held_change = (!debited).then_some((item, 1));
                    } else if debited {
                        held_change = Some((item, -1));
                    }
                    item
                };
                result.returned = pack.then_some(taken);
            }
            LayoutEdit::Hold(item) => {
                rules.points(item).ok_or(MissingConfig)?;
                let last:i64=sqlx::query_scalar(
                    "SELECT max(coalesce((SELECT max(furniture_id) FROM player_handing_furniture WHERE player_id=?1),0),
                                coalesce((SELECT max(furniture_instance_id) FROM garden_placed_furniture WHERE player_id=?1),0),
                                coalesce((SELECT max(garden_hand_id) FROM applied_commands WHERE player_id=?1),0),
                                coalesce((SELECT max(json_extract(j.value,'$.instance_id')) FROM garden_schemes s,json_each(s.items_json) j WHERE s.player_id=?1),0))"
                ).bind(player.0).fetch_one(&mut *self.0).await.map_err(backend)?;
                let id = last.checked_add(1).ok_or(Conflict)?;
                self.insert_held(player, id, item).await?;
                held_change = Some((item, 1));
                let n=sqlx::query("UPDATE applied_commands SET garden_hand_id=? WHERE player_id=? AND request_key=?")
                    .bind(id).bind(player.0).bind(key).execute(&mut *self.0).await.map_err(backend)?;
                if n.rows_affected() != 1 {
                    return Err(Conflict);
                }
                result.hand_id = id;
            }
            LayoutEdit::Cancel(id) => {
                let (item, debited) = self.release_held(player, id).await?.ok_or(Conflict)?;
                if debited {
                    held_change = Some((item, -1));
                }
            }
        }
        result.placements = target.values().copied().collect();
        result.points = layout_points(rules, &result.placements)?;
        let limit = point_limit(&mut self.0, player, garden.furniture_limit_num, rules).await?;
        if result.points > limit {
            return Err(StoreError::FurnitureLimit);
        }
        let delta = lh_application::layout::layout_delta(
            &garden.furniture,
            &result.placements,
            held_change,
        );
        for (item, diff) in delta {
            self.adjust_stackable(player, item, rules.bag_tag(item)?, diff)
                .await?
                .ok_or(StoreError::InsufficientFurniture)?;
        }
        // Keep unchanged rows (and their live seats). Deleting a chair cascades to its seats.
        let mut inserts = target.clone();
        for &old in &garden.furniture {
            if let Some(new) = target.get(&old.id().0) {
                if new.item() != old.item() {
                    return Err(Conflict);
                }
                if *new == old {
                    inserts.remove(&old.id().0);
                    continue;
                }
            }
            sqlx::query(
                "DELETE FROM garden_placed_furniture WHERE player_id=? AND furniture_instance_id=?",
            )
            .bind(player.0)
            .bind(old.id().0)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        }
        for p in inserts.values() {
            let [x, y, z] = p.position();
            let [rx, ry, rz] = p.rotation();
            sqlx::query("INSERT INTO garden_placed_furniture VALUES(?,?,?,?,?,?,?,?,?,?)")
                .bind(player.0)
                .bind(p.id().0)
                .bind(p.item().0)
                .bind(x)
                .bind(y)
                .bind(z)
                .bind(rx)
                .bind(ry)
                .bind(rz)
                .bind(p.layer())
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
        }
        let is_static = |id: i64, seat: i32| {
            id < 0
                || (lh_domain::scene::is_valid_home_static_seat(id, seat)
                    && !garden.furniture.iter().any(|p| p.id().0 == id))
        };
        if !matches!(edit, LayoutEdit::Apply(_)) {
            restore = before
                .iter()
                .copied()
                .filter(|(_, id, seat)| is_static(*id, *seat) || target.contains_key(id))
                .collect();
        } else {
            for &(actor, id, seat) in &before {
                if is_static(id, seat)
                    && !restore
                        .iter()
                        .any(|r| r.0 == actor || (r.1 == id && r.2 == seat))
                {
                    restore.push((actor, id, seat));
                }
            }
        }
        result.vacated = before
            .iter()
            .filter(|row| !restore.contains(row))
            .map(|row| row.0)
            .collect();
        if matches!(edit, LayoutEdit::Apply(_)) {
            sqlx::query("DELETE FROM garden_character_seats WHERE player_id=?")
                .bind(player.0)
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
            for (actor, id, seat) in restore {
                sqlx::query("INSERT INTO garden_character_seats(player_id,character_id,furniture_id,seat_id) VALUES(?,?,?,?)")
                    .bind(player.0).bind(actor).bind(id).bind(seat).execute(&mut *self.0).await.map_err(backend)?;
            }
        }
        sqlx::query(
            "UPDATE player_gardens SET furniture_num=?, furniture_limit_num=? WHERE player_id=?",
        )
        .bind(result.points)
        .bind(limit)
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(result)
    }
}
