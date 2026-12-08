//! Shared state between the UI and the bot threads.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edition {
    Java,
    Bedrock,
}

impl Edition {
    pub fn label(self) -> &'static str {
        match self {
            Edition::Java => "JAVA",
            Edition::Bedrock => "BEDROCK",
        }
    }
    pub fn default_port(self) -> u16 {
        match self {
            Edition::Java => 25565,
            Edition::Bedrock => 19132,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Offline,
    Connecting,
    Online,
    Error,
}

/// Commands a bot can receive.
#[derive(Clone, Debug)]
pub enum Cmd {
    Chat(String),
    Command(String),
    Goto(f64, f64, f64),
    Follow(String),
    Stop,
    Disconnect,
    /// click a slot in the open chest window
    ClickSlot(usize),
    /// press a form button (None = close the form)
    FormButton(Option<usize>),
    /// close the open window
    CloseWindow,
}

/// One slot in a chest window.
#[derive(Clone, Debug)]
pub struct SlotView {
    pub name: String,
    pub count: u16,
    pub lore: Vec<String>,
}

/// A window the server opened for the bot.
#[derive(Clone, Debug)]
pub enum Window {
    Chest { title: String, slots: Vec<Option<SlotView>> },
    Form { title: String, text: String, buttons: Vec<String> },
}

/// Saved bot settings (bots.json).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BotConfig {
    pub name: String,
    pub edition: Edition,
    pub host: String,
    pub port: u16,
    /// Connect with the signed-in Microsoft account instead of offline.
    #[serde(default)]
    pub use_account: bool,
    /// Name of the Microsoft account this bot plays with.
    #[serde(default)]
    pub account: Option<String>,
}

pub struct BotInfo {
    pub config: BotConfig,
    pub status: Status,
    pub position: Option<(f64, f64, f64)>,
    pub log: VecDeque<String>,
    pub tx: Option<UnboundedSender<Cmd>>,
    pub window: Option<Window>,
}

impl BotInfo {
    pub fn new(config: BotConfig) -> Self {
        Self {
            config,
            status: Status::Offline,
            position: None,
            log: VecDeque::new(),
            tx: None,
            window: None,
        }
    }
}

/// Saved server (servers.json), per edition.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ServerEntry {
    pub name: String,
    pub edition: Edition,
    pub host: String,
    pub port: u16,
}

#[derive(Default)]
pub struct Shared {
    pub bots: Vec<BotInfo>,
    pub servers: Vec<ServerEntry>,
}

pub type SharedState = Arc<Mutex<Shared>>;

static GLOBAL: OnceLock<SharedState> = OnceLock::new();

pub fn global() -> &'static SharedState {
    GLOBAL.get_or_init(|| Arc::new(Mutex::new(Shared::default())))
}

fn now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let s = secs % 86400;
    format!("{:02}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
}

/// Writes one line to a bot's log (max. 500 lines).
/// Test mode (console): also print log lines.
pub static TEST_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Headless mode: print log lines to the console.
pub static CONSOLE_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn log(name: &str, msg: impl Into<String>) {
    // server text may contain control characters (e.g. terminal escapes): drop them
    let msg: String = msg.into().chars().filter(|c| !c.is_control()).collect();
    if TEST_MODE.load(std::sync::atomic::Ordering::Relaxed) || CONSOLE_LOG.load(std::sync::atomic::Ordering::Relaxed) {
        println!("[{name}] {msg}");
    }
    let mut g = global().lock().unwrap();
    if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
        b.log.push_back(format!("[{} UTC] {}", now(), msg));
        while b.log.len() > 500 {
            b.log.pop_front();
        }
    }
}

pub fn set_status(name: &str, status: Status) {
    let mut g = global().lock().unwrap();
    if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
        b.status = status;
        if status != Status::Online {
            b.position = None;
        }
    }
}

pub fn set_position(name: &str, pos: (f64, f64, f64)) {
    let mut g = global().lock().unwrap();
    if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
        b.position = Some(pos);
    }
}

const CONFIG_FILE: &str = "bots.json";
const SERVER_FILE: &str = "servers.json";

pub fn file_path(name: &str) -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| name.into())
}

fn config_path() -> std::path::PathBuf {
    file_path(CONFIG_FILE)
}

pub fn load_servers() -> Vec<ServerEntry> {
    std::fs::read_to_string(file_path(SERVER_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_servers() {
    let g = global().lock().unwrap();
    if let Ok(s) = serde_json::to_string_pretty(&g.servers) {
        let _ = std::fs::write(file_path(SERVER_FILE), s);
    }
}

pub fn load_configs() -> Vec<BotConfig> {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_configs() {
    let g = global().lock().unwrap();
    let list: Vec<&BotConfig> = g.bots.iter().map(|b| &b.config).collect();
    if let Ok(s) = serde_json::to_string_pretty(&list) {
        let _ = std::fs::write(config_path(), s);
    }
}

pub fn set_window(name: &str, w: Option<Window>) {
    let mut g = global().lock().unwrap();
    if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
        b.window = w;
    }
}
