//! UI: header with performance + sign-in buttons, bots & servers on the left,
//! controls for the selected bot on the right.

use crate::login::LoginState;
use crate::state::{self, BotConfig, BotInfo, Cmd, Edition, ServerEntry, Status};
use eframe::egui::{
    self, Align, Color32, CornerRadius, FontId, Frame, Layout, Margin, RichText, Stroke, Vec2,
};

// ---------- colors ----------
const BG: Color32 = Color32::TRANSPARENT;
const SIDEBAR: Color32 = Color32::TRANSPARENT;
const HEADER: Color32 = Color32::TRANSPARENT;
const CARD: Color32 = Color32::from_rgb(46, 48, 51);
const CARD_HI: Color32 = Color32::from_rgb(64, 66, 70);
const FIELD: Color32 = Color32::from_rgb(22, 24, 26);
const BORDER: Color32 = Color32::from_rgb(30, 32, 34);
const TEXT: Color32 = crate::panel::INK;
const MUTED: Color32 = crate::panel::INK_DIM;
const FAINT: Color32 = Color32::from_rgb(178, 182, 186);
const ACCENT: Color32 = crate::panel::LED_AMBER;
const JAVA: Color32 = crate::panel::LED_CYAN;
const BEDROCK: Color32 = crate::panel::LED_AMBER;
const GREEN: Color32 = crate::panel::LED_GREEN;
const YELLOW: Color32 = crate::panel::LED_AMBER;
const RED: Color32 = crate::panel::LED_RED;

fn edition_color(e: Edition) -> Color32 {
    match e {
        Edition::Java => JAVA,
        Edition::Bedrock => BEDROCK,
    }
}

fn edition_icon(e: Edition) -> &'static str {
    match e {
        Edition::Java => "J",
        Edition::Bedrock => "B",
    }
}

fn status_color(s: Status) -> Color32 {
    match s {
        Status::Online => GREEN,
        Status::Connecting => YELLOW,
        Status::Offline => FAINT,
        Status::Error => RED,
    }
}

fn status_text(s: Status) -> &'static str {
    match s {
        Status::Online => "Online",
        Status::Connecting => "Connecting …",
        Status::Offline => "Offline",
        Status::Error => "Error",
    }
}

pub struct App {
    rt: tokio::runtime::Handle,
    selected: Option<String>,
    // form "Offline bot"
    show_add: bool,
    new_name: String,
    new_edition: Edition,
    new_host: String,
    new_port: String,
    // command fields
    chat: String,
    command: String,
    gx: String,
    gy: String,
    gz: String,
    follow: String,
    // server of the selected bot
    edit_for: Option<String>,
    edit_host: String,
    edit_port: String,
    // form "New server"
    srv_show_add: bool,
    srv_name: String,
    srv_edition: Edition,
    srv_host: String,
    srv_port: String,
    // sign-in with a token
    show_token: bool,
    token: String,
    perf: crate::perf::Perf,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: tokio::runtime::Handle) -> Self {
        style(&cc.egui_ctx);
        let first = state::global().lock().unwrap().bots.first().map(|b| b.config.name.clone());
        Self {
            rt,
            selected: first,
            show_add: false,
            new_name: String::new(),
            new_edition: Edition::Java,
            new_host: String::new(),
            new_port: "25565".into(),
            chat: String::new(),
            command: String::new(),
            gx: String::new(),
            gy: String::new(),
            gz: String::new(),
            follow: String::new(),
            edit_for: None,
            edit_host: String::new(),
            edit_port: String::new(),
            srv_show_add: false,
            show_token: false,
            token: String::new(),
            srv_name: String::new(),
            srv_edition: Edition::Java,
            srv_host: String::new(),
            srv_port: "25565".into(),
            perf: crate::perf::Perf::new(),
        }
    }

    // ---------- bot actions ----------

    fn start_bot(&self, name: &str) {
        start_bot(&self.rt, name);
    }
}

/// Starts a bot by name (used by the window and by the headless mode).
pub fn start_bot(rt: &tokio::runtime::Handle, name: &str) {
    {
        let cfg = {
            let g = state::global().lock().unwrap();
            let Some(b) = g.bots.iter().find(|b| b.config.name == name) else { return };
            if matches!(b.status, Status::Online | Status::Connecting) {
                return;
            }
            b.config.clone()
        };
        if cfg.host.trim().is_empty() {
            state::log(&cfg.name, "Error: pick a server or enter an address first");
            return;
        }
        let (java_acc, bedrock_acc) = match (&cfg.account, cfg.use_account) {
            (Some(acc), true) => {
                let (j, b) = match cfg.edition {
                    Edition::Java => (crate::login::java_account(acc), None),
                    Edition::Bedrock => (None, crate::login::bedrock_session(acc)),
                };
                if j.is_none() && b.is_none() {
                    state::log(&cfg.name, "Error: account not signed in – click “+ Java” or “+ Bedrock” at the top");
                    return;
                }
                (j, b)
            }
            (None, true) => {
                state::log(&cfg.name, "Error: old account bot – sign in again with “+ Java” or “+ Bedrock”");
                return;
            }
            _ => (None, None),
        };
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        {
            let mut g = state::global().lock().unwrap();
            if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
                b.tx = Some(tx);
                b.status = Status::Connecting;
            }
        }
        match cfg.edition {
            Edition::Java => crate::java::spawn(cfg.name, cfg.host, cfg.port, java_acc, rx),
            Edition::Bedrock => crate::bedrock::spawn(rt, cfg.name, cfg.host, cfg.port, bedrock_acc, rx),
        }
    }
}

impl App {

