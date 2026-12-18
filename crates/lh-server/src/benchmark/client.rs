use anyhow::{Context, Result, ensure};
use futures_util::{SinkExt, StreamExt};
use lh_net::{Frame, FrameCodec, framed};
use lh_proto::{commands as cmd, pb};
use lh_types::MsgId;
use prost::Message;
use std::net::SocketAddr;
use tokio::net::TcpStream;
use tokio_util::codec::Framed;

use crate::{
    fixture::{self, OK},
    service,
};

pub struct Client {
    io: Framed<TcpStream, FrameCodec>,
    counters: fixture::RequestCounters,
    server_seq: u32,
}

impl Client {
    pub async fn connect(addr: SocketAddr) -> Result<Self> {
        Ok(Self {
            io: framed(TcpStream::connect(addr).await?)?,
            counters: fixture::RequestCounters::default(),
            server_seq: 0,
        })
    }

    pub async fn boot(addr: SocketAddr, profile: u32) -> Result<Self> {
        let mut client = Self::connect(addr).await?;
        client
            .send(
                cmd::VERIFY_LOGIN_TOKEN_REQ,
                &pb::VerifyLoginTokenReq {
                    sdk_uid: service::identity(profile),
                    login_token: fixture::SESSION_TOKEN.into(),
                    ..Default::default()
                },
            )
            .await?;
        let verified: pb::VerifyLoginTokenRsp = client.recv(cmd::VERIFY_LOGIN_TOKEN_RSP).await?;
        ensure!(
            verified.status == OK && verified.user_id == profile + 1 && verified.is_server_open
        );
        client
            .send(cmd::PLAYER_LOGIN_REQ, &pb::PlayerLoginReq::default())
            .await?;
        let login: pb::PlayerLoginRsp = client.recv(cmd::PLAYER_LOGIN_RSP).await?;
        ensure!(login.status == OK && login.scene_id == 9999 && login.server_time_ms > 0);

        client
            .send(cmd::PLAYER_MAIN_DATA_REQ, &pb::PlayerMainDataReq::default())
            .await?;
        let profile_data: pb::PlayerMainDataRsp = client.recv(cmd::PLAYER_MAIN_DATA_RSP).await?;
        ensure!(
            profile_data.status == OK
                && profile_data.player_id == profile + 1
                && profile_data.world_level == 5
        );
        ensure!(profile_data.characters.len() == fixture::CHARACTERS as usize);
        let presets = profile_data
            .characters
            .iter()
            .flat_map(|character| &character.outfit_presets)
            .collect::<Vec<_>>();
        ensure!(
            presets.len() == fixture::PRESETS as usize
                && presets
                    .iter()
                    .all(|preset| preset.outfit_hide_info.is_some())
        );
        let (mut gear, mut stacks) = (0, 0);
        while gear + stacks < fixture::STACKS + fixture::GEAR {
            let pack: pb::PackNotice = client.recv(cmd::PACK_NOTICE).await?;
            ensure!(pack.status == OK && !pack.items.is_empty());
            for item in pack.items {
                use pb::item_info::Item;
                match item.main_item.and_then(|item| item.item) {
                    Some(Item::Weapon(_)) => gear += 1,
                    Some(Item::BaseItem(_)) => stacks += 1,
                    _ => anyhow::bail!("unexpected inventory entry"),
                }
            }
        }
        ensure!((gear, stacks) == (fixture::GEAR, fixture::STACKS));
        let scene: pb::SceneDataNotice = client.recv(cmd::SCENE_DATA_NOTICE).await?;
        ensure!(scene.status == OK);
        let scene = scene.data.context("missing scene payload")?;
        ensure!(scene.scene_id == login.scene_id && scene.channel_id == login.channel_id);
        ensure!(
            scene
                .scene_garden_data
                .context("missing garden")?
                .garden_furniture_info_map
                .len()
                == fixture::FURNITURE as usize
        );
        Ok(client)
    }

    pub async fn ping(&mut self, timestamp: i64) -> Result<()> {
        self.send(
            cmd::PLAYER_PING_REQ,
            &pb::PlayerPingReq {
                client_time_ms: timestamp,
            },
        )
        .await?;
        let ping: pb::PlayerPingRsp = self.recv(cmd::PLAYER_PING_RSP).await?;
        ensure!(ping.status == OK && ping.client_time_ms == timestamp && ping.server_time_ms > 0);
        Ok(())
    }

    pub async fn sign(&mut self, sign: String) -> Result<()> {
        let request = pb::ChangeSignReq { sign };
        self.send(cmd::CHANGE_SIGN_REQ, &request).await?;
        let response: pb::ChangeSignRsp = self.recv(cmd::CHANGE_SIGN_RSP).await?;
        ensure!(response.status == OK && response.sign == request.sign);
        Ok(())
    }

    pub async fn place(&mut self, instance: i64) -> Result<()> {
        let request = pb::PlaceFurnitureReq {
            furniture_id: instance,
            furniture_item_id: fixture::FURNITURE_ITEM,
            layer_num: 2,
            pos: Some(pb::Vector3 {
                x: 5,
                y: 2,
                z: 9,
                decimal_places: 1,
            }),
            ..Default::default()
        };
        self.send(cmd::PLACE_FURNITURE_REQ, &request).await?;
        let response: pb::PlaceFurnitureRsp = self.recv(cmd::PLACE_FURNITURE_RSP).await?;
        let notice: pb::SceneGardenFurnitureUpdateNotice =
            self.recv(cmd::SCENE_GARDEN_FURNITURE_UPDATE_NOTICE).await?;
        let stock: pb::FurnitureItemChangeNotice =
            self.recv(cmd::FURNITURE_ITEM_CHANGE_NOTICE).await?;
        ensure!(
            stock.status == OK && stock.furniture_item_info.is_some(),
            "furniture stock update is missing"
        );
        let details = response
            .furniture_details_info
            .context("missing placed furniture")?;
        ensure!(
            response.status == OK
                && notice.status == OK
                && Some(&details) == notice.furniture_info.as_ref()
        );
        ensure!(
            details.furniture_id == instance
                && details.furniture_item_id == request.furniture_item_id
                && details.pos == request.pos
                && details.layer_num == request.layer_num
        );
        Ok(())
    }

    async fn send(&mut self, id: MsgId, body: &impl Message) -> Result<()> {
        let (packet, cs_seq_id) = self.counters.next(id);
        self.io
            .send(Frame::message(id, packet, cs_seq_id, body))
            .await?;
        Ok(())
    }

    async fn recv<M: Message + Default>(&mut self, id: MsgId) -> Result<M> {
        let frame = self
            .io
            .next()
            .await
            .context("server closed before reply")??;
        self.server_seq += 1;
        ensure!(
            frame.msg_id() == id
                && frame.head.packet_id == self.counters.packet_id
                && frame.head.seq_id == self.server_seq,
            "unexpected reply: expected message {}, correlation {}, seq {}; got {:?}",
            id.0,
            self.counters.packet_id,
            self.server_seq,
            frame.head
        );
        Ok(frame.decode_message()?)
    }
}
