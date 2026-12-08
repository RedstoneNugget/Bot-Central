//! Bedrock bots via bedrock-rs (RakNet or NetherNet, online or offline login).
//!
//! The bot speaks two Bedrock versions and picks the one the server
//! speaks (from its ping answer). If the server does not answer the ping, the
//! current release version (protocol 2225) is used.
//!
//! Movement: the bot walks by itself (PlayerAuthInput), no /tp needed.

use crate::state::Cmd;
use tokio::sync::mpsc::UnboundedReceiver;

#[allow(dead_code)]
mod v2259 {
    type P = bedrock::protocol::V2259;
    use bedrock::protocol::v2225::packets::PlayerListEntry as PlayerListEntryV;
    use bedrock::protocol::v2259::enums::TextPacketType;
    use bedrock::protocol::v2259::enums::{InputMode, PlayerAuthInputData as InputData};
    use bedrock::protocol::v2259::enums::{ContainerEnumName, ItemStackRequestActionType};
    include!("bedrock_core.rs");
}

#[allow(dead_code)]
mod v2225 {
    type P = bedrock::protocol::V2225;
    use bedrock::protocol::v2225::packets::PlayerListEntry as PlayerListEntryV;
    use bedrock::protocol::v924::enums::TextPacketType;
    use bedrock::protocol::v662::enums::InputMode;
    use bedrock::protocol::v2168::enums::PlayerAuthInputData as InputData;
    use bedrock::protocol::v2225::enums::{ContainerEnumName, ItemStackRequestActionType};
    include!("bedrock_core.rs");
}

/// Version used for the Microsoft login (Minecraft session).
pub fn version() -> (String, i32) {
    v2225::version()
}

/// Starts a Bedrock bot; picks the protocol version that matches the server.
pub fn spawn(
    rt: &tokio::runtime::Handle,
    name: String,
    host: String,
    port: u16,
    session: Option<crate::bedrock_login::Session>,
    rx: UnboundedReceiver<Cmd>,
) {
    let h = rt.clone();
    rt.spawn(async move {
        let server_proto = match v2225::resolve(&host, port) {
            Ok(addr) => v2225::ping(addr).await.and_then(|motd| {
                motd.split(';').nth(2).and_then(|p| p.parse::<i32>().ok())
            }),
            Err(_) => None,
        };
        if server_proto == Some(v2259::version().1) {
            v2259::spawn(&h, name, host, port, session, rx);
        } else {
            v2225::spawn(&h, name, host, port, session, rx);
        }
    });
}
