use crate::state::{self, Cmd, Status};
use crate::bedrock_move::{EYE, Mover};
use bedrock::protocol::v2168::enums::NewInteractionModel;
use bedrock::protocol::v2193::packets::{ClientPlayMode, PlayerAuthInputPacket};
use bedrock::auth::{AuthData, AuthPayload, AuthType, ClientData, encode_public_key};
use bedrock::network::login::{ClientIdentity, NetworkSettings};
use bedrock::network::tokio::{Client, Connection};
use bedrock::protocol::v662::enums::PlayStatus;
use bedrock::protocol::v662::packets::{
    ClientToServerHandshakePacket, LoginPacket, RequestChunkRadiusPacket,
    RequestNetworkSettingsPacket, SetLocalPlayerAsInitializedPacket,
};
use bedrock::protocol::v662::types::ActorRuntimeID;
use bedrock::protocol::v898::enums::CommandOriginType;
use bedrock::protocol::v898::packets::{CommandRequestPacket, TextPacket};
use bedrock::protocol::v898::types::CommandOriginData;
use bedrock::protocol::v2168::packets::ResourcePackClientResponsePacket;
use bedrock::protocol::ProtoVersion;
use std::net::{SocketAddr, ToSocketAddrs};
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;

const PROTOCOL: i32 = P::PROTOCOL_VERSION.cast_signed();

type BoxErr = Box<dyn std::error::Error + Send + Sync>;

/// Game version and protocol number this bot speaks.
pub fn version() -> (String, i32) {
    (P::GAME_VERSION.to_string(), PROTOCOL)
}

/// Starts a Bedrock bot as a task on the shared runtime.
pub fn spawn(
    rt: &tokio::runtime::Handle,
    name: String,
    host: String,
    port: u16,
    session: Option<crate::bedrock_login::Session>,
    rx: UnboundedReceiver<Cmd>,
) {
    rt.spawn(async move {
        state::set_status(&name, Status::Connecting);
        match &session {
            Some(s) => state::log(&name, format!("Connecting to {host}:{port} (Bedrock) as {}", s.gamertag)),
            None => state::log(&name, format!("Connecting to {host}:{port} (Bedrock, offline)")),
        }
        match run(&name, &host, port, session, rx).await {
            Ok(()) => {
                state::set_status(&name, Status::Offline);
                state::log(&name, "Disconnected");
            }
            Err(e) => {
                state::set_status(&name, Status::Error);
                state::log(&name, format!("Error: {e}"));
            }
        }
    });
}

async fn recv_one(conn: &mut Connection<P>) -> Result<P, BoxErr> {
    let batch = conn.recv().await.map_err(|e| e.to_string())?;
    batch.into_iter().next().ok_or_else(|| "Connection closed".into())
}

async fn send(conn: &mut Connection<P>, pk: P) -> Result<(), BoxErr> {
    conn.send(&[pk]).await.map_err(|e| e.to_string().into())
}

/// Returns the packets the server sent in the same batch after "LoginSuccess".
async fn login(conn: &mut Connection<P>, identity: &ClientIdentity) -> Result<Vec<P>, BoxErr> {
    send(
        conn,
        P::RequestNetworkSettingsPacket(Box::new(RequestNetworkSettingsPacket {
            client_network_version: PROTOCOL,
        })),
    )
    .await?;

    let P::NetworkSettingsPacket(settings) = recv_one(conn).await? else {
        return Err("Server sent no network settings".into());
    };
    let settings = NetworkSettings::from_wire(
        settings.compression_algorithm as u16,
        settings.compression_threshold,
    )
    .map_err(|e| e.to_string())?;
    conn.enable_compression(settings.compression);

    send(
        conn,
        P::LoginPacket(Box::new(LoginPacket {
            client_network_version: PROTOCOL,
            connection_request: identity.request().to_vec(),
        })),
    )
    .await?;

    loop {
        let batch = conn.recv().await.map_err(|e| e.to_string())?;
        let mut it = batch.into_iter();
        while let Some(pk) = it.next() {
            match pk {
            P::ServerToClientHandshakePacket(h) => {
                let enc = identity
                    .finish_encryption(&h.handshake_web_token)
                    .map_err(|e| e.to_string())?;
                conn.enable_encryption(enc);
                send(conn, P::ClientToServerHandshakePacket(Box::new(ClientToServerHandshakePacket {}))).await?;
            }
            P::PlayStatusPacket(p) => match p.status {
                PlayStatus::LoginSuccess => return Ok(it.collect()),
                s => return Err(format!("Login rejected: {s:?}").into()),
            },
            P::DisconnectPacket(p) => return Err(format!("Server disconnected: {:?}", p.message).into()),
            _ => {}
            }
        }
    }
}