    fn send(&self, name: &str, cmd: Cmd) {
        let g = state::global().lock().unwrap();
        if let Some(tx) = g.bots.iter().find(|b| b.config.name == name).and_then(|b| b.tx.as_ref()) {
            let _ = tx.send(cmd);
        }
    }

    // ---------- header ----------

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            // logo
            logo(ui, 42.0);
            ui.add_space(6.0);
            ui.vertical(|ui| {
                ui.add_space(1.0);
                crate::panel::plate(ui, "Bot Central", 17.0, TEXT);
                let (online, total) = {
                    let g = state::global().lock().unwrap();
                    (g.bots.iter().filter(|b| b.status == Status::Online).count(), g.bots.len())
                };
                ui.label(RichText::new(format!("{online} of {total} bots online")).size(11.5).color(MUTED));
            });
            ui.add_space(18.0);
            self.perf_area(ui);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                self.account_button(ui);
            });
        });
    }

    fn perf_area(&mut self, ui: &mut egui::Ui) {
        use crate::perf::mb;
        self.perf.update();
        let p = &self.perf;
        let level = |v: f32| if v >= 80.0 { RED } else if v >= 50.0 { YELLOW } else { GREEN };
        let mem_pct = if p.sys_mem_total > 0 {
            p.sys_mem_used as f32 * 100.0 / p.sys_mem_total as f32
        } else {
            0.0
        };
        let chip = |ui: &mut egui::Ui, title: &str, cpu: f32, cpu_txt: String, ram: String, ram_color: Color32| {
            Frame::new()
                .fill(CARD)
                .stroke(Stroke::new(1.0, BORDER))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(title).color(FAINT).size(10.0).strong());
                        meter(ui, cpu / 100.0, level(cpu));
                        ui.label(RichText::new(cpu_txt).color(TEXT).monospace().size(12.0));
                        ui.label(RichText::new("·").color(FAINT));
                        ui.label(RichText::new(ram).color(ram_color).monospace().size(12.0));
                    });
                })
                .response
        };
        chip(ui, "APP", p.app_cpu, format!("{:.1}%", p.app_cpu), mb(p.app_mem), TEXT)
            .on_hover_text("Only Bot Central with all its bots");
        chip(
            ui,
            "DEVICE",
            p.sys_cpu,
            format!("{:.0}%", p.sys_cpu),
            format!("{} / {}", mb(p.sys_mem_used), mb(p.sys_mem_total)),
            level(mem_pct),
        )
        .on_hover_text("The whole PC or Raspberry Pi");
    }

    fn account_button(&mut self, ui: &mut egui::Ui) {
        let st = crate::login::state();
        let busy = st.busy();
        // sign-in buttons: Bedrock, Java
        let buttons: [(&str, Color32, bool, bool, &str); 2] = [
            ("+ Bedrock", BEDROCK, false, true, "Sign in a Bedrock bot with a Microsoft account"),
            ("+ Java", JAVA, true, false, "Sign in a Java bot with a Microsoft account"),
        ];
        for (text, color, j, b, hint) in buttons {
            let kind = if color == JAVA { crate::panel::Kind::Cyan } else { crate::panel::Kind::Amber };
            let btn = crate::panel::Button::new(if busy { "…" } else { text }).kind(kind).min_size(Vec2::new(0.0, 34.0));
            if ui.add_enabled(!busy, btn).on_hover_text(hint).clicked() {
                crate::login::start(&self.rt, j, b);
            }
        }
        let tbtn = crate::panel::Button::new("Token").min_size(Vec2::new(0.0, 34.0));
        if ui
            .add_enabled(!busy, tbtn)
            .on_hover_text("Sign in with a Microsoft refresh token – no code needed")
            .clicked()
        {
            self.show_token = !self.show_token;
        }
        if self.show_token {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.token)
                    .password(true)
                    .hint_text("Paste token")
                    .desired_width(180.0),
            );
            let go = ui.add_enabled(!busy && !self.token.trim().is_empty(), crate::panel::Button::new("Sign in")).clicked()
                || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if go {
                let t = std::mem::take(&mut self.token);
                crate::login::start_with_token(&self.rt, t);
                self.show_token = false;
            }
        }
        if let LoginState::Error(err) = st {
            if ui.small_button("✕").on_hover_text("Dismiss error").clicked() {
                crate::login::reset();
            }
            ui.label(RichText::new("Sign-in failed").color(RED).size(12.0)).on_hover_text(err);
        }
    }

    // ---------- sign-in dialog ----------

    fn login_window(&mut self, ctx: &egui::Context) {
        let st = crate::login::state();
        if !st.busy() {
            return;
        }
        // dim the background
        egui::Area::new(egui::Id::unique("login-dim"))
            .order(egui::Order::Middle)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |ui| {
                let screen = ctx.content_rect();
                ui.painter().rect_filled(screen, 0.0, Color32::from_black_alpha(150));
                ui.allocate_rect(screen, egui::Sense::click());
            });
        egui::Window::new("login")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(
                Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::same(26)),
            )
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new("Sign in with Microsoft").size(19.0).strong().color(TEXT));
                ui.label(RichText::new("One code per bot.").color(MUTED));
                ui.add_space(16.0);
                match st {
                    LoginState::Waiting { uri, code, what } => {
                        ui.label(RichText::new(format!("Sign-in for {what}")).strong().color(ACCENT));
                        ui.add_space(8.0);
                        step(ui, "1", "Open this page (a private window works best):");
                        ui.horizontal(|ui| {
                            ui.add_space(30.0);
                            if ui.link(RichText::new(&uri).color(ACCENT).size(15.0)).clicked() {
                                ctx.open_url(egui::OpenUrl::new_tab(&uri));
                            }
                        });
                        ui.add_space(12.0);
                        step(ui, "2", "Enter this code:");
                        ui.horizontal(|ui| {
                            ui.add_space(30.0);
                            Frame::new()
                                .fill(FIELD)
                                .stroke(Stroke::new(1.0, BORDER))
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(16, 8))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(&code).size(28.0).strong().monospace().color(TEXT));
                                });
                            if ui.button("Copy").clicked() {
                                ctx.copy_text(code.clone());
                            }
                        });
                        ui.add_space(12.0);
                        step(ui, "3", "Sign in with the Microsoft account the bots should use.");
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Waiting for you to sign in …").color(MUTED));
                        });
                    }
                    LoginState::Finishing => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Setting up the bot …").color(MUTED));
                        });
                    }
                    _ => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(RichText::new("Contacting Microsoft …").color(MUTED));
                        });
                    }
                }
                ui.add_space(16.0);
                ui.separator();
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("🔒 You only type your password on Microsoft’s site. Only a sign-in token is stored, never your password.")
                            .size(11.5)
                            .color(FAINT),
                    );
                });
                ui.add_space(8.0);
                if ui.button("Cancel").clicked() {
                    crate::login::reset();
                }
            });
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            section(ui, "BOTS");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(ghost_button("＋ Offline bot"))
                    .on_hover_text("Bot without an account – only for servers with online-mode=false")
                    .clicked()
                {
                    self.show_add = !self.show_add;
                }
            });
        });
        ui.add_space(8.0);
        if self.show_add {
            self.add_form(ui);
            ui.add_space(8.0);
        }
        let bots_height = (ui.available_height() * 0.58).max(160.0);
        egui::ScrollArea::vertical()
            .id_salt("bots")
            .max_height(bots_height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let list: Vec<(String, Edition, Status, bool)> = state::global()
                    .lock()
                    .unwrap()
                    .bots
                    .iter()
                    .map(|b| (b.config.name.clone(), b.config.edition, b.status, b.config.account.is_some()))
                    .collect();
                if list.is_empty() && !self.show_add {
                    empty_hint(ui, "No bots yet", "Click “＋ Java” or “＋ Bedrock” at the top.");
                }
                for (name, ed, st, acc) in list {
                    let sel = self.selected.as_deref() == Some(name.as_str());
                    if bot_row(ui, &name, ed, st, acc, sel).clicked() {
                        self.selected = Some(name);
                    }
                    ui.add_space(6.0);
                }
            });
        ui.add_space(10.0);
        ui.separator();
        ui.add_space(8.0);
        egui::ScrollArea::vertical().id_salt("servers").show(ui, |ui| {
            self.server_section(ui);
        });
    }

    fn add_form(&mut self, ui: &mut egui::Ui) {
        card(ui, |ui| {
            ui.label(RichText::new("New offline bot").strong().size(14.0).color(TEXT));
            ui.label(RichText::new("No account, only for servers with online-mode=false.").size(11.5).color(MUTED));
            ui.add_space(6.0);
            edition_switch(ui, &mut self.new_edition, &mut self.new_port);
            ui.add_space(4.0);
            field(ui, "Name", &mut self.new_name);
            field(ui, "Server", &mut self.new_host);
            field(ui, "Port", &mut self.new_port);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let name = self.new_name.trim().to_string();
                let exists = state::global().lock().unwrap().bots.iter().any(|b| b.config.name == name);
                let valid = !name.is_empty() && name.len() <= 16 && !exists && self.new_port.parse::<u16>().is_ok();
                if ui.add_enabled(valid, accent_button("Add")).clicked() {
                    let cfg = BotConfig {
                        name: name.clone(),
                        edition: self.new_edition,
                        host: self.new_host.trim().to_string(),
                        port: self.new_port.parse().unwrap_or(self.new_edition.default_port()),
                        use_account: false,
                        account: None,
                    };
                    state::global().lock().unwrap().bots.push(BotInfo::new(cfg));
                    state::save_configs();
                    self.selected = Some(name);
                    self.new_name.clear();
                    self.show_add = false;
                }
                if ui.add(ghost_button("Cancel")).clicked() {
                    self.show_add = false;
                }
                if exists {
                    ui.label(RichText::new("Name already taken").color(RED).size(12.0));
                }
            });
        });
    }

    fn server_section(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            section(ui, "SERVERS");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(ghost_button("＋ Server")).clicked() {
                    self.srv_show_add = !self.srv_show_add;
                }
            });
        });
        ui.add_space(8.0);
        if self.srv_show_add {
            card(ui, |ui| {
                ui.label(RichText::new("Save server").strong().size(14.0).color(TEXT));
                ui.add_space(6.0);
                edition_switch(ui, &mut self.srv_edition, &mut self.srv_port);
                ui.add_space(4.0);
                field(ui, "Name", &mut self.srv_name);
                field(ui, "Address", &mut self.srv_host);
                field(ui, "Port", &mut self.srv_port);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let name = self.srv_name.trim().to_string();
                    let exists = state::global()
                        .lock()
                        .unwrap()
                        .servers
                        .iter()
                        .any(|s| s.name == name && s.edition == self.srv_edition);
                    let ok = !name.is_empty()
                        && !exists
                        && !self.srv_host.trim().is_empty()
                        && self.srv_port.trim().parse::<u16>().is_ok();
                    if ui.add_enabled(ok, accent_button("Save")).clicked() {
                        state::global().lock().unwrap().servers.push(ServerEntry {
                            name,
                            edition: self.srv_edition,
                            host: self.srv_host.trim().to_string(),
                            port: self.srv_port.trim().parse().unwrap_or(self.srv_edition.default_port()),
                        });
                        state::save_servers();
                        self.srv_name.clear();
                        self.srv_host.clear();
                        self.srv_show_add = false;
                    }
                    if ui.add(ghost_button("Cancel")).clicked() {
                        self.srv_show_add = false;
                    }
                    if exists {
                        ui.label(RichText::new("Name already taken").color(RED).size(12.0));
                    }
                });
            });
            ui.add_space(8.0);
        }
        let servers = state::global().lock().unwrap().servers.clone();
        if servers.is_empty() && !self.srv_show_add {
            empty_hint(ui, "No saved servers", "“＋ Server” – Java usually uses port 25565, Bedrock 19132.");
        }
        let mut remove: Option<(String, Edition)> = None;
        for e in [Edition::Java, Edition::Bedrock] {
            for s in servers.iter().filter(|s| s.edition == e) {
                let r = Frame::new()
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(10, 7))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            icon_tile(ui, edition_icon(e), edition_color(e), 26.0);
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&s.name).strong().color(TEXT));
                                ui.label(RichText::new(format!("{}:{}", s.host, s.port)).size(11.5).color(MUTED).monospace());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(egui::Button::new(RichText::new("🗑").color(FAINT)).frame(false))
                                    .on_hover_text("Remove server from the list")
                                    .clicked()
                                {
                                    remove = Some((s.name.clone(), e));
                                }
                            });
                        });
                    });
                r.response.on_hover_text(format!("{}-Server", e.label()));
                ui.add_space(5.0);
            }
        }
        if let Some((name, e)) = remove {
            state::global().lock().unwrap().servers.retain(|s| !(s.name == name && s.edition == e));
            state::save_servers();
        }
    }

    // ---------- detail view ----------

    fn detail(&mut self, ui: &mut egui::Ui, cfg: &BotConfig, st: Status, pos: Option<(f64, f64, f64)>, log: &[String]) {
        let name = cfg.name.clone();
        let online = st == Status::Online;
        let busy = matches!(st, Status::Online | Status::Connecting);
        let ecol = edition_color(cfg.edition);

        // --- header card
        crate::panel::metal(ui, 20, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    icon_tile(ui, edition_icon(cfg.edition), ecol, 48.0);
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&name).size(24.0).strong().color(TEXT));
                            pill(ui, cfg.edition.label(), ecol);
                        });
                        ui.horizontal(|ui| {
                            status_pill(ui, st);
                            if !cfg.host.is_empty() {
                                ui.label(RichText::new(format!("{}:{}", cfg.host, cfg.port)).color(MUTED).monospace());
                            }
                            if let Some((x, y, z)) = pos {
                                ui.label(RichText::new(format!("{x:.0}, {y:.0}, {z:.0}")).color(MUTED));
                            }
                        });
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(danger_button("Delete")).on_hover_text("Remove bot (and its saved sign-in)").clicked() {
                            self.send(&name, Cmd::Disconnect);
                            if let Some(acc) = &cfg.account {
                                crate::login::forget_account(cfg.edition, acc);
                            }
                            state::global().lock().unwrap().bots.retain(|b| b.config.name != name);
                            state::save_configs();
                            self.selected = None;
                        }
                        if busy {
                            if ui.add(ghost_button("Disconnect")).clicked() {
                                self.send(&name, Cmd::Disconnect);
                            }
                        } else if ui.add(big_button("Start", GREEN)).clicked() {
                            self.start_bot(&name);
                        }
                    });
                });
            });
        ui.add_space(12.0);

        // --- account & server
        if self.edit_for.as_deref() != Some(name.as_str()) {
            self.edit_for = Some(name.clone());
            self.edit_host = cfg.host.clone();
            self.edit_port = cfg.port.to_string();
        }
        card(ui, |ui| {
            egui::Grid::new(("info", name.as_str()))
                .num_columns(2)
                .spacing([16.0, 10.0])
                .show(ui, |ui| {
                    section(ui, "ACCOUNT");
                    ui.horizontal(|ui| match &cfg.account {
                        Some(acc) => {
                            ui.label(RichText::new(acc).strong().color(TEXT));
                            if crate::login::logged_in(cfg.edition, acc) {
                                pill(ui, "signed in", GREEN);
                            } else {
                                pill(ui, "not signed in", RED);
                                if ui
                                    .add_enabled(!crate::login::state().busy(), accent_button("Sign in again"))
                                    .on_hover_text("Sign in with this bot’s Microsoft account")
                                    .clicked()
                                {
                                    let j = cfg.edition == Edition::Java;
                                    crate::login::start(&self.rt, j, !j);
                                }
                            }
                        }
                        None => {
                            ui.label(RichText::new("no account (offline)").color(MUTED));
                        }
                    });
                    ui.end_row();

                    section(ui, "SERVER");
                    let servers: Vec<ServerEntry> = state::global()
                        .lock()
                        .unwrap()
                        .servers
                        .iter()
                        .filter(|s| s.edition == cfg.edition)
                        .cloned()
                        .collect();
                    let current = servers
                        .iter()
                        .find(|s| s.host == cfg.host && s.port == cfg.port)
                        .map(|s| s.name.clone())
                        .unwrap_or_else(|| {
                            if cfg.host.is_empty() { "– choose –".into() } else { "Custom address".into() }
                        });
                    ui.horizontal(|ui| {
                        ui.add_enabled_ui(!busy, |ui| {
                            egui::ComboBox::from_id_salt(("server-wahl", name.as_str()))
                                .selected_text(current)
                                .width(240.0)
                                .show_ui(ui, |ui| {
                                    if servers.is_empty() {
                                        ui.label(
                                            RichText::new(format!("No {} servers yet – use “＋ Server” on the left", cfg.edition.label()))
                                                .color(MUTED),
                                        );
                                    }
                                    for s in &servers {
                                        let text = format!("{}   {}:{}", s.name, s.host, s.port);
                                        if ui.selectable_label(s.host == cfg.host && s.port == cfg.port, text).clicked() {
                                            set_bot_server(&name, &s.host, s.port);
                                            self.edit_host = s.host.clone();
                                            self.edit_port = s.port.to_string();
                                        }
                                    }
                                });
                        });
                        if busy {
                            ui.label(RichText::new("disconnect to change").color(FAINT).size(11.5));
                        }
                    });
                    ui.end_row();

                    section(ui, "ADDRESS");
                    ui.horizontal(|ui| {
                        ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.edit_host).hint_text("e.g. play.example.net").desired_width(240.0),
                        );
                        ui.add_enabled(
                            !busy,
                            egui::TextEdit::singleline(&mut self.edit_port).hint_text("Port").desired_width(70.0),
                        );
                        let port_ok = self.edit_port.trim().parse::<u16>().is_ok();
                        let changed = self.edit_host.trim() != cfg.host || self.edit_port.trim() != cfg.port.to_string();
                        if ui.add_enabled(!busy && port_ok && changed, accent_button("Apply")).clicked() {
                            let port = self.edit_port.trim().parse().unwrap_or(cfg.edition.default_port());
                            set_bot_server(&name, self.edit_host.trim(), port);
                        }
                    });
                    ui.end_row();
                });
        });
        ui.add_space(12.0);

        // --- open window (chest menu or form from the server)
        let window = state::global()
            .lock()
            .unwrap()
            .bots
            .iter()
            .find(|b| b.config.name == name)
            .and_then(|b| b.window.clone());
        if let Some(w) = window {
            crate::panel::metal(ui, 18, |ui| {
                    ui.set_width(ui.available_width());
                    let title = match &w {
                        state::Window::Chest { title, .. } | state::Window::Form { title, .. } => title.clone(),
                    };
                    ui.horizontal(|ui| {
                        card_title(ui, if title.is_empty() { "Window" } else { &title });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(danger_button("Close")).clicked() {
                                self.send(&name, Cmd::CloseWindow);
                            }
                        });
                    });
                    ui.add_space(6.0);
                    match &w {
                        state::Window::Chest { slots, .. } => {
                            if slots.iter().all(|s| s.is_none()) {
                                ui.label(RichText::new("Loading … (or empty)").color(MUTED));
                            }
                            let title = match &w { state::Window::Chest { title, .. } => title.clone(), _ => String::new() };
                            if let Some(i) = inventory_screen(ui, &title, slots) {
                                self.send(&name, Cmd::ClickSlot(i));
                            }
                            ui.add_space(4.0);
                            ui.label(RichText::new("Click a slot = left-click in game. Hover = description.").color(FAINT).size(12.0));
                        }
                        state::Window::Form { text, buttons, .. } => {
                            if !text.trim().is_empty() {
                                ui.label(RichText::new(text).color(TEXT));
                                ui.add_space(6.0);
                            }
                            for (i, b) in buttons.iter().enumerate() {
                                let btn = egui::Button::new(RichText::new(b).color(TEXT))
                                    .fill(FIELD)
                                    .stroke(Stroke::new(1.0, BORDER))
                                    .corner_radius(CornerRadius::same(4))
                                    .min_size(Vec2::new(ui.available_width(), 34.0));
                                if ui.add(btn).clicked() {
                                    self.send(&name, Cmd::FormButton(Some(i)));
                                }
                            }
                        }
                    }
                });
            ui.add_space(12.0);
        }

        // --- commands
        ui.add_enabled_ui(online, |ui| {
            ui.columns(2, |cols| {
                card(&mut cols[0], |ui| {
                    card_title(ui, "Chat");
                    if input_row(ui, &mut self.chat, "Message …", "Send") {
                        let text = std::mem::take(&mut self.chat);
                        self.send(&name, Cmd::Chat(text));
                    }
                    ui.add_space(12.0);
                    card_title(ui, "Server command");
                    if input_row(ui, &mut self.command, "/time set day", "Run") {
                        let text = std::mem::take(&mut self.command);
                        self.send(&name, Cmd::Command(text));
                    }
                });
                card(&mut cols[1], |ui| {
                    card_title(ui, "Go to");
                    ui.horizontal(|ui| {
                        for (v, h) in [(&mut self.gx, "X"), (&mut self.gy, "Y"), (&mut self.gz, "Z")] {
                            ui.add(egui::TextEdit::singleline(v).hint_text(h).desired_width(62.0));
                        }
                        let parsed = (self.gx.trim().parse::<f64>(), self.gy.trim().parse::<f64>(), self.gz.trim().parse::<f64>());
                        let ok = matches!(parsed, (Ok(_), Ok(_), Ok(_)));
                        if ui.add_enabled(ok, accent_button("Go")).clicked() {
                            if let (Ok(x), Ok(y), Ok(z)) = parsed {
                                self.send(&name, Cmd::Goto(x, y, z));
                            }
                        }
                    });
                    ui.add_space(12.0);
                    card_title(ui, "Follow player");
                    if input_row(ui, &mut self.follow, "Player name", "Follow") {
                        self.send(&name, Cmd::Follow(self.follow.trim().to_string()));
                    }
                    ui.add_space(10.0);
                    if ui.add(danger_button("Stop")).clicked() {
                        self.send(&name, Cmd::Stop);
                    }
                });
            });
        });
        if !online {
            ui.add_space(4.0);
            ui.label(RichText::new("Commands work once the bot is online.").color(FAINT).size(12.0));
        } else if cfg.edition == Edition::Bedrock {
            ui.add_space(4.0);
            ui.label(
                RichText::new("Bedrock: “Follow” walks along your trail (stand next to the bot first). “Go to” only walks in a straight line.")
                    .color(FAINT)
                    .size(12.0),
            );
        }
        ui.add_space(12.0);

        // --- Log
        card(ui, |ui| {
            ui.horizontal(|ui| {
                card_title(ui, "Log");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(ghost_button("Clear")).clicked() {
                        let mut g = state::global().lock().unwrap();
                        if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
                            b.log.clear();
                        }
                    }
                });
            });
            ui.add_space(4.0);
            crate::panel::crt(ui, |ui| {
                    ui.set_min_height(170.0);
                    egui::ScrollArea::vertical()
                        .stick_to_bottom(true)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if log.is_empty() {
                                ui.label(RichText::new("> nothing has happened yet_").font(FontId::monospace(13.0)).color(crate::panel::CRT_TEXT));
                            }
                            for line in log {
                                let color = if line.contains("Error") || line.contains("error") {
                                    Color32::from_rgb(255, 120, 90)
                                } else if line.contains("Chat:") {
                                    Color32::from_rgb(200, 255, 215)
                                } else if line.contains("Spawned") || line.contains("signed in") || line.contains("Signed in") || line.contains("successful") {
                                    Color32::from_rgb(150, 255, 170)
                                } else {
                                    crate::panel::CRT_TEXT.gamma_multiply(0.8)
                                };
                                ui.label(RichText::new(line).font(FontId::monospace(13.0)).color(color));
                            }
                        });
                });
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        root.ctx().request_repaint_after(std::time::Duration::from_millis(250));
        let ctx = root.ctx().clone();
        // blueprint background behind everything
        {
            let painter = ctx.layer_painter(egui::LayerId::background());
            crate::panel::paint_blueprint(&painter, ctx.content_rect());
        }
        if let Some(bot) = crate::login::take_new_bot() {
            self.selected = Some(bot);
        }

        egui::Panel::top("top")
            .frame(
                Frame::new()
                    .fill(HEADER)
                    .stroke(Stroke::new(1.0, BORDER))
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(root, |ui| {
                crate::panel::metal(ui, 12, |ui| {
                    ui.set_width(ui.available_width());
                    self.header(ui)
                });
            });

        egui::Panel::left("side")
            .exact_size(300.0)
            .resizable(false)
            .frame(Frame::new().fill(SIDEBAR).inner_margin(Margin { left: 14, right: 4, top: 4, bottom: 14 }))
            .show(root, |ui| {
                crate::panel::metal(ui, 16, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_min_height(ui.available_height());
                    self.sidebar(ui)
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(Margin::same(22)))
            .show(root, |ui| {
                let Some(name) = self.selected.clone() else {
                    welcome(ui);
                    return;
                };
                let info = {
                    let g = state::global().lock().unwrap();
                    g.bots.iter().find(|b| b.config.name == name).map(|b| {
                        (b.config.clone(), b.status, b.position, b.log.iter().cloned().collect::<Vec<_>>())
                    })
                };
                let Some((cfg, st, pos, log)) = info else {
                    self.selected = None;
                    return;
                };
                egui::ScrollArea::vertical().id_salt("detail").show(ui, |ui| {
                    self.detail(ui, &cfg, st, pos, &log);
                });
            });

        self.login_window(&ctx);
    }
}

fn set_bot_server(name: &str, host: &str, port: u16) {
    {
        let mut g = state::global().lock().unwrap();
        if let Some(b) = g.bots.iter_mut().find(|b| b.config.name == name) {
            b.config.host = host.to_string();
            b.config.port = port;
        }
    }
    state::save_configs();
}

// ---------- style ----------

fn style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = CARD;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.window_corner_radius = CornerRadius::same(4);
    v.menu_corner_radius = CornerRadius::same(4);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.noninteractive,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(4);
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
    // text fields like in Minecraft: black box, gray frame, white frame when focused
    v.window_fill = Color32::from_rgb(24, 24, 24);
    v.text_cursor.stroke = Stroke::new(2.0, TEXT);
    v.widgets.inactive.weak_bg_fill = CARD_HI;
    v.widgets.inactive.bg_fill = FIELD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, Color32::from_rgb(160, 160, 160));
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 46, 66);
    v.widgets.hovered.bg_fill = FIELD;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, TEXT);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(48, 56, 80);
    v.widgets.active.bg_stroke = Stroke::new(1.0, TEXT);
    v.selection.bg_fill = Color32::from_rgb(40, 40, 160);
    v.selection.stroke = Stroke::new(1.0, TEXT);
    ctx.set_visuals(v);
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = Vec2::new(8.0, 6.0);
        s.spacing.button_padding = Vec2::new(14.0, 7.0);
        s.spacing.interact_size.y = 30.0;
        s.spacing.text_edit_width = 200.0;
    });
}

