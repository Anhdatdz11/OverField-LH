use crate::{SqliteRepository, SqliteStore, backend, state::col};
use lh_application::{
    handlers::world_and_scene::{CampFireRow, SceneReader, SceneRepository},
    ports::StoreError,
};
use lh_domain::scene::{ScenePose, SceneRoom, SceneSeat};
use lh_types::PlayerId;
use sqlx::sqlite::SqliteRow;
use std::collections::{BTreeMap, BTreeSet};

type SavedPose = (Option<f64>, Option<f64>, Option<f64>, Option<f64>);

pub(crate) async fn load_archive(
    source: impl sqlx::SqliteExecutor<'_>,
    player: PlayerId,
    key: &str,
) -> Result<Option<String>, StoreError> {
    sqlx::query_scalar("SELECT value FROM player_archive_kv WHERE player_id=? AND key=?")
        .bind(player.0)
        .bind(key)
        .fetch_optional(source)
        .await
        .map_err(backend)
}

impl SqliteStore {
    pub async fn room_decor(&self, owner: PlayerId) -> Result<Vec<(u32, u32, u32)>, StoreError> {
        sqlx::query_as(
            "SELECT decor_id, pos_id, item_id FROM player_room_decor WHERE player_id = ? ORDER BY pos_id",
        )
        .bind(owner.0)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)
    }

    pub async fn list_room_campfires(
        &self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<Vec<CampFireRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT campfire_id, player_id, scene_id, channel_id, action_id,
                    pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                    place_time, expire_time
             FROM player_campfires
             WHERE scene_id = ? AND channel_id = ?
               AND (expire_time = 0 OR expire_time > ?)
             ORDER BY campfire_id",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.iter().map(campfire_from_row).collect()
    }

    pub async fn remove_player_campfires_in_room(
        &self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
    ) -> Result<Vec<u32>, StoreError> {
        let ids: Vec<u32> = sqlx::query_scalar(
            "SELECT campfire_id FROM player_campfires
             WHERE player_id = ? AND scene_id = ? AND channel_id = ?
             ORDER BY campfire_id",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        if !ids.is_empty() {
            sqlx::query(
                "DELETE FROM player_campfires
                 WHERE player_id = ? AND scene_id = ? AND channel_id = ?",
            )
            .bind(player.0)
            .bind(scene_id)
            .bind(channel_id)
            .execute(&self.pool)
            .await
            .map_err(backend)?;
        }
        Ok(ids)
    }
}

impl SceneReader for SqliteStore {
    async fn archive_value(
        &self,
        player: PlayerId,
        key: &str,
    ) -> Result<Option<String>, StoreError> {
        load_archive(&self.pool, player, key).await
    }

