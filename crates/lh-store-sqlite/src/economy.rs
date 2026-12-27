use crate::{
    SqliteRepository, SqliteStore, backend,
    state::{col, json},
};
use lh_application::{
    boot::SUPPLY_TOKEN,
    handlers::{
        economy_and_inventory::{
            EconomyReader, EconomyRepository, EnergyVitalityState, ShopPurchaseRow, SupplyBoxState,
            TempPackEntry,
        },
        item_ops::{ITEM_ENERGY, ITEM_VITALITY},
    },
    ports::StoreError,
    state::Gear,
};
use lh_types::PlayerId;
use serde_json::Value;
use sqlx::SqliteConnection;

fn shop_purchase_row(row: &sqlx::sqlite::SqliteRow) -> Result<ShopPurchaseRow, StoreError> {
    Ok(ShopPurchaseRow {
        grid_id: col(row, "grid_id")?,
        buy_times: col(row, "buy_times")?,
        update_time: col(row, "update_time")?,
        pool_id: col(row, "pool_id")?,
        pool_index: col(row, "pool_index")?,
        expires_at: col(row, "expires_at")?,
    })
}

impl EconomyReader for SqliteStore {
    async fn energy_vitality_state(
        &self,
        player: PlayerId,
    ) -> Result<EnergyVitalityState, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(backend)?;
        load_energy_vitality(&mut conn, player).await
    }

    async fn shop_purchases(
        &self,
        player: PlayerId,
        shop_id: u32,
    ) -> Result<Vec<ShopPurchaseRow>, StoreError> {
        let rows = sqlx::query(
            "SELECT * FROM player_shop_purchases
             WHERE player_id = ? AND shop_id = ? ORDER BY grid_id",
        )
        .bind(player.0)
        .bind(shop_id)
        .fetch_all(&self.pool)
        .await
        .map_err(backend)?;
        rows.iter().map(shop_purchase_row).collect()
    }
}

pub(crate) async fn load_temp_pack_with_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<Vec<TempPackEntry>, StoreError> {
    let rows =
        sqlx::query("SELECT * FROM player_temp_pack WHERE player_id = ? ORDER BY slot_index")
            .bind(player.0)
            .fetch_all(&mut *conn)
            .await
            .map_err(backend)?;
    rows.into_iter()
        .map(|r| {
            Ok(TempPackEntry {
                slot_index: col(&r, "slot_index")?,
                item_id: col(&r, "item_id")?,
                item_tag: col(&r, "item_tag")?,
                count: col(&r, "count")?,
                gear_category: col(&r, "gear_category")?,
                level: col(&r, "level")?,
                rank: col(&r, "rank")?,
                main_stats: json(&r, "main_stats_json")?,
                sub_stats: json(&r, "sub_stats_json")?,
            })
        })
        .collect()
}

pub(crate) async fn upsert_temp_pack_slot_with_conn(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
    entry: &TempPackEntry,
) -> Result<(), StoreError> {
    sqlx::query(
        "INSERT INTO player_temp_pack
         (player_id, slot_index, item_id, item_tag, count, gear_category, level, rank, main_stats_json, sub_stats_json)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (player_id, slot_index) DO UPDATE SET
            item_id = excluded.item_id,
            item_tag = excluded.item_tag,
            count = excluded.count,
            gear_category = excluded.gear_category,
            level = excluded.level,
            rank = excluded.rank,
            main_stats_json = excluded.main_stats_json,
            sub_stats_json = excluded.sub_stats_json",
    )
    .bind(player.0)
    .bind(entry.slot_index)
    .bind(entry.item_id)
    .bind(entry.item_tag)
    .bind(entry.count)
    .bind(&entry.gear_category)
    .bind(entry.level)
    .bind(entry.rank)
    .bind(entry.main_stats.to_string())
    .bind(entry.sub_stats.to_string())
    .execute(&mut *conn)
    .await
    .map_err(backend)?;
    Ok(())
}