/// Bedrock server list query (RakNet "unconnected ping"), the same one every
/// Minecraft client sends for its server list. Returns the MOTD text.
pub async fn ping(addr: SocketAddr) -> Option<String> {
    const MAGIC: [u8; 16] = [
        0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56, 0x78,
    ];
    let sock = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
    let mut pkt = vec![0x01];
    pkt.extend_from_slice(&1u64.to_be_bytes());
    pkt.extend_from_slice(&MAGIC);
    pkt.extend_from_slice(&2u64.to_be_bytes());
    let mut buf = [0u8; 2048];
    for _ in 0..3 {
        sock.send_to(&pkt, addr).await.ok()?;
        if let Ok(Ok((n, _))) =
            tokio::time::timeout(Duration::from_secs(2), sock.recv_from(&mut buf)).await
        {
            // 0x1c | time(8) | server GUID(8) | magic(16) | length(2) | MOTD
            if n > 35 && buf[0] == 0x1c {
                return Some(String::from_utf8_lossy(&buf[35..n]).to_string());
            }
        }
    }
    None
}

pub fn resolve(host: &str, port: u16) -> Result<SocketAddr, BoxErr> {
    (host, port)
        .to_socket_addrs()?
        .find(|a| a.is_ipv4())
        .ok_or_else(|| "Address not found".into())
}