    async fn scene_pose(&self, player: PlayerId, scene: u32) -> Result<ScenePose, StoreError> {
        let projection:Option<SavedPose>=sqlx::query_as(
            "SELECT pos_x,pos_y,pos_z,rot_y FROM player_scene_states WHERE player_id=? AND scene_id=?"
        ).bind(player.0).bind(scene).fetch_optional(&self.pool).await.map_err(backend)?;
        if let Some((x, y, z, yaw)) = projection {
            let pos = x
                .zip(y)
                .zip(z)
                .map(|((x, y), z)| [x, y, z])
                .filter(|&[x, y, z]| x != 0.0 || y != 0.0 || z != 0.0);
            let yaw = yaw.filter(|&y| pos.is_some() || y != 0.0);
            if pos.is_some() || yaw.is_some() {
                return ScenePose::new(pos, yaw).ok_or(StoreError::InvalidSceneRequest);
            }
        }
        let original: Option<(f64, f64, f64, f64)> = sqlx::query_as(
            "SELECT pos_x,pos_y,pos_z,rot_y FROM players WHERE player_id=? AND scene_id=?
             AND (pos_x<>0 OR pos_y<>0 OR pos_z<>0 OR rot_y<>0)",
        )
        .bind(player.0)
        .bind(scene)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)?;
        original
            .map(|(x, y, z, yaw)| {
                ScenePose::new(Some([x, y, z]), Some(yaw)).ok_or(StoreError::InvalidSceneRequest)
            })
            .transpose()
            .map(Option::unwrap_or_default)
    }

    async fn scene_characters(&self, player: PlayerId) -> Result<BTreeSet<u32>, StoreError> {
        let rows =
            sqlx::query_scalar("SELECT character_id FROM player_characters WHERE player_id=?")
                .bind(player.0)
                .fetch_all(&self.pool)
                .await
                .map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn chair_layout(&self, owner: PlayerId) -> Result<Option<String>, StoreError> {
        sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections
            WHERE player_id=? AND section='full_play_v1.scene_chairs'",
        )
        .bind(owner.0)
        .fetch_optional(&self.pool)
        .await
        .map_err(backend)
    }

    async fn placed_chairs(&self, owner: PlayerId) -> Result<BTreeMap<i64, u32>, StoreError> {
        let rows=sqlx::query_as("SELECT furniture_instance_id,furniture_item_id FROM garden_placed_furniture WHERE player_id=?")
            .bind(owner.0).fetch_all(&self.pool).await.map_err(backend)?;
        Ok(rows.into_iter().collect())
    }

    async fn character_seats(&self, owner: PlayerId) -> Result<Vec<(u32, SceneSeat)>, StoreError> {
        let rows:Vec<(u32,i64,i32)>=sqlx::query_as(
            "SELECT character_id,furniture_id,seat_id FROM garden_character_seats WHERE player_id=? ORDER BY character_id"
        ).bind(owner.0).fetch_all(&self.pool).await.map_err(backend)?;
        Ok(rows
            .into_iter()
            .map(|(character, furniture_id, seat_id)| {
                (
                    character,
                    SceneSeat {
                        furniture_id,
                        seat_id,
                    },
                )
            })
            .collect())
    }
}

