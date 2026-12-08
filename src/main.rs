#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bedrock;
mod bedrock_move;
mod world;
mod bedrock_login;
mod headless;
mod java;
mod login;
mod panel;
mod perf;
mod state;
mod ui;

fn main() -> eframe::Result<()> {
    // runtime for the Bedrock bots in the background
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Tokio-Laufzeit");

    // load saved bots
    {
        let mut g = state::global().lock().unwrap();
        for cfg in state::load_configs() {
            g.bots.push(state::BotInfo::new(cfg));
        }
        g.servers = state::load_servers();
    }

    let options = eframe::NativeOptions {
        // OpenGL instead of wgpu: also runs on the Raspberry Pi 5 GPU
        renderer: eframe::Renderer::Glow,
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Bot Central")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([800.0, 500.0])
            .with_icon(window_icon()),
        ..Default::default()
    };

    let handle = rt.handle().clone();

    let args: Vec<String> = std::env::args().collect();
    // no window at all: bots run in the background, controlled by text commands
    if let Some(i) = args.iter().position(|a| a == "--headless") {
        headless::run(&handle, &args[i + 1..]);
        return Ok(());
    }

    // headless test mode: --test <bot name> [seconds] [host] [port]
    if let Some(i) = args.iter().position(|a| a == "--test") {
        state::TEST_MODE.store(true, std::sync::atomic::Ordering::Relaxed);
        let bot = args.get(i + 1).cloned().unwrap_or_default();
        let secs: u64 = args.get(i + 2).and_then(|s| s.parse().ok()).unwrap_or(60);
        login::restore_all(&handle);
        let cfg = state::global().lock().unwrap().bots.iter().find(|b| b.config.name == bot).map(|b| b.config.clone());
        let cfg = cfg.map(|mut c| {
            if let Some(h) = args.get(i + 3) {
                c.host = h.clone();
                c.port = args.get(i + 4).and_then(|p| p.parse().ok()).unwrap_or(c.port);
            }
            c
        });
        let Some(cfg) = cfg else {
            println!("Bot {bot} not found");
            return Ok(());
        };
        let acc = cfg.account.clone().unwrap_or_default();
        let mut sess = None;
        for _ in 0..60 {
            sess = login::bedrock_session(&acc);
            if sess.is_some() { break; }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        println!("Session ready: {}", sess.is_some());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        bedrock::spawn(&handle, cfg.name.clone(), cfg.host.clone(), cfg.port, sess, rx);
        for s in 1..=secs {
            std::thread::sleep(std::time::Duration::from_secs(1));
            let p = state::global().lock().unwrap().bots.iter().find(|b| b.config.name == bot).and_then(|b| b.position);
            println!("t={s} pos={p:?}");
            if s == 14 && std::env::var("BOT_CENTRAL_TEST_WALK").is_ok() && let Some(p) = p {
                let dz = std::env::var("BOT_CENTRAL_TEST_WALK").ok().as_deref() == Some("z");
                let _ = tx.send(if dz { state::Cmd::Goto(p.0, p.1, p.2 + 4.0) } else { state::Cmd::Goto(p.0 + 4.0, p.1, p.2) });
            }
            // leader: walk back and forth; follower: follow the named player
            if std::env::var("BOT_CENTRAL_TEST_LEADER").is_ok() && s >= 10 && s % 6 == 4 && let Some(p) = p {
                let dir = if (s / 6) % 2 == 0 { 5.0 } else { -5.0 };
                let _ = tx.send(state::Cmd::Goto(p.0 + dir, p.1, p.2));
            }
            if s == 8 && let Ok(t) = std::env::var("BOT_CENTRAL_TEST_FOLLOW") {
                let _ = tx.send(state::Cmd::Follow(t));
            }
        }
        let _ = tx.send(state::Cmd::Disconnect);
        std::thread::sleep(std::time::Duration::from_secs(2));
        return Ok(());
    }
    // sign saved accounts in again in the background
    login::restore_all(&handle);
    eframe::run_native(
        "Bot Central",
        options,
        Box::new(move |cc| Ok(Box::new(ui::App::new(cc, handle)))),
    )
}

/// The app icon for the window and the taskbar.
fn window_icon() -> std::sync::Arc<eframe::egui::IconData> {
    let (rgba, width, height) = ui::decode_png(include_bytes!("../assets/icons/app.png")).unwrap_or_default();
    std::sync::Arc::new(eframe::egui::IconData { rgba, width, height })
}
