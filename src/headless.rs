//! Headless mode: no window, bots run in the background and are controlled with
//! short text commands. Uses far less memory than the window (no graphics at all).
//!
//!   bot-central --headless              start all signed-in bots that have a server
//!   bot-central --headless BotA BotB    start only these bots

use crate::state::{self, Cmd, Status};
use std::io::BufRead;

const HELP: &str = "\
Commands:
  list                         show all bots
  start <bot>                  start a bot
  stop <bot>                   disconnect a bot
  chat <bot> <text>            write in chat (text starting with / is a command)
  cmd <bot> <command>          run a server command
  goto <bot> <x> <y> <z>       walk to a position
  follow <bot> <player>        follow a player
  halt <bot>                   stop walking/following
  quit                         disconnect everything and exit
Bot names are not case sensitive.";

pub fn run(rt: &tokio::runtime::Handle, only: &[String]) {
    attach_console();
    state::CONSOLE_LOG.store(true, std::sync::atomic::Ordering::Relaxed);
    println!("Bot Central – headless mode (type `help`)");
    crate::login::restore_all(rt);

    // wait (max 20 s) for saved accounts, then start the chosen bots
    let wanted: Vec<String> = {
        let g = state::global().lock().unwrap();
        g.bots
            .iter()
            .filter(|b| !b.config.host.is_empty())
            .filter(|b| only.is_empty() || only.iter().any(|o| o.eq_ignore_ascii_case(&b.config.name)))
            .map(|b| b.config.name.clone())
            .collect()
    };
    for _ in 0..40 {
        let ready = wanted.iter().all(|n| account_ready(n));
        if ready {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    for n in &wanted {
        crate::ui::start_bot(rt, n);
    }
    if wanted.is_empty() {
        println!("No bot to start. Use `list` and `start <bot>`.");
    }

    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let mut parts = line.trim().splitn(3, ' ');
        let what = parts.next().unwrap_or("").to_lowercase();
        let bot = parts.next().map(find_bot);
        let rest = parts.next().unwrap_or("").trim().to_string();
        match (what.as_str(), bot) {
            ("" , _) => {}
            ("help", _) => println!("{HELP}"),
            ("list", _) => list(),
            ("quit" | "exit", _) => break,
            (_, Some(None)) => println!("No such bot. Use `list`."),
            ("start", Some(Some(b))) => crate::ui::start_bot(rt, &b),
            ("stop", Some(Some(b))) => send(&b, Cmd::Disconnect),
            ("halt", Some(Some(b))) => send(&b, Cmd::Stop),
            ("chat", Some(Some(b))) => send(&b, Cmd::Chat(rest)),
            ("cmd", Some(Some(b))) => send(&b, Cmd::Command(rest)),
            ("follow", Some(Some(b))) => send(&b, Cmd::Follow(rest)),
            ("goto", Some(Some(b))) => {
                let v: Vec<f64> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if let [x, y, z] = v[..] {
                    send(&b, Cmd::Goto(x, y, z));
                } else {
                    println!("Usage: goto <bot> <x> <y> <z>");
                }
            }
            _ => println!("Unknown command. Type `help`."),
        }
    }

    // disconnect everything cleanly
    for b in state::global().lock().unwrap().bots.iter() {
        if let Some(tx) = &b.tx {
            let _ = tx.send(Cmd::Disconnect);
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(800));
}

fn account_ready(name: &str) -> bool {
    let g = state::global().lock().unwrap();
    let Some(b) = g.bots.iter().find(|b| b.config.name == name) else { return true };
    match (&b.config.account, b.config.edition) {
        (None, _) => true,
        (Some(a), state::Edition::Java) => crate::login::java_account(a).is_some(),
        (Some(a), state::Edition::Bedrock) => crate::login::bedrock_session(a).is_some(),
    }
}

fn find_bot(name: &str) -> Option<String> {
    let g = state::global().lock().unwrap();
    g.bots.iter().find(|b| b.config.name.eq_ignore_ascii_case(name)).map(|b| b.config.name.clone())
}

fn send(name: &str, cmd: Cmd) {
    let g = state::global().lock().unwrap();
    match g.bots.iter().find(|b| b.config.name == name).and_then(|b| b.tx.as_ref()) {
        Some(tx) => {
            let _ = tx.send(cmd);
        }
        None => println!("{name} is not running. Use `start {name}`."),
    }
}

fn list() {
    let g = state::global().lock().unwrap();
    for b in &g.bots {
        let st = match b.status {
            Status::Online => "online",
            Status::Connecting => "connecting",
            Status::Offline => "offline",
            Status::Error => "error",
        };
        let pos = b.position.map(|p| format!("  at {:.0} {:.0} {:.0}", p.0, p.1, p.2)).unwrap_or_default();
        println!("  {:<20} {:<8} {:<11} {}:{}{}", b.config.name, b.config.edition.label(), st, b.config.host, b.config.port, pos);
    }
}

/// The Windows release build has no console of its own: use the terminal it was started
/// from, or open a new console window.
#[cfg(windows)]
fn attach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
        fn AllocConsole() -> i32;
    }
    unsafe {
        if AttachConsole(u32::MAX) == 0 {
            AllocConsole();
        }
    }
}

#[cfg(not(windows))]
fn attach_console() {}