// ---------- building blocks ----------

fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    crate::panel::metal(ui, 18, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    });
}

fn card_title(ui: &mut egui::Ui, title: &str) {
    crate::panel::plate(ui, title, 12.0, TEXT);
    ui.add_space(6.0);
}

fn section(ui: &mut egui::Ui, title: &str) {
    crate::panel::plate(ui, title, 11.0, MUTED);
}

fn step(ui: &mut egui::Ui, nr: &str, text: &str) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::hover());
        ui.painter().circle_filled(rect.center(), 11.0, ACCENT.linear_multiply(0.25));
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, nr, FontId::proportional(12.0), ACCENT);
        ui.label(RichText::new(text).color(TEXT));
    });
}

fn field(ui: &mut egui::Ui, label: &str, v: &mut String) {
    ui.horizontal(|ui| {
        ui.add_sized([62.0, 26.0], egui::Label::new(RichText::new(label).color(MUTED)));
        ui.add(egui::TextEdit::singleline(v).desired_width(f32::INFINITY));
    });
}

fn edition_switch(ui: &mut egui::Ui, ed: &mut Edition, port: &mut String) {
    ui.horizontal(|ui| {
        for e in [Edition::Java, Edition::Bedrock] {
            let on = *ed == e;
            let btn = egui::Button::new(
                RichText::new(format!("{}  {}", edition_icon(e), e.label()))
                    .strong()
                    .size(12.0)
                    .color(if on { Color32::from_rgb(14, 16, 24) } else { MUTED }),
            )
            .fill(if on { edition_color(e) } else { CARD_HI })
            .corner_radius(CornerRadius::same(4));
            if ui.add(btn).clicked() && !on {
                *ed = e;
                *port = e.default_port().to_string();
            }
        }
    });
}