async fn run(
    name: &str,
    host: &str,
    port: u16,
    session: Option<crate::bedrock_login::Session>,
    mut rx: UnboundedReceiver<Cmd>,
) -> Result<(), BoxErr> {
    let addr = resolve(host, port)?;

    // Pre-check: is there a Bedrock server, and which version?
    match ping(addr).await {
        Some(motd) => {
            let f: Vec<&str> = motd.split(';').collect();
            let server_proto = f.get(2).and_then(|p| p.parse::<i32>().ok());
            let server_ver = f.get(3).copied().unwrap_or("?");
            let title = f.get(1).copied().unwrap_or("");
            state::log(
                name,
                format!(
                    "Server found: “{title}”, Bedrock {server_ver} (protocol {}). Bot speaks {} (protocol {PROTOCOL}).",
                    server_proto.map(|p| p.to_string()).unwrap_or("?".into()),
                    P::GAME_VERSION
                ),
            );
            if let Some(sp) = server_proto
                && sp != PROTOCOL
            {
                state::log(
                    name,
                    "Error: version mismatch – the server needs a different Bedrock version than the bot.",
                );
            }
        }
        None => {
            // some servers do not answer the ping – connect anyway
            state::log(
                name,
                format!("{host}:{port}: no classic Bedrock ping – trying the new Bedrock transport …"),
            );
        }
    }

    let key = ClientIdentity::generate_key();
    let key_copy = key.clone();
    let mut mp_token: Option<String> = None;
    let identity = match &session {
        None => {
            let client_data = ClientData::offline(P::GAME_VERSION, &addr.to_string(), name);
            ClientIdentity::offline(key, name, &client_data).map_err(|e| e.to_string())?
        }
        Some(s) => {
            // get a Minecraft token bound to exactly this connection key
            let public_key = encode_public_key(&key.public_key()).map_err(|e| e.to_string())?;
            let token = crate::bedrock_login::multiplayer_token(s, &public_key).await?;
            mp_token = Some(token.clone());
            let auth = AuthData {
                auth_type: AuthType::Online,
                auth_payload: AuthPayload::Token(token),
            };
            let client_data = ClientData::offline(P::GAME_VERSION, &addr.to_string(), &s.gamertag);
            ClientIdentity::online(key, auth, &client_data).map_err(|e| e.to_string())?
        }
    };

    // Newer Bedrock servers (26.x) may use NetherNet (WebRTC) instead of RakNet:
    // they then answer GET /v1/join over HTTP on the same port.
    let nethernet = tokio::time::timeout(
        Duration::from_secs(4),
        bedrock::network::tokio::transport::NetherNetConnection::query_http(addr),
    )
    .await
    .ok()
    .and_then(|r| r.ok())
    .is_some();
    let mut conn: Connection<P> = if nethernet {
        state::log(name, "Server uses the new Bedrock transport (NetherNet/WebRTC) – connecting through it …");
        let fut = async {
            match mp_token.clone() {
                Some(tok) => {
                    // sign the offer with the player's Minecraft identity (otherwise 401)
                    let signing = p384::ecdsa::SigningKey::from(&key_copy);
                    let ident = nethernet_tokio::ServerIdentity::from_key(signing, "self", std::time::SystemTime::now(), None)
                        .map_err(|e| e.to_string())?
                        .with_fixed_token(tok);
                    bedrock::network::tokio::transport::NetherNetConnection::connect_http_with_identity(addr, ident)
                        .await
                        .map_err(|e| e.to_string())
                }
                None => bedrock::network::tokio::transport::NetherNetConnection::connect_http(addr)
                    .await
                    .map_err(|e| e.to_string()),
            }
        };
        let nc = tokio::time::timeout(Duration::from_secs(30), fut)
        .await
        .map_err(|_| "NetherNet connection timed out".to_string())?
        .map_err(|e| e.to_string())?;
        Connection::from_transport_conn(bedrock::network::tokio::transport::TransportLayerConnection::NetherNet(nc))
    } else {
        Client::new()
            .timeout(Duration::from_secs(30))
            .connect::<P>(addr)
            .await
            .map_err(|e| e.to_string())?
    };

    let mut pending = login(&mut conn, &identity).await?;
    state::log(name, "Login successful");

    let mut runtime_id: u64 = 0;
    let mut mv = Mover::default();
    let mut world = crate::world::World::default();
    let mut real_names: std::collections::HashMap<uuid::Uuid, String> = Default::default();
    let mut ticker = tokio::time::interval(Duration::from_millis(50));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut intro: Option<u32> = None; // ticks until walking forward after spawning
    // windows
    let mut item_names: std::collections::HashMap<i16, String> = Default::default();
    let mut block_titles: std::collections::HashMap<(i64, i64, i64), String> = Default::default();
    let mut open = None;
    let mut chest: Vec<Option<(state::SlotView, i32)>> = Vec::new();
    let mut chest_title = String::new();
    let mut form: Option<(u32, bool)> = None;
    let mut request_id: i32 = -1;

    loop {
        tokio::select! {
            batch = async { if pending.is_empty() { conn.recv().await.map_err(|e| e.to_string()) } else { Ok(std::mem::take(&mut pending)) } } => {
                let batch = batch?;
                for pk in batch {
                    match pk {
                        // ---------- windows (chest menus and forms) ----------
                        // ---------- world ----------
                        P::LevelChunkPacket(lc) => {
                            if lc.dimension_id == 0 {
                                world.load_chunk(lc.chunk_position.x, lc.chunk_position.z, lc.sub_chunk_count, &lc.serialized_chunk_data);
                            }
                        }
                        P::UpdateBlockPacket(u) => {
                            if u.layer == 0 {
                                let b = &u.block_position;
                                world.set_block(b.x, b.y as i32, b.z, u.block_runtime_id);
                            }
                        }
                        P::ItemComponentPacket(ic) => {
                            for it in &ic.items {
                                item_names.insert(it.runtime_id, it.component_item_name.clone());
                            }
                        }
                        P::BlockActorDataPacket(b) => {
                            if let Some(nbtx::Value::String(t)) = b.actor_data_tags.get("CustomName") {
                                let p = &b.block_position;
                                block_titles.insert((p.x as i64, p.y as i64, p.z as i64), strip_colors(&t.to_string()));
                            }
                        }
                        P::ContainerOpenPacket(c) => {
                            // container 0 is the player inventory – not a menu
                            if c.container_id.0 != 0 {
                                let p = &c.position;
                                let title = block_titles
                                    .get(&(p.x as i64, p.y as i64, p.z as i64))
                                    .cloned()
                                    .unwrap_or_else(|| "Window".to_string());
                                chest_title = title;
                                chest.clear();
                                open = Some(c);
                                state::set_window(name, Some(chest_window(&chest_title, &chest)));
                                state::log(name, format!("Window opened: {chest_title}"));
                            }
                        }
                        P::InventoryContentPacket(ic) => {
                            if let Some(o) = &open && ic.inventory_id as i64 == o.container_id.0 as i64 {
                                chest = ic.slots.iter().take(256).map(|s| slot_view(s, &item_names)).collect();
                                state::set_window(name, Some(chest_window(&chest_title, &chest)));
                            }
                        }
                        P::InventorySlotPacket(s) => {
                            if let Some(o) = &open && s.container_id as i64 == o.container_id.0 as i64 {
                                let i = s.slot as usize;
                                if i >= 256 {
                                    continue; // no real window is this big; ignore bogus indices
                                }
                                if chest.len() <= i {
                                    chest.resize(i + 1, None);
                                }
                                chest[i] = slot_view(&s.item, &item_names);
                                state::set_window(name, Some(chest_window(&chest_title, &chest)));
                            }
                        }
                        P::ContainerClosePacket(c) => {
                            if open.as_ref().is_some_and(|o| o.container_id.0 == c.container_id.0) {
                                open = None;
                                chest.clear();
                                state::set_window(name, None);
                            }
                        }
                        P::ModalFormRequestPacket(f) => {
                            match parse_form(&f.form_ui_json) {
                                Some((title, text, buttons, modal)) => {
                                    state::log(name, format!("Form opened: {title}"));
                                    form = Some((f.form_id, modal));
                                    state::set_window(name, Some(state::Window::Form { title, text, buttons }));
                                }
                                None => {
                                    // the bot cannot fill input forms (text fields) – decline cleanly
                                    state::log(name, "Server sent an input form – the bot can’t fill those, closed it");
                                    send(&mut conn, form_close(f.form_id)).await?;
                                }
                            }
                        }
                        P::ClientBoundCloseFormPacket(_) => {
                            if form.take().is_some() {
                                state::set_window(name, None);
                            }
                        }
                        P::ResourcePacksInfoPacket(_) => {
                            send(&mut conn, P::ResourcePackClientResponsePacket(Box::new(
                                ResourcePackClientResponsePacket::DownloadingFinished,
                            ))).await?;
                        }
                        P::ResourcePackStackPacket(_) => {
                            send(&mut conn, P::ResourcePackClientResponsePacket(Box::new(
                                ResourcePackClientResponsePacket::ResourcePackStackFinished,
                            ))).await?;
                        }
                        P::StartGamePacket(sg) => {
                            runtime_id = sg.target_runtime_id.0;
                            let (x, y, z) = sg.position;
                            state::set_position(name, (x as f64, y as f64, z as f64));
                            mv.pos = (x, y - EYE, z);
                            mv.yaw = sg.rotation.1;
                            send(&mut conn, P::RequestChunkRadiusPacket(Box::new(RequestChunkRadiusPacket {
                                chunk_radius: 4,
                                max_chunk_radius: 4,
                            }))).await?;
                        }
                        P::PlayStatusPacket(p) => {
                            if matches!(p.status, PlayStatus::PlayerSpawn) {
                                send(&mut conn, P::SetLocalPlayerAsInitializedPacket(Box::new(
                                    SetLocalPlayerAsInitializedPacket { player_id: ActorRuntimeID(runtime_id) },
                                ))).await?;
                                state::set_status(name, Status::Online);
                                state::log(name, "Spawned in the world");
                                mv.spawned = true;
                                world.learn_standing(mv.pos.0, mv.pos.1, mv.pos.2);
                                intro = Some(40);
                            }
                        }
                        // real names: Geyser lists a player only briefly, so remember uuid -> name
                        P::PlayerListPacket(pl) => {
                            for e in &pl.entries {
                                if let PlayerListEntryV::Add(a) = e {
                                    real_names.insert(a.uuid, a.player_name.clone());
                                    if real_names.len() > 2000 {
                                        real_names.clear();
                                    }
                                }
                            }
                        }
                        P::RemoveActorPacket(r) => {
                            mv.players.remove(&(r.target_actor_id.0 as u64));
                        }
                        P::AddPlayerPacket(a) => {
                            world.learn_standing(a.position.0, a.position.1, a.position.2);
                            let shown = real_names.get(&a.uuid).cloned().unwrap_or_else(|| a.player_name.clone());
                            mv.players.insert(a.target_runtime_id.0, (shown, a.position));
                        }
                        P::MovePlayerPacket(m) => {
                            let p = (m.position.0, m.position.1 - EYE, m.position.2);
                            if m.player_runtime_id.0 == runtime_id {
                                mv.reset_to(p);
                                mv.ack_teleport = true;
                                world.learn_standing(p.0, p.1, p.2);
                            } else if let Some(e) = mv.players.get_mut(&m.player_runtime_id.0) {
                                e.1 = p;
                                if m.on_ground {
                                    world.learn_standing(p.0, p.1, p.2);
                                }
                            }
                        }
                        P::MoveActorAbsolutePacket(m) => {
                            if let Some(e) = mv.players.get_mut(&m.move_data.actor_runtime_id.0) {
                                let p = m.move_data.position;
                                e.1 = (p.0, p.1 - EYE, p.2);
                            }
                        }
                        P::MoveActorDeltaPacket(m) => {
                            let d = &m.move_data;
                            if let Some(e) = mv.players.get_mut(&d.actor_runtime_id.0) {
                                if let Some(x) = d.position_x { e.1.0 = x; }
                                if let Some(y) = d.position_y { e.1.1 = y - EYE; }
                                if let Some(z) = d.position_z { e.1.2 = z; }
                            }
                        }
                        P::CorrectPlayerMovePredictionPacket(c) => {
                            mv.correct_to((c.position.0, c.position.1 - EYE, c.position.2));
                        }
                        P::NetworkStackLatencyPacket(l) if l.is_from_server => {
                            send(&mut conn, P::NetworkStackLatencyPacket(Box::new(
                                bedrock::protocol::v662::packets::NetworkStackLatencyPacket { creation_time: l.creation_time, is_from_server: false },
                            ))).await?;
                        }
                        P::TextPacket(t) => {
                            if let Some(line) = text_line(&t.message_type) {
                                state::log(name, format!("Chat: {}", strip_colors(&line)));
                            }
                        }
                        P::DisconnectPacket(p) => {
                            return Err(format!("Server disconnected: {:?}", p.message).into());
                        }
                        _ => {}
                    }
                }
            }
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { break };
                state::log(name, format!("Command: {cmd:?}"));
                match cmd {
                    Cmd::Chat(text) if text.starts_with('/') => send(&mut conn, command(&text)).await?,
                    Cmd::Chat(text) => send(&mut conn, chat(name, text)).await?,
                    Cmd::Command(c) => send(&mut conn, command(&c)).await?,
                    Cmd::Goto(x, y, z) => {
                        mv.follow = None;
                        mv.goal = Some((x as f32, y as f32, z as f32));
                    }
                    Cmd::Follow(p) => {
                        if mv.find(&p).is_none() {
                            state::log(name, format!("{p} is not in view yet – waiting until they show up"));
                        }
                        mv.goal = None;
                        mv.follow = Some(p);
                        mv.trail.clear();
                    }
                    Cmd::Stop => {
                        mv.goal = None;
                        mv.follow = None;
                    }
                    Cmd::Disconnect => break,
                    Cmd::ClickSlot(i) => {
                        let item = chest.get(i).cloned().flatten();
                        match (&open, item) {
                            (Some(_), Some((sv, net_id))) => {
                                // like a left click: take the stack from the window onto the cursor
                                let take = ItemStackRequestActionType::Take {
                                    amount: sv.count.min(64) as i8,
                                    source: slot_info(ContainerEnumName::LevelEntityContainer, i as i8, net_id),
                                    destination: slot_info(ContainerEnumName::CursorContainer, 0, 0),
                                };
                                send(&mut conn, stack_request(request_id, take)).await?;
                                request_id -= 2;
                            }
                            (Some(_), None) => state::log(name, "That slot is empty"),
                            (None, _) => state::log(name, "No window is open"),
                        }
                    }
                    Cmd::FormButton(b) => {
                        if let Some((id, modal)) = form.take() {
                            let pk = match b {
                                Some(i) if modal => form_answer(id, if i == 0 { "true" } else { "false" }),
                                Some(i) => form_answer(id, &i.to_string()),
                                None => form_close(id),
                            };
                            send(&mut conn, pk).await?;
                            state::set_window(name, None);
                        }
                    }
                    Cmd::CloseWindow => {
                        if let Some(o) = open.take() {
                            send(&mut conn, P::ContainerClosePacket(Box::new(
                                bedrock::protocol::v685::packets::ContainerClosePacket {
                                    container_id: o.container_id.clone(),
                                    container_type: o.container_type.clone(),
                                    server_initiated_close: false,
                                },
                            ))).await?;
                            chest.clear();
                        }
                        if let Some((id, _)) = form.take() {
                            send(&mut conn, form_close(id)).await?;
                        }
                        state::set_window(name, None);
                    }
                }
            }
            _ = ticker.tick(), if mv.spawned => {
                if let Some(n) = intro {
                    intro = n.checked_sub(1);
                    if n == 0 {
                        mv.forward(5.0);
                    }
                }
                let walking = mv.step(&world);
                if mv.tick % 100 == 0 {
                    world.forget_far(mv.pos.0, mv.pos.2, 5);
                }
                if mv.tick % 20 == 0 && crate::state::TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
                    if let Some(f) = &mv.follow { println!("FOLLOW target={:?} known={:?}", mv.find(f).map(|p| (p.0 as i32, p.1 as i32, p.2 as i32)), mv.players.values().map(|(n, _)| n.clone()).collect::<Vec<_>>()); }
                    println!("WALK chunks={} path={} ground={} pos=({:.1},{:.1},{:.1}) goal={:?}", world.chunk_count(), mv.path_len(), mv.on_ground, mv.pos.0, mv.pos.1, mv.pos.2, mv.goal.map(|g| (g.0 as i32, g.1 as i32, g.2 as i32)));
                }
                send(&mut conn, auth_input(&mut mv, walking)).await?;
                if mv.tick % 10 == 0 {
                    let p = mv.pos;
                    state::set_position(name, (p.0 as f64, p.1 as f64, p.2 as f64));
                }
            }
        }
    }
    conn.close().await;
    Ok(())
}