impl SceneRepository for SqliteRepository {
    async fn set_archive(
        &mut self,
        player: PlayerId,
        key: &str,
        value: &str,
        time: i64,
    ) -> Result<(), StoreError> {
        sqlx::query("INSERT INTO player_archive_kv (player_id,key,value,updated_utc)
            VALUES (?,?,?,strftime('%Y-%m-%dT%H:%M:%fZ',CAST(? AS REAL)/1000,'unixepoch'))
            ON CONFLICT (player_id,key) DO UPDATE SET value=excluded.value,updated_utc=excluded.updated_utc")
            .bind(player.0).bind(key).bind(value).bind(time)
            .execute(&mut *self.0).await.map_err(backend)?;
        Ok(())
    }

    async fn clear_dungeon_multi(&mut self, player: PlayerId) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM player_archive_kv WHERE player_id = ? AND key LIKE 'dungeon_multi:%'",
        )
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn enter_scene(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        pose: ScenePose,
    ) -> Result<(), StoreError> {
        if !room.can_save(player) {
            return Err(StoreError::InvalidSceneRequest);
        }
        sqlx::query(
            "INSERT INTO player_scene_states (player_id,scene_id,pos_x,pos_y,pos_z,rot_y)
            SELECT player_id,scene_id,pos_x,pos_y,pos_z,rot_y FROM players
            WHERE player_id=? AND (pos_x<>0 OR pos_y<>0 OR pos_z<>0 OR rot_y<>0)
            ON CONFLICT (player_id,scene_id) DO NOTHING",
        )
        .bind(player.0)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        let [x, y, z] = pose.position().unwrap_or_default();
        let changed=sqlx::query("UPDATE players SET scene_id=?,channel_id=?,channel_label=?,pos_x=?,pos_y=?,pos_z=?,rot_y=?,
            revision=revision+1 WHERE player_id=?")
            .bind(room.scene_id).bind(room.channel_id).bind(room.channel_label)
            .bind(x).bind(y).bind(z).bind(pose.yaw().unwrap_or_default()).bind(player.0)
            .execute(&mut *self.0).await.map_err(backend)?;
        if changed.rows_affected() == 0 {
            return Err(StoreError::MissingPlayer);
        }
        let has_nonzero_pose = pose
            .position()
            .is_some_and(|[x, y, z]| x != 0.0 || y != 0.0 || z != 0.0)
            || pose.yaw().is_some_and(|y| y != 0.0);
        if has_nonzero_pose {
            upsert_record(&mut self.0, player, room.scene_id, pose, None).await?;
        }
        Ok(())
    }

    async fn write_scene_record(
        &mut self,
        player: PlayerId,
        room: SceneRoom,
        pose: ScenePose,
        record: &[u8],
    ) -> Result<(), StoreError> {
        if !room.can_save(player) {
            return Err(StoreError::InvalidSceneRequest);
        }
        let [x, y, z] = xyz(pose);
        let tracked = sqlx::query(
            "UPDATE players SET pos_x=COALESCE(?,pos_x),pos_y=COALESCE(?,pos_y),
            pos_z=COALESCE(?,pos_z),rot_y=COALESCE(?,rot_y)
            WHERE player_id=? AND scene_id=?",
        )
        .bind(x)
        .bind(y)
        .bind(z)
        .bind(pose.yaw())
        .bind(player.0)
        .bind(room.scene_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        if tracked.rows_affected() != 0 {
            upsert_record(&mut self.0, player, room.scene_id, pose, Some(record)).await?;
        }
        Ok(())
    }

    async fn place_character(
        &mut self,
        player: PlayerId,
        character: u32,
        seat: SceneSeat,
        remove: bool,
    ) -> Result<(), StoreError> {
        let owned: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM player_characters WHERE player_id=? AND character_id=?)",
        )
        .bind(player.0)
        .bind(character)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if !owned {
            return Err(StoreError::MissingConfig);
        }
        if remove {
            sqlx::query("DELETE FROM garden_character_seats WHERE player_id=? AND character_id=?")
                .bind(player.0)
                .bind(character)
                .execute(&mut *self.0)
                .await
                .map_err(backend)?;
            return Ok(());
        }
        let occupied: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM garden_character_seats
            WHERE player_id=? AND furniture_id=? AND seat_id=? AND character_id<>?)",
        )
        .bind(player.0)
        .bind(seat.furniture_id)
        .bind(seat.seat_id)
        .bind(character)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        if occupied {
            return Err(StoreError::SeatTaken);
        }
        if seat.furniture_id < 0
            || lh_domain::scene::is_valid_home_static_seat(seat.furniture_id, seat.seat_id)
        {
            sqlx::query(
                "INSERT INTO garden_character_seats (player_id,character_id,furniture_id,seat_id)
                 VALUES (?,?,?,?)
                 ON CONFLICT (player_id,character_id) DO UPDATE SET
                     furniture_id=excluded.furniture_id,seat_id=excluded.seat_id",
            )
            .bind(player.0)
            .bind(character)
            .bind(seat.furniture_id)
            .bind(seat.seat_id)
            .execute(&mut *self.0)
            .await
            .map_err(backend)?;
        } else {
            let result=sqlx::query("INSERT INTO garden_character_seats (player_id,character_id,furniture_id,seat_id)
                SELECT player_id,?,furniture_instance_id,? FROM garden_placed_furniture WHERE player_id=? AND furniture_instance_id=?
                ON CONFLICT (player_id,character_id) DO UPDATE SET furniture_id=excluded.furniture_id,seat_id=excluded.seat_id")
                .bind(character).bind(seat.seat_id).bind(player.0).bind(seat.furniture_id)
                .execute(&mut *self.0).await.map_err(backend)?;
            if result.rows_affected() == 0 {
                return Err(StoreError::MissingConfig);
            }
        }
        Ok(())
    }

    async fn prune_expired_campfires_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "DELETE FROM player_campfires
             WHERE scene_id = ? AND channel_id = ? AND expire_time > 0 AND expire_time <= ?",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_room_campfires_tx(
        &mut self,
        scene_id: u32,
        channel_id: u32,
        now_secs: i64,
    ) -> Result<Vec<CampFireRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT campfire_id, player_id, scene_id, channel_id, action_id,
                    pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                    place_time, expire_time
             FROM player_campfires
             WHERE scene_id = ? AND channel_id = ?
               AND (expire_time = 0 OR expire_time > ?)
             ORDER BY campfire_id",
        )
        .bind(scene_id)
        .bind(channel_id)
        .bind(now_secs)
        .fetch_all(&mut *self.0)
        .await
        .map_err(backend)?;
        rows.iter().map(campfire_from_row).collect()
    }

    async fn place_campfire(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        action_id: u32,
        pos: [i32; 3],
        pos_dp: i32,
        rot: [i32; 3],
        rot_dp: i32,
        place_time: i64,
        expire_time: i64,
    ) -> Result<u32, StoreError> {
        let next_id: u32 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(campfire_id), 0) + 1 FROM player_campfires WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_one(&mut *self.0)
        .await
        .map_err(backend)?;
        sqlx::query(
            "INSERT INTO player_campfires (
                 player_id, campfire_id, scene_id, channel_id, action_id,
                 pos_x, pos_y, pos_z, pos_dp, rot_x, rot_y, rot_z, rot_dp,
                 place_time, expire_time
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(player.0)
        .bind(next_id)
        .bind(scene_id)
        .bind(channel_id)
        .bind(action_id)
        .bind(i64::from(pos[0]))
        .bind(i64::from(pos[1]))
        .bind(i64::from(pos[2]))
        .bind(pos_dp)
        .bind(i64::from(rot[0]))
        .bind(i64::from(rot[1]))
        .bind(i64::from(rot[2]))
        .bind(rot_dp)
        .bind(place_time)
        .bind(expire_time)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(next_id)
    }

    async fn remove_campfire(
        &mut self,
        player: PlayerId,
        scene_id: u32,
        channel_id: u32,
        campfire_id: u32,
    ) -> Result<bool, StoreError> {
        let res = sqlx::query(
            "DELETE FROM player_campfires
             WHERE player_id = ? AND scene_id = ? AND channel_id = ? AND campfire_id = ?",
        )
        .bind(player.0)
        .bind(scene_id)
        .bind(channel_id)
        .bind(campfire_id)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(res.rows_affected() > 0)
    }
}