/// Text field + button; true when submitted (click or Enter).
fn input_row(ui: &mut egui::Ui, v: &mut String, hint: &str, btn: &str) -> bool {
    let mut go = false;
    ui.horizontal(|ui| {
        let w = ui.available_width() - 110.0;
        let r = ui.add(egui::TextEdit::singleline(v).hint_text(hint).desired_width(w.max(80.0)));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ok = !v.trim().is_empty();
        if ui.add_enabled(ok, accent_button(btn)).clicked() || (enter && ok) {
            go = true;
        }
    });
    go
}

fn accent_button(text: &str) -> crate::panel::Button {
    crate::panel::Button::new(text)
}

fn big_button(text: &str, color: Color32) -> crate::panel::Button {
    let kind = if color == GREEN { crate::panel::Kind::Green } else { crate::panel::Kind::Metal };
    crate::panel::Button::new(text).kind(kind).text_size(16.0).min_size(Vec2::new(150.0, 44.0))
}

fn ghost_button(text: &str) -> crate::panel::Button {
    crate::panel::Button::new(text).text_size(12.0)
}

fn danger_button(text: &str) -> crate::panel::Button {
    crate::panel::Button::new(text).kind(crate::panel::Kind::Red)
}

fn pill(ui: &mut egui::Ui, text: &str, color: Color32) {
    crate::panel::plate(ui, text, 11.0, color);
}