fn auth_input(mv: &mut Mover, walking: bool) -> P {
    let forward = if walking { (0.0, 1.0) } else { (0.0, 0.0) };
    let mut input_data = Vec::new();
    if walking {
        input_data.push(InputData::Up);
    }
    if mv.jumped {
        input_data.push(InputData::StartJumping);
        input_data.push(InputData::JumpDown);
        input_data.push(InputData::JumpPressedRaw);
    }
    if !mv.on_ground {
        input_data.push(InputData::Jumping);
    }
    if std::mem::take(&mut mv.ack_teleport) {
        input_data.push(InputData::HandleTeleport);
    }
    let r = mv.yaw.to_radians();
    P::PlayerAuthInputPacket(Box::new(PlayerAuthInputPacket {
        player_rotation: (mv.pitch, mv.yaw),
        player_position: (mv.pos.0, mv.pos.1 + EYE, mv.pos.2),
        move_vector: forward,
        player_head_rotation: mv.yaw,
        input_data,
        input_mode: InputMode::Mouse,
        play_mode: ClientPlayMode::Normal,
        new_interaction_model: NewInteractionModel::Crosshair,
        interact_rotation: (mv.pitch, mv.yaw),
        client_tick: mv.tick,
        pos_delta: mv.delta,
        item_use_transaction: None,
        item_stack_request: None,
        player_block_actions: None,
        vehicle_rotation: None,
        client_predicted_vehicle: None,
        analog_move_vector: forward,
        camera_orientation: (-r.sin(), 0.0, r.cos()),
        raw_move_vector: forward,
    }))
}

