use crate::{
    ServiceError, finish,
    handlers::item_ops::{
        BatchInventoryRepository, GrantOutcome, OK, grant_items, map_status, push_grant_notices,
        reply_bytes,
    },
    ports::{
        CommandContext, HandlerOutput, InboundCommand, StoreError, SubsystemHandler, UnitOfWork,
    },
};
use lh_domain::DomainError;
use lh_proto::{commands as cmd, pb, saved_wire};
use lh_types::{MsgId, PlayerId};
use prost::Message;
use serde_json::Value;
use std::future::Future;

pub struct AccountAndSocial;

#[derive(Clone, Debug)]
pub struct MailRow {
    pub mail_id: u32,
    pub model_id: u32,
    pub mail_state: i32,
    pub sender: String,
    pub send_time: i64,
    pub content_type: i32,
    pub title: String,
    pub content: String,
    pub overdue_day: u32,
    pub items: Vec<(u32, i64)>,
    pub reward_json: String,
    pub rewards: Vec<(u32, u32)>,
    pub is_questionnaire: bool,
    pub collect_status: bool,
    pub is_gem_duel: bool,
    pub deleted: bool,
}

pub trait AccountSocialReader: Sync {
    fn list_mails(
        &self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<MailRow>, StoreError>> + Send;
}

pub trait AccountSocialRepository: BatchInventoryRepository {
    fn list_mails_tx(
        &mut self,
        player: PlayerId,
    ) -> impl Future<Output = Result<Vec<MailRow>, StoreError>> + Send;