fn status_pill(ui: &mut egui::Ui, st: Status) {
    let c = status_color(st);
    ui.horizontal(|ui| {
        dot(ui, c);
        crate::panel::plate(ui, status_text(st), 11.0, if c == FAINT { MUTED } else { c });
    });
}

fn icon_tile(ui: &mut egui::Ui, icon: &str, _color: Color32, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let ic = icons(ui.ctx());
    let tex = if icon == "J" { &ic.java } else { &ic.bedrock };
    ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

fn meter(ui: &mut egui::Ui, frac: f32, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(36.0, 6.0), egui::Sense::hover());
    let r = CornerRadius::same(4);
    ui.painter().rect_filled(rect, r, BORDER);
    let mut fill = rect;
    fill.set_width(rect.width() * frac.clamp(0.02, 1.0));
    ui.painter().rect_filled(fill, r, color);
}

fn dot(ui: &mut egui::Ui, color: Color32) {
    let on = color != FAINT;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
    let mut c = color;
    if color == YELLOW {
        // connecting: the LED blinks
        let t = ui.input(|i| i.time);
        if (t * 2.0) as i64 % 2 == 0 {
            c = color.gamma_multiply(0.35);
        }
        ui.ctx().request_repaint();
    }
    crate::panel::paint_led(ui.painter(), rect.center(), c, on, 4.5);
}

