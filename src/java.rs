//! Java bots via azalea (Microsoft or offline login).

use crate::state::{self, Cmd, Status};
use azalea::pathfinder::goals::RadiusGoal;
use azalea::prelude::*;
use azalea::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc::UnboundedReceiver;

/// Command receivers per bot name, so the azalea handler can find them.
static RECEIVERS: OnceLock<Mutex<HashMap<String, UnboundedReceiver<Cmd>>>> = OnceLock::new();

fn receivers() -> &'static Mutex<HashMap<String, UnboundedReceiver<Cmd>>> {
    RECEIVERS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Component, Default)]
pub struct BotState {
    follow: Arc<Mutex<Option<String>>>,
    ticks: Arc<Mutex<u64>>,
    /// remaining ticks of walking forward after the first spawn
    intro: Arc<Mutex<Option<u32>>>,
    /// fingerprint of the last window shown in the UI (to send only changes)
    window: Arc<Mutex<Option<u64>>>,
}

/// Starts a Java bot in its own thread with its own runtime.
pub fn spawn(name: String, host: String, port: u16, account: Option<Account>, rx: UnboundedReceiver<Cmd>) {
    std::thread::Builder::new()
        .name(format!("java-{name}"))
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    state::log(&name, format!("Runtime error: {e}"));
                    state::set_status(&name, Status::Error);
                    return;
                }
            };
            state::set_status(&name, Status::Connecting);
            let account = match account {
                Some(a) => {
                    state::log(&name, format!("Connecting to {host}:{port} (Java) as {}", a.username()));
                    a
                }
                None => {
                    state::log(&name, format!("Connecting to {host}:{port} (Java, offline)"));
                    Account::offline(&name)
                }
            };
            // commands are routed by the bot's in-game name
            BOT_NAMES
                .get_or_init(|| Mutex::new(HashMap::new()))
                .lock()
                .unwrap()
                .insert(account.username().to_string(), name.clone());
            receivers().lock().unwrap().insert(name.clone(), rx);
            let addr = format!("{host}:{port}");
            rt.block_on(async {
                ClientBuilder::new()
                    .set_handler(handle)
                    .start(account, addr.as_str())
                    .await;
            });
            state::set_status(&name, Status::Offline);
            state::log(&name, "Bot stopped");
        })
        .expect("start thread");
}

/// In-game name -> name in the bot list (they differ with account login).
static BOT_NAMES: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