    fn update_mail_state_tx(
        &mut self,
        player: PlayerId,
        mail_id: u32,
        mail_state: i32,
        collect_status: bool,
        deleted: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    fn try_redeem_code_tx(
        &mut self,
        player: PlayerId,
        code: &str,
        now: i64,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

impl<S> SubsystemHandler<S> for AccountAndSocial
where
    S: UnitOfWork + AccountSocialReader,
    for<'a> S::Transaction<'a>: AccountSocialRepository,
{
    const REQUESTS: &'static [MsgId] = &[cmd::OPERATE_MAILS_REQ, cmd::USE_REDEMPTION_CODE_REQ];

    async fn handle(
        &self,
        ctx: &CommandContext<'_, S>,
        frame: &InboundCommand<'_>,
    ) -> Result<HandlerOutput, ServiceError> {
        match frame.msg_id {
            cmd::OPERATE_MAILS_REQ => handle_operate_mails(ctx, frame).await,
            cmd::USE_REDEMPTION_CODE_REQ => handle_redemption_code(ctx, frame).await,
            _ => Err(StoreError::InvalidSceneRequest.into()),
        }
    }
}

pub fn mail_to_pb(m: &MailRow) -> pb::MailBriefData {
    let reward = match serde_json::from_str::<Value>(&m.reward_json) {
        Ok(Value::Array(arr)) => arr
            .iter()
            .filter_map(|entry| saved_wire::decode::<pb::ItemDetail>("ItemDetail", entry).ok())
            .collect(),
        _ => Vec::new(),
    };
    let items = if !m.items.is_empty() || !reward.is_empty() {
        m.items
            .iter()
            .map(|&(item_id, num)| pb::BaseItem { item_id, num })
            .collect()
    } else {
        m.rewards
            .iter()
            .map(|&(item_id, count)| pb::BaseItem {
                item_id,
                num: i64::from(count),
            })
            .collect()
    };
    pb::MailBriefData {
        mail_id: m.mail_id,
        model_id: m.model_id,
        mail_state: m.mail_state,
        sender: m.sender.clone(),
        send_time: m.send_time,
        content_type: m.content_type,
        title: m.title.clone(),
        content: m.content.clone(),
        overdue_day: m.overdue_day,
        reward,
        items,
        is_questionnaire: m.is_questionnaire,
        collect_status: m.collect_status,
        is_gem_duel: m.is_gem_duel,
    }
}

async fn handle_operate_mails<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + AccountSocialReader,
    for<'a> S::Transaction<'a>: AccountSocialRepository,
{
    let req =
        pb::OperateMailsReq::decode(frame.payload).map_err(|_| StoreError::InvalidSceneRequest)?;
    let collect_max = usize::try_from(
        ctx.catalog
            .global_config_u32("Mail_CollectMax_Count")
            .unwrap_or(30),
    )
    .unwrap_or(30);
    let mut tx = ctx.store.begin().await?;
    let res: Result<(pb::OperateMailsRsp, GrantOutcome), ServiceError> = async {
        let mut mails = tx.list_mails_tx(ctx.player).await?;
        let mut claim_pairs: Vec<(u32, u32)> = Vec::new();
        let mut deleted_ids: Vec<u32> = Vec::new();
        let mut out_collect = false;
        match req.operate_type {
            // READ = 1
            1 => {
                let m = mails
                    .iter_mut()
                    .find(|m| !m.deleted && m.mail_id == req.mail_id)
                    .ok_or(DomainError::InvalidInput)?;
                if m.mail_state == 0 {
                    m.mail_state = 1;
                    tx.update_mail_state_tx(ctx.player, m.mail_id, 1, m.collect_status, false)
                        .await?;
                }
            }
            // DELETE_ALL_READED = 3
            3 => {
                for m in &mut mails {
                    if !m.deleted && !m.collect_status && (m.mail_state == 1 || m.mail_state == 3) {
                        m.deleted = true;
                        deleted_ids.push(m.mail_id);
                        tx.update_mail_state_tx(
                            ctx.player,
                            m.mail_id,
                            m.mail_state,
                            m.collect_status,
                            true,
                        )
                        .await?;
                    }
                }
            }
            // CLAIM_ALL = 4
            4 => {
                for m in &mut mails {
                    if !m.deleted && m.mail_state != 3 && !m.rewards.is_empty() {
                        claim_pairs.extend(m.rewards.iter().copied());
                        m.mail_state = 3;
                        tx.update_mail_state_tx(ctx.player, m.mail_id, 3, m.collect_status, false)
                            .await?;
                    }
                }
            }
            // CLAIM = 5
            5 => {
                let m = mails
                    .iter_mut()
                    .find(|m| !m.deleted && m.mail_id == req.mail_id)
                    .ok_or(DomainError::InvalidInput)?;
                if m.mail_state == 3 {
                    return Err(DomainError::AlreadyClaimed.into());
                }
                if m.rewards.is_empty() {
                    return Err(DomainError::InvalidInput.into());
                }
                claim_pairs.extend(m.rewards.iter().copied());
                m.mail_state = 3;
                tx.update_mail_state_tx(ctx.player, m.mail_id, 3, m.collect_status, false)
                    .await?;
            }
            // COLLECT = 6 (toggle favorite/collected status up to collect_max)
            6 => {
                let cur_collected = mails
                    .iter()
                    .filter(|m| !m.deleted && m.collect_status)
                    .count();
                let m = mails
                    .iter_mut()
                    .find(|m| !m.deleted && m.mail_id == req.mail_id)
                    .ok_or(DomainError::InvalidInput)?;
                if !m.collect_status && cur_collected >= collect_max {
                    return Err(DomainError::LimitReached.into());
                }
                m.collect_status = !m.collect_status;
                out_collect = m.collect_status;
                tx.update_mail_state_tx(
                    ctx.player,
                    m.mail_id,
                    m.mail_state,
                    m.collect_status,
                    false,
                )
                .await?;
            }
            _ => return Err(DomainError::InvalidInput.into()),
        }
        let grant = if claim_pairs.is_empty() {
            GrantOutcome::default()
        } else {
            for &(item_id, count) in &claim_pairs {
                if item_id == 0 || count == 0 {
                    return Err(DomainError::InvalidInput.into());
                }
                if ctx.catalog.item_tag(item_id).is_none() {
                    return Err(DomainError::MissingConfig.into());
                }
            }
            grant_items(&mut tx, ctx.catalog, ctx.player, &claim_pairs).await?
        };
        let remaining: Vec<pb::MailBriefData> = mails
            .iter()
            .filter(|m| !m.deleted)
            .map(mail_to_pb)
            .collect();
        let rsp = pb::OperateMailsRsp {
            status: OK,
            mails: remaining,
            claim_result: grant.details.clone(),
            deleted_mail_ids: deleted_ids,
            operate_type: req.operate_type,
            collect_status: out_collect,
        };
        Ok((rsp, grant))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant)) => {
            let mut out = reply_bytes(cmd::OPERATE_MAILS_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            Ok(out)
        }
        Err(err) => {
            let status =
                super::item_ops::map_limit_or_status(&err, pb::StatusCode::MailCollectNumLimit);
            Ok(reply_bytes(
                cmd::OPERATE_MAILS_RSP,
                status,
                pb::OperateMailsRsp {
                    status,
                    operate_type: req.operate_type,
                    ..Default::default()
                }
                .encode_to_vec(),
            ))
        }
    }
}

async fn handle_redemption_code<S>(
    ctx: &CommandContext<'_, S>,
    frame: &InboundCommand<'_>,
) -> Result<HandlerOutput, ServiceError>
where
    S: UnitOfWork + AccountSocialReader,
    for<'a> S::Transaction<'a>: AccountSocialRepository,
{
    let req = pb::UseRedemptionCodeReq::decode(frame.payload)
        .map_err(|_| StoreError::InvalidSceneRequest)?;
    let code = req.code.trim().to_ascii_uppercase();
    if code.is_empty() || code.len() > 32 {
        let status = map_status(&ServiceError::Domain(DomainError::InvalidInput));
        return Ok(reply_bytes(
            cmd::USE_REDEMPTION_CODE_RSP,
            status,
            pb::UseRedemptionCodeRsp {
                status,
                code,
                rewards: Vec::new(),
            }
            .encode_to_vec(),
        ));
    }
    let reward_pairs: Vec<(u32, u32)> = match code.as_str() {
        "OVERFIELD2026" | "LOCALPLAY" => vec![(101, 1000), (102, 160)],
        _ => {
            let status = map_status(&ServiceError::Domain(DomainError::MissingConfig));
            return Ok(reply_bytes(
                cmd::USE_REDEMPTION_CODE_RSP,
                status,
                pb::UseRedemptionCodeRsp {
                    status,
                    code,
                    rewards: Vec::new(),
                }
                .encode_to_vec(),
            ));
        }
    };
    let now = ctx.clock.unix_seconds();
    let mut tx = ctx.store.begin().await?;
    let res: Result<(pb::UseRedemptionCodeRsp, GrantOutcome), ServiceError> = async {
        if !tx.try_redeem_code_tx(ctx.player, &code, now).await? {
            return Err(DomainError::AlreadyClaimed.into());
        }
        let grant = grant_items(&mut tx, ctx.catalog, ctx.player, &reward_pairs).await?;
        let rsp = pb::UseRedemptionCodeRsp {
            status: OK,
            code: code.clone(),
            rewards: grant.details.clone(),
        };
        Ok((rsp, grant))
    }
    .await;
    match finish(tx, res).await {
        Ok((rsp, grant)) => {
            let mut out = reply_bytes(cmd::USE_REDEMPTION_CODE_RSP, OK, rsp.encode_to_vec());
            push_grant_notices(&mut out, &grant);
            Ok(out)
        }
        Err(err) => {
            let status = map_status(&err);
            Ok(reply_bytes(
                cmd::USE_REDEMPTION_CODE_RSP,
                status,
                pb::UseRedemptionCodeRsp {
                    status,
                    code,
                    rewards: Vec::new(),
                }
                .encode_to_vec(),
            ))
        }
    }
}