fn empty_hint(ui: &mut egui::Ui, title: &str, text: &str) {
    Frame::new()
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).color(MUTED).strong());
            ui.label(RichText::new(text).color(FAINT).size(11.5));
        });
}

fn welcome(ui: &mut egui::Ui) {
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.25);
        logo(ui, 56.0);
        ui.add_space(14.0);
        ui.label(RichText::new("Welcome to Bot Central").size(22.0).strong().color(TEXT));
        ui.add_space(4.0);
        ui.label(RichText::new("1.  Click “＋ Java” or “＋ Bedrock” at the top and sign in with Microsoft").color(MUTED));
        ui.label(RichText::new("2.  Use “＋ Server” on the left to save a server address").color(MUTED));
        ui.label(RichText::new("3.  Pick a bot, choose a server, press “Start”").color(MUTED));
    });
}

fn bot_row(ui: &mut egui::Ui, name: &str, ed: Edition, st: Status, account: bool, selected: bool) -> egui::Response {
    let id = ui.make_persistent_id(("botrow", name));
    let hovered = ui.ctx().read_response(id).is_some_and(|r| r.hovered());
    let fill = if selected { CARD_HI } else if hovered { Color32::from_rgb(26, 30, 43) } else { CARD };
    let stroke = if selected { Stroke::new(1.5, TEXT) } else { Stroke::new(1.0, Color32::from_black_alpha(160)) };
    let inner = Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::symmetric(10, 9))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icon_tile(ui, edition_icon(ed), edition_color(ed), 34.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new(name).strong().color(TEXT));
                    ui.horizontal(|ui| {
                        dot(ui, status_color(st));
                        ui.label(RichText::new(status_text(st)).size(11.5).color(MUTED));
                        if account {
                            ui.label(RichText::new("· Account").size(11.5).color(FAINT));
                        }
                    });
                });
            });
        });
    if selected {
        let r = inner.response.rect;
        let bar = egui::Rect::from_min_max(egui::pos2(r.left() + 1.0, r.top() + 12.0), egui::pos2(r.left() + 4.0, r.bottom() - 12.0));
        ui.painter().rect_filled(bar, CornerRadius::same(4), edition_color(ed));
    }
    ui.interact(inner.response.rect, id, egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}