fn chat(name: &str, message: String) -> P {
    P::TextPacket(Box::new(TextPacket {
        localize: false,
        message_type: TextPacketType::Chat {
            player_name: name.to_string(),
            message,
        },
        sender_xuid: String::new(),
        platform_id: String::new(),
        filtered_message: None,
    }))
}

fn command(c: &str) -> P {
    let c = c.trim_start_matches('/');
    P::CommandRequestPacket(Box::new(CommandRequestPacket {
        command: format!("/{c}"),
        command_origin: CommandOriginData {
            command_type: CommandOriginType::Player,
            command_uuid: uuid::Uuid::new_v4(),
            request_id: String::new(),
            player_id: 0,
        },
        internal: false,
        version: "latest".to_string(),
    }))
}

fn text_line(t: &TextPacketType) -> Option<String> {
    match t {
        TextPacketType::Raw(s)
        | TextPacketType::Tip(s)
        | TextPacketType::SystemMessage(s)
        | TextPacketType::TextObject(s) => Some(s.clone()),
        TextPacketType::Chat { player_name, message }
        | TextPacketType::Whisper { player_name, message }
        | TextPacketType::Announcement { player_name, message } => {
            Some(format!("<{player_name}> {message}"))
        }
        TextPacketType::Translate { message, .. } => Some(message.clone()),
        _ => None,
    }
}