async fn handle(bot: Client, event: Event, st: BotState) -> eyre::Result<()> {
    let game_name = bot.username();
    let name = BOT_NAMES
        .get()
        .and_then(|m| m.lock().unwrap().get(&game_name).cloned())
        .unwrap_or(game_name);
    match event {
        Event::Spawn => {
            state::set_status(&name, Status::Online);
            state::log(&name, "Spawned in the world");
            let mut i = st.intro.lock().unwrap();
            if i.is_none() {
                *i = Some(63); // wait 2 s, then about 5 blocks
            }
        }
        Event::Chat(m) => {
            state::log(&name, format!("Chat: {}", m.message().to_string()));
        }
        Event::Disconnect(reason) => {
            state::set_status(&name, Status::Offline);
            let text = reason.map(|r| r.to_string()).unwrap_or_default();
            state::log(&name, format!("Disconnected {text}"));
        }
        Event::Tick => {
            let tick = {
                let mut t = st.ticks.lock().unwrap();
                *t += 1;
                *t
            };
            if tick % 10 == 0 {
                if let Ok(p) = bot.position() {
                    state::set_position(&name, (p.x, p.y, p.z));
                }
            }

            {
                let mut i = st.intro.lock().unwrap();
                if let Some(n) = *i
                    && n > 0
                {
                    if n == 23 {
                        bot.walk(azalea::WalkDirection::Forward);
                    } else if n == 1 {
                        bot.walk(azalea::WalkDirection::None);
                    }
                    *i = Some(n - 1);
                }
            }

            if tick % 5 == 0 {
                sync_window(&bot, &name, &st);
            }

            // fetch new commands
            let cmds: Vec<Cmd> = {
                let mut map = receivers().lock().unwrap();
                let mut out = Vec::new();
                if let Some(rx) = map.get_mut(&name) {
                    while let Ok(c) = rx.try_recv() {
                        out.push(c);
                    }
                }
                out
            };
            for c in cmds {
                run(&bot, &name, &st, c);
            }

            // follow player: refresh the goal every second
            let target = st.follow.lock().unwrap().clone();
            if let Some(player) = target
                && tick % 20 == 0
            {
                match player_pos(&bot, &player) {
                    Some(pos) => bot.start_goto(RadiusGoal::new(pos, 2.0)),
                    None => {}
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn player_pos(bot: &Client, player: &str) -> Option<Vec3> {
    let uuid = bot.player_uuid_by_username(player).ok().flatten()?;
    let entity = bot.entity_by_uuid(uuid)?;
    entity.position().ok()
}

fn run(bot: &Client, name: &str, st: &BotState, cmd: Cmd) {
    state::log(name, format!("Command: {cmd:?}"));
    match cmd {
        Cmd::Chat(text) => bot.chat(text),
        Cmd::Command(c) => {
            let c = c.trim_start_matches('/');
            bot.chat(format!("/{c}"));
        }
        Cmd::Goto(x, y, z) => {
            *st.follow.lock().unwrap() = None;
            bot.start_goto(RadiusGoal::new(Vec3::new(x, y, z), 1.0));
        }
        Cmd::Follow(p) => {
            *st.follow.lock().unwrap() = Some(p);
        }
        Cmd::Stop => {
            *st.follow.lock().unwrap() = None;
            bot.stop_pathfinding();
        }
        Cmd::Disconnect => {
            *st.follow.lock().unwrap() = None;
            bot.disconnect();
        }
        Cmd::ClickSlot(i) => match bot.get_inventory() {
            Ok(inv) if inv.id() != 0 => inv.left_click(i),
            _ => state::log(name, "No window is open"),
        },
        Cmd::CloseWindow => {
            if let Ok(inv) = bot.get_inventory()
                && inv.id() != 0
            {
                inv.close();
            }
            state::set_window(name, None);
        }
        Cmd::FormButton(_) => {}
    }
}

/// Shows the open container (chest menu) in the UI, like the Bedrock bots do.
fn sync_window(bot: &Client, name: &str, st: &BotState) {
    use std::hash::{Hash, Hasher};
    let Ok(inv) = bot.get_inventory() else { return };
    let mut last = st.window.lock().unwrap();
    if inv.id() == 0 {
        if last.take().is_some() {
            state::set_window(name, None);
        }
        return;
    }
    let Some(items) = inv.contents() else { return };
    let title = inv.title().map(|t| t.to_string()).unwrap_or_else(|| "Chest".into());
    let slots: Vec<Option<state::SlotView>> = items
        .iter()
        .map(|it| {
            let data = it.as_present()?;
            let custom = it
                .get_component::<azalea::registry::item::components::CustomName>()
                .map(|c| c.name.to_string())
                .or_else(|| it.get_component::<azalea::registry::item::components::ItemName>().map(|c| c.name.to_string()));
            let name = custom.unwrap_or_else(|| {
                let k = format!("{}", data.kind);
                let k = k.rsplit(':').next().unwrap_or(&k).replace('_', " ");
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            });
            let lore = it
                .get_component::<azalea::registry::item::components::Lore>()
                .map(|l| l.lines.iter().map(|x| x.to_string()).collect())
                .unwrap_or_default();
            Some(state::SlotView { name, count: data.count.max(0) as u16, lore })
        })
        .collect();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    title.hash(&mut h);
    for s in &slots {
        if let Some(s) = s {
            s.name.hash(&mut h);
            s.count.hash(&mut h);
        } else {
            0u8.hash(&mut h);
        }
    }
    let fp = h.finish();
    if *last != Some(fp) {
        *last = Some(fp);
        state::set_window(name, Some(state::Window::Chest { title, slots }));
    }
}