/// App mark: a redstone-style pixel block.
fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    let tex = &icons(ui.ctx()).app;
    ui.painter().image(tex.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
}

/// Draws a chest window the way the game does: light gray panel with a beveled border,
/// dark title text and sunken slots. Returns the slot that was clicked.
fn inventory_screen(ui: &mut egui::Ui, title: &str, slots: &[Option<state::SlotView>]) -> Option<usize> {
    let cols = 9;
    let rows = slots.len().div_ceil(cols).max(1);
    let pad = 10.0;
    let title_h = 24.0;
    let slot = ((ui.available_width().min(640.0) - pad * 2.0) / cols as f32).floor().clamp(34.0, 64.0);
    let size = Vec2::new(slot * cols as f32 + pad * 2.0, slot * rows as f32 + pad * 2.0 + title_h);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter().clone();
    // panel: light gray with white top/left and dark bottom/right edges
    let panel = Color32::from_rgb(198, 198, 198);
    p.rect_filled(rect, CornerRadius::same(4), panel);
    let e = 3.0;
    p.rect_filled(egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.top() + e)), CornerRadius::ZERO, Color32::WHITE);
    p.rect_filled(egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + e, rect.bottom())), CornerRadius::ZERO, Color32::WHITE);
    p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - e), rect.max), CornerRadius::ZERO, Color32::from_rgb(85, 85, 85));
    p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.right() - e, rect.top()), rect.max), CornerRadius::ZERO, Color32::from_rgb(85, 85, 85));
    p.rect_stroke(rect, CornerRadius::same(4), Stroke::new(2.0, Color32::BLACK), egui::StrokeKind::Outside);
    let shown: String = if title.is_empty() { "Chest".into() } else { title.chars().take(48).collect() };
    p.text(rect.min + Vec2::new(pad, 8.0), egui::Align2::LEFT_TOP, shown, FontId::proportional(14.0), Color32::from_rgb(64, 64, 64));

    let mut clicked = None;
    for (i, s) in slots.iter().enumerate() {
        let (cx, cy) = ((i % cols) as f32, (i / cols) as f32);
        let r = egui::Rect::from_min_size(
            egui::pos2(rect.left() + pad + cx * slot, rect.top() + pad + title_h + cy * slot),
            Vec2::splat(slot),
        )
        .shrink(1.0);
        // sunken slot: dark top/left, white bottom/right
        p.rect_filled(r, CornerRadius::ZERO, Color32::from_rgb(139, 139, 139));
        p.line_segment([r.left_top(), r.right_top()], Stroke::new(2.0, Color32::from_rgb(55, 55, 55)));
        p.line_segment([r.left_top(), r.left_bottom()], Stroke::new(2.0, Color32::from_rgb(55, 55, 55)));
        p.line_segment([r.left_bottom(), r.right_bottom()], Stroke::new(2.0, Color32::WHITE));
        p.line_segment([r.right_top(), r.right_bottom()], Stroke::new(2.0, Color32::WHITE));
        let resp = ui.interact(r, ui.id().with(("slot", i)), egui::Sense::click());
        if let Some(v) = s {
            if resp.hovered() {
                p.rect_filled(r.shrink(2.0), CornerRadius::ZERO, Color32::from_white_alpha(80));
            }
            // item: short name in the slot (no game textures are shipped)
            let short: String = v.name.chars().take(7).collect();
            p.text(r.center() - Vec2::new(0.0, 4.0), egui::Align2::CENTER_CENTER, short, FontId::proportional(10.0), Color32::from_rgb(30, 30, 30));
            if v.count > 1 {
                let at = r.right_bottom() - Vec2::new(3.0, 2.0);
                p.text(at + Vec2::new(1.0, 1.0), egui::Align2::RIGHT_BOTTOM, v.count.to_string(), FontId::proportional(13.0), Color32::from_rgb(63, 63, 63));
                p.text(at, egui::Align2::RIGHT_BOTTOM, v.count.to_string(), FontId::proportional(13.0), Color32::WHITE);
            }
            let mut hint = v.name.clone();
            for l in &v.lore {
                hint.push('\n');
                hint.push_str(l);
            }
            let resp = resp.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                clicked = Some(i);
            }
        }
    }
    clicked
}

// ---------- icons (assets/icons, made for this project) ----------

struct Icons {
    app: egui::TextureHandle,
    java: egui::TextureHandle,
    bedrock: egui::TextureHandle,
}

static ICONS: std::sync::OnceLock<Icons> = std::sync::OnceLock::new();

/// Decodes an embedded PNG into RGBA pixels.
pub fn decode_png(bytes: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        _ => return None,
    };
    Some((rgba, info.width, info.height))
}

fn load_icon(ctx: &egui::Context, name: &str, bytes: &[u8]) -> egui::TextureHandle {
    let img = decode_png(bytes)
        .map(|(rgba, w, h)| egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba))
        .unwrap_or_else(|| egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]));
    ctx.load_texture(name, img, egui::TextureOptions::LINEAR)
}

fn icons(ctx: &egui::Context) -> &'static Icons {
    ICONS.get_or_init(|| Icons {
        app: load_icon(ctx, "icon-app", include_bytes!("../assets/icons/app.png")),
        java: load_icon(ctx, "icon-java", include_bytes!("../assets/icons/java.png")),
        bedrock: load_icon(ctx, "icon-bedrock", include_bytes!("../assets/icons/bedrock.png")),
    })
}