pub(crate) async fn load_battle_bag_capacity_inputs(
    conn: &mut sqlx::SqliteConnection,
    player: PlayerId,
) -> Result<(Vec<(u32, u32)>, Vec<(u32, Vec<u32>)>), StoreError> {
    let nodes: Vec<(u32, u32)> = sqlx::query_as(
        "SELECT node_id, level FROM player_ability_nodes WHERE player_id = ? ORDER BY node_id",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;

    let mut pages_map = std::collections::BTreeMap::<u32, Vec<u32>>::new();
    let retained: Option<String> = sqlx::query_scalar(
        "SELECT body_json FROM canonical_retained_sections
         WHERE player_id = ? AND section = 'm1_boot_v1_2.ability_badges'",
    )
    .bind(player.0)
    .fetch_optional(&mut *conn)
    .await
    .map_err(backend)?;
    if let Some(body) = retained
        && let Ok(doc) = serde_json::from_str::<serde_json::Value>(&body)
        && let Some(arr) = doc.get("abilityBadgePages").and_then(|v| v.as_array())
    {
        for entry in arr {
            let Some(page) = entry
                .get("page")
                .and_then(|v| v.as_u64())
                .and_then(|n| u32::try_from(n).ok())
            else {
                continue;
            };
            let boxes = entry
                .get("activeBoxIds")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
                .collect();
            pages_map.insert(page, boxes);
        }
    }

    let db_pages: Vec<(u32, String)> = sqlx::query_as(
        "SELECT page_id, active_box_ids_json FROM player_ability_badge_pages WHERE player_id = ?",
    )
    .bind(player.0)
    .fetch_all(&mut *conn)
    .await
    .map_err(backend)?;
    for (page_id, boxes_json) in db_pages {
        if let Ok(boxes) = serde_json::from_str::<Vec<u32>>(&boxes_json) {
            pages_map.insert(page_id, boxes);
        }
    }
    Ok((nodes, pages_map.into_iter().collect()))
}

impl EconomyRepository for SqliteRepository {
    async fn energy_vitality_for_update(
        &mut self,
        player: PlayerId,
    ) -> Result<EnergyVitalityState, StoreError> {
        load_energy_vitality(&mut self.0, player).await
    }

    async fn save_energy_vitality(
        &mut self,
        player: PlayerId,
        state: &EnergyVitalityState,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_energy_vitality (
                player_id, energy_buy_num, energy_buy_day, energy_updated_at,
                vitality_buy_num, vitality_buy_day, vitality_updated_at,
                month_card_overdue_time, month_card_reward_days, month_card_last_claim_day
             ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                energy_buy_num = excluded.energy_buy_num,
                energy_buy_day = excluded.energy_buy_day,
                energy_updated_at = excluded.energy_updated_at,
                vitality_buy_num = excluded.vitality_buy_num,
                vitality_buy_day = excluded.vitality_buy_day,
                vitality_updated_at = excluded.vitality_updated_at,
                month_card_overdue_time = excluded.month_card_overdue_time,
                month_card_reward_days = excluded.month_card_reward_days,
                month_card_last_claim_day = excluded.month_card_last_claim_day",
        )
        .bind(player.0)
        .bind(state.energy_buy_num)
        .bind(state.energy_buy_day)
        .bind(state.energy_updated_at)
        .bind(state.vitality_buy_num)
        .bind(state.vitality_buy_day)
        .bind(state.vitality_updated_at)
        .bind(state.month_card_overdue_time)
        .bind(state.month_card_reward_days)
        .bind(state.month_card_last_claim_day)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn supply_box_for_update(
        &mut self,
        player: PlayerId,
    ) -> Result<Option<SupplyBoxState>, StoreError> {
        let conn = &mut *self.0;
        let unlocked: bool = sqlx::query_scalar(
            "SELECT EXISTS (
                SELECT 1 FROM player_unlock_functions WHERE player_id = ? AND function_id = ?
                UNION ALL SELECT 1 FROM player_items_stackable WHERE player_id = ? AND item_id = ? AND count > 0
            )",
        )
        .bind(player.0)
        .bind(SUPPLY_TOKEN)
        .bind(player.0)
        .bind(SUPPLY_TOKEN)
        .fetch_one(&mut *conn)
        .await
        .map_err(backend)?;
        let row: Option<(String, i64, String)> = sqlx::query_as(
            "SELECT box_state, next_reward_time, updated_utc FROM player_supply_box WHERE player_id = ?",
        )
        .bind(player.0)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
        if let Some((box_state, next_reward_time, claims)) = row {
            return Ok(Some(SupplyBoxState {
                box_state,
                next_reward_time,
                unlocked,
                claims,
            }));
        }
        // Fallback to canonical_retained_sections when row wasn't imported prior to 0008.
        let body: Option<String> = sqlx::query_scalar(
            "SELECT body_json FROM canonical_retained_sections WHERE player_id = ? AND section = 'm1_boot_v1_2.supply_box'",
        )
        .bind(player.0)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
        if let Some(raw) = body
            && let Ok(val) = serde_json::from_str::<Value>(&raw)
            && val.get("state").and_then(Value::as_str) == Some("known")
            && let Some(box_state) = val.get("box_state").and_then(Value::as_str)
        {
            let next_reward_time = val
                .get("nextRewardTime")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            return Ok(Some(SupplyBoxState {
                box_state: box_state.to_owned(),
                next_reward_time,
                unlocked,
                claims: String::new(),
            }));
        }
        Ok(None)
    }

    async fn save_supply_box(
        &mut self,
        player: PlayerId,
        box_state: &str,
        next_reward_time: i64,
        updated_utc: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_supply_box (player_id, box_state, next_reward_time, updated_utc)
             VALUES (?, ?, ?, ?)
             ON CONFLICT (player_id) DO UPDATE SET
                box_state = excluded.box_state,
                next_reward_time = excluded.next_reward_time,
                updated_utc = excluded.updated_utc",
        )
        .bind(player.0)
        .bind(box_state)
        .bind(next_reward_time)
        .bind(updated_utc)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn unlock_character_master(
        &mut self,
        player: PlayerId,
        character: u32,
    ) -> Result<bool, StoreError> {
        let result = sqlx::query(
            "UPDATE player_characters SET is_unlock_payment=1
         WHERE player_id=? AND character_id=? AND is_unlock_payment=0",
        )
        .bind(player.0)
        .bind(character)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(result.rows_affected() == 1)
    }
    async fn shop_purchase(
        &mut self,
        player: PlayerId,
        shop_id: u32,
        grid_id: u32,
    ) -> Result<Option<ShopPurchaseRow>, StoreError> {
        let row = sqlx::query(
            "SELECT * FROM player_shop_purchases WHERE player_id = ? AND shop_id = ? AND grid_id = ?",
        )
        .bind(player.0)
        .bind(shop_id)
        .bind(grid_id)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.as_ref().map(shop_purchase_row).transpose()
    }

    async fn record_shop_purchase(
        &mut self,
        player: PlayerId,
        shop_id: u32,
        purchase: &ShopPurchaseRow,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO player_shop_purchases (player_id, shop_id, grid_id, buy_times, update_time,
                                                 pool_id, pool_index, expires_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, shop_id, grid_id) DO UPDATE SET
                buy_times = excluded.buy_times,
                update_time = excluded.update_time,
                pool_id = excluded.pool_id,
                pool_index = excluded.pool_index,
                expires_at = excluded.expires_at",
        )
        .bind(player.0)
        .bind(shop_id)
        .bind(purchase.grid_id)
        .bind(purchase.buy_times)
        .bind(purchase.update_time)
        .bind(purchase.pool_id)
        .bind(purchase.pool_index)
        .bind(purchase.expires_at)
        .execute(&mut *self.0)
        .await
        .map_err(backend)?;
        Ok(())
    }

    async fn list_temp_pack(&mut self, player: PlayerId) -> Result<Vec<TempPackEntry>, StoreError> {
        let rows =
            sqlx::query("SELECT * FROM player_temp_pack WHERE player_id = ? ORDER BY slot_index")
                .bind(player.0)
                .fetch_all(&mut *self.0)
                .await
                .map_err(backend)?;
        rows.into_iter()
            .map(|r| {
                Ok(TempPackEntry {
                    slot_index: col(&r, "slot_index")?,
                    item_id: col(&r, "item_id")?,
                    item_tag: col(&r, "item_tag")?,
                    count: col(&r, "count")?,
                    gear_category: col(&r, "gear_category")?,
                    level: col(&r, "level")?,
                    rank: col(&r, "rank")?,
                    main_stats: json(&r, "main_stats_json")?,
                    sub_stats: json(&r, "sub_stats_json")?,
                })
            })
            .collect()
    }

    async fn delete_temp_pack_slot(
        &mut self,
        player: PlayerId,
        slot_index: u32,
    ) -> Result<Option<TempPackEntry>, StoreError> {
        let row = sqlx::query(
            "DELETE FROM player_temp_pack WHERE player_id = ? AND slot_index = ? RETURNING *",
        )
        .bind(player.0)
        .bind(slot_index)
        .fetch_optional(&mut *self.0)
        .await
        .map_err(backend)?;
        row.map(|r| {
            Ok(TempPackEntry {
                slot_index: col(&r, "slot_index")?,
                item_id: col(&r, "item_id")?,
                item_tag: col(&r, "item_tag")?,
                count: col(&r, "count")?,
                gear_category: col(&r, "gear_category")?,
                level: col(&r, "level")?,
                rank: col(&r, "rank")?,
                main_stats: json(&r, "main_stats_json")?,
                sub_stats: json(&r, "sub_stats_json")?,
            })
        })
        .transpose()
    }

    async fn replace_temp_pack(
        &mut self,
        player: PlayerId,
        entries: &[TempPackEntry],
    ) -> Result<(), StoreError> {
        let conn = &mut *self.0;
        sqlx::query("DELETE FROM player_temp_pack WHERE player_id = ?")
            .bind(player.0)
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        for entry in entries {
            sqlx::query(
                "INSERT INTO player_temp_pack
                 (player_id, slot_index, item_id, item_tag, count, gear_category, level, rank, main_stats_json, sub_stats_json)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(player.0)
            .bind(entry.slot_index)
            .bind(entry.item_id)
            .bind(entry.item_tag)
            .bind(entry.count)
            .bind(&entry.gear_category)
            .bind(entry.level)
            .bind(entry.rank)
            .bind(entry.main_stats.to_string())
            .bind(entry.sub_stats.to_string())
            .execute(&mut *conn)
            .await
            .map_err(backend)?;
        }
        Ok(())
    }

    async fn battle_bag_capacity_inputs(
        &mut self,
        player: PlayerId,
    ) -> Result<(Vec<(u32, u32)>, Vec<(u32, Vec<u32>)>), StoreError> {
        load_battle_bag_capacity_inputs(&mut self.0, player).await
    }

    async fn equip_temp_gear_on_character(
        &mut self,
        player: PlayerId,
        char_id: u32,
        category: &str,
        instance_id: u32,
        armor_slot: Option<i32>,
    ) -> Result<Vec<Gear>, StoreError> {
        let conn = &mut *self.0;
        let active_idx: Option<u32> = sqlx::query_scalar(
            "SELECT in_use_equipment_preset_idx FROM player_characters WHERE player_id = ? AND character_id = ?",
        )
        .bind(player.0)
        .bind(char_id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
        let Some(preset_idx) = active_idx else {
            return Err(StoreError::MissingConfig);
        };
        let row = sqlx::query(
            "SELECT weapon_instance_id, armor_instance_ids_json, poster_instance_ids_json
             FROM character_equipment_presets WHERE player_id = ? AND character_id = ? AND preset_index = ?",
        )
        .bind(player.0)
        .bind(char_id)
        .bind(preset_idx)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
        let (mut weapon_id, mut armors, posters): (
            Option<u32>,
            Vec<lh_application::state::EquipmentItem>,
            Vec<lh_application::state::EquipmentItem>,
        ) = if let Some(r) = row {
            (
                col(&r, "weapon_instance_id")?,
                json(&r, "armor_instance_ids_json")?,
                json(&r, "poster_instance_ids_json")?,
            )
        } else {
            (None, Vec::new(), Vec::new())
        };
        let mut replaced = Vec::new();
        if category.eq_ignore_ascii_case("weapon") {
            replaced.extend(weapon_id);
            weapon_id = Some(instance_id);
        } else if category.eq_ignore_ascii_case("armor") {
            let slot = armor_slot.ok_or(StoreError::MissingConfig)?;
            armors.retain(|item| {
                if let lh_application::state::EquipmentItem::Slotted {
                    slot: s,
                    instance_id,
                } = item
                    && *s == slot
                {
                    replaced.push(*instance_id);
                    false
                } else {
                    true
                }
            });
            armors.push(lh_application::state::EquipmentItem::Slotted { slot, instance_id });
        }
        let mut changed = Vec::with_capacity(replaced.len() + 1);
        for prev in replaced {
            let row = sqlx::query(
                "UPDATE player_items_instanced SET equipped_character_id = NULL
                 WHERE player_id = ? AND instance_id = ? RETURNING *",
            )
            .bind(player.0)
            .bind(prev)
            .fetch_optional(&mut *conn)
            .await
            .map_err(backend)?;
            if let Some(row) = row {
                changed.push(crate::character_equipment::gear_row(row)?);
            }
        }
        sqlx::query(
            "INSERT INTO character_equipment_presets (player_id, character_id, preset_index, weapon_instance_id, armor_instance_ids_json, poster_instance_ids_json)
             VALUES (?, ?, ?, ?, ?, ?)
             ON CONFLICT (player_id, character_id, preset_index) DO UPDATE SET
                weapon_instance_id = excluded.weapon_instance_id,
                armor_instance_ids_json = excluded.armor_instance_ids_json",
        )
        .bind(player.0)
        .bind(char_id)
        .bind(preset_idx)
        .bind(weapon_id)
        .bind(serde_json::to_string(&armors).map_err(backend)?)
        .bind(serde_json::to_string(&posters).map_err(backend)?)
        .execute(&mut *conn)
        .await
        .map_err(backend)?;
        let row = sqlx::query(
            "UPDATE player_items_instanced SET equipped_character_id = ?
             WHERE player_id = ? AND instance_id = ? RETURNING *",
        )
        .bind(char_id)
        .bind(player.0)
        .bind(instance_id)
        .fetch_one(&mut *conn)
        .await
        .map_err(backend)?;
        changed.push(crate::character_equipment::gear_row(row)?);
        Ok(changed)
    }
}

async fn load_energy_vitality(
    conn: &mut SqliteConnection,
    player: PlayerId,
) -> Result<EnergyVitalityState, StoreError> {
    let energy: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT count FROM player_items_stackable WHERE player_id = ? AND item_id = ?), 0)",
    )
    .bind(player.0)
    .bind(ITEM_ENERGY)
    .fetch_one(&mut *conn)
    .await
    .map_err(backend)?;
    let vitality: i64 = sqlx::query_scalar(
        "SELECT COALESCE((SELECT count FROM player_items_stackable WHERE player_id = ? AND item_id = ?), 0)",
    )
    .bind(player.0)
    .bind(ITEM_VITALITY)
    .fetch_one(&mut *conn)
    .await
    .map_err(backend)?;
    let row = sqlx::query("SELECT * FROM player_energy_vitality WHERE player_id = ?")
        .bind(player.0)
        .fetch_optional(&mut *conn)
        .await
        .map_err(backend)?;
    if let Some(r) = row {
        Ok(EnergyVitalityState {
            energy,
            energy_buy_num: col(&r, "energy_buy_num")?,
            energy_buy_day: col(&r, "energy_buy_day")?,
            energy_updated_at: col(&r, "energy_updated_at")?,
            vitality,
            vitality_buy_num: col(&r, "vitality_buy_num")?,
            vitality_buy_day: col(&r, "vitality_buy_day")?,
            vitality_updated_at: col(&r, "vitality_updated_at")?,
            month_card_overdue_time: col(&r, "month_card_overdue_time")?,
            month_card_reward_days: col(&r, "month_card_reward_days")?,
            month_card_last_claim_day: col(&r, "month_card_last_claim_day")?,
        })
    } else {
        Ok(EnergyVitalityState {
            energy,
            energy_buy_num: 0,
            energy_buy_day: 0,
            energy_updated_at: 0,
            vitality,
            vitality_buy_num: 0,
            vitality_buy_day: 0,
            vitality_updated_at: 0,
            month_card_overdue_time: 0,
            month_card_reward_days: 0,
            month_card_last_claim_day: 0,
        })
    }
}