/// Removes Minecraft color codes (§x) and line breaks from chat text.
fn strip_colors(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else if c == '\n' || c == '\r' {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

// ---------- window helpers ----------

fn chest_window(title: &str, slots: &[Option<(state::SlotView, i32)>]) -> state::Window {
    state::Window::Chest {
        title: title.to_string(),
        slots: slots.iter().map(|s| s.as_ref().map(|(v, _)| v.clone())).collect(),
    }
}

/// Item -> display (name, count, lore) plus network id for clicks. Empty slot = None.
fn slot_view(
    it: &bedrock::protocol::v2168::types::NetworkItemStackDescriptorV2,
    names: &std::collections::HashMap<i16, String>,
) -> Option<(state::SlotView, i32)> {
    if it.id == 0 || it.stack_size == 0 {
        return None;
    }
    let (custom, lore) = item_nbt(&it.user_data_buffer);
    let name = custom.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| {
        names
            .get(&it.id)
            .map(|n| {
                let n = n.rsplit(':').next().unwrap_or(n).replace('_', " ");
                let mut c = n.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            })
            .unwrap_or_else(|| format!("Item #{}", it.id))
    });
    Some((state::SlotView { name, count: it.stack_size, lore }, it.net_id.unwrap_or(0)))
}

/// Reads display.Name and display.Lore from the item extra data (NBT, little endian).
fn item_nbt(buf: &[u8]) -> (Option<String>, Vec<String>) {
    struct R<'a>(&'a [u8], usize);
    impl R<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            let s = self.0.get(self.1..self.1 + n)?;
            self.1 += n;
            Some(s)
        }
        fn u8(&mut self) -> Option<u8> { self.take(1).map(|b| b[0]) }
        fn u16(&mut self) -> Option<u16> { self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]])) }
        fn i32(&mut self) -> Option<i32> { self.take(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]])) }
        fn str(&mut self) -> Option<String> {
            let n = self.u16()? as usize;
            Some(String::from_utf8_lossy(self.take(n)?).into_owned())
        }
        /// Skips one value; collects Name/Lore under "display" on the way.
        fn value(&mut self, tag: u8, path: &str, out: &mut (Option<String>, Vec<String>), depth: u8) -> Option<()> {
            if depth > 16 { return None; }
            match tag {
                1 => { self.take(1)?; }
                2 => { self.take(2)?; }
                3 | 5 => { self.take(4)?; }
                4 | 6 => { self.take(8)?; }
                7 => { let n = self.i32()?.max(0) as usize; self.take(n)?; }
                8 => {
                    let s = self.str()?;
                    if path == "display/Name" { out.0 = Some(strip_colors(&s)); }
                    if path == "display/Lore" { out.1.push(strip_colors(&s)); }
                }
                9 => {
                    let et = self.u8()?;
                    let n = self.i32()?.max(0);
                    for _ in 0..n { self.value(et, path, out, depth + 1)?; }
                }
                10 => loop {
                    let t = self.u8()?;
                    if t == 0 { break; }
                    let key = self.str()?;
                    let p = if path.is_empty() { key } else { format!("{path}/{key}") };
                    self.value(t, &p, out, depth + 1)?;
                },
                11 => { let n = self.i32()?.max(0) as usize; self.take(n * 4)?; }
                12 => { let n = self.i32()?.max(0) as usize; self.take(n * 8)?; }
                _ => return None,
            }
            Some(())
        }
    }
    let mut out = (None, Vec::new());
    let mut r = R(buf, 0);
    let ok = (|| {
        if r.u16()? != 0xFFFF { return None; } // marker: NBT follows
        r.u8()?; // NBT version
        let t = r.u8()?;
        if t != 10 { return None; }
        r.str()?; // root name (empty)
        r.value(10, "", &mut out, 0)
    })();
    let _ = ok;
    (out.0, out.1)
}