fn campfire_from_row(r: &SqliteRow) -> Result<CampFireRow, StoreError> {
    Ok(CampFireRow {
        campfire_id: col(r, "campfire_id")?,
        player_id: col(r, "player_id")?,
        scene_id: col(r, "scene_id")?,
        channel_id: col(r, "channel_id")?,
        action_id: col(r, "action_id")?,
        pos_x: col(r, "pos_x")?,
        pos_y: col(r, "pos_y")?,
        pos_z: col(r, "pos_z")?,
        pos_dp: col(r, "pos_dp")?,
        rot_x: col(r, "rot_x")?,
        rot_y: col(r, "rot_y")?,
        rot_z: col(r, "rot_z")?,
        rot_dp: col(r, "rot_dp")?,
        place_time: col(r, "place_time")?,
        expire_time: col(r, "expire_time")?,
    })
}

fn xyz(pose: ScenePose) -> [Option<f64>; 3] {
    pose.position()
        .map_or([None; 3], |position| position.map(Some))
}

pub(crate) async fn upsert_record(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
    scene: u32,
    pose: ScenePose,
    record: Option<&[u8]>,
) -> Result<(), StoreError> {
    let [x, y, z] = xyz(pose);
    sqlx::query("INSERT INTO player_scene_states (player_id,scene_id,pos_x,pos_y,pos_z,rot_y,recorder_wire)
        VALUES (?,?,?,?,?,?,?) ON CONFLICT (player_id,scene_id) DO UPDATE SET
        pos_x=COALESCE(excluded.pos_x,pos_x),pos_y=COALESCE(excluded.pos_y,pos_y),pos_z=COALESCE(excluded.pos_z,pos_z),
        rot_y=COALESCE(excluded.rot_y,rot_y),recorder_wire=COALESCE(excluded.recorder_wire,recorder_wire)")
        .bind(player.0).bind(scene).bind(x).bind(y).bind(z).bind(pose.yaw()).bind(record)
        .execute(conn).await.map_err(backend)?;
    Ok(())
}