/// Reads a Bedrock form: (title, text, buttons, is yes/no dialog). Input forms -> None.
fn parse_form(json: &str) -> Option<(String, String, Vec<String>, bool)> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let s = |k: &str| strip_colors(v[k].as_str().unwrap_or_default());
    match v["type"].as_str()? {
        "form" => {
            let buttons = v["buttons"]
                .as_array()
                .map(|a| a.iter().map(|b| strip_colors(b["text"].as_str().unwrap_or("?"))).collect())
                .unwrap_or_default();
            Some((s("title"), s("content"), buttons, false))
        }
        "modal" => Some((s("title"), s("content"), vec![s("button1"), s("button2")], true)),
        _ => None,
    }
}

fn form_answer(form_id: u32, json: &str) -> P {
    P::ModalFormResponsePacket(Box::new(bedrock::protocol::v662::packets::ModalFormResponsePacket {
        form_id,
        json_response: Some(json.to_string()),
        form_cancel_reason: None,
    }))
}

fn form_close(form_id: u32) -> P {
    P::ModalFormResponsePacket(Box::new(bedrock::protocol::v662::packets::ModalFormResponsePacket {
        form_id,
        json_response: None,
        form_cancel_reason: Some(bedrock::protocol::v662::enums::ModalFormCancelReason::UserClosed),
    }))
}

fn slot_info(c: ContainerEnumName, slot: i8, raw_id: i32) -> bedrock::protocol::v2168::types::ItemStackRequestSlotInfo<P> {
    bedrock::protocol::v2168::types::ItemStackRequestSlotInfo {
        container_name: bedrock::protocol::v729::types::FullContainerName { container: c, dynamic_id: None },
        slot,
        raw_id,
    }
}

fn stack_request(id: i32, action: ItemStackRequestActionType<P>) -> P {
    use bedrock::protocol::v662::packets::RequestsEntry;
    P::ItemStackRequestPacket(Box::new(bedrock::protocol::v662::packets::ItemStackRequestPacket {
        requests: vec![RequestsEntry {
            client_request_id: id,
            actions: vec![action],
            strings_to_filter: Vec::new(),
            strings_to_filter_origin: bedrock::protocol::v662::enums::TextProcessingEventOrigin::Unknown,
        }],
    }))
}
