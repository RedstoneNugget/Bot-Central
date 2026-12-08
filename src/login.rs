//! Microsoft accounts: sign in once per edition, bots are created automatically.
//!
//! Bedrock uses the official Minecraft for Android app id, Java the Switch app id.
//! After signing in the app gets:
//!   - Java:    via azalea (Minecraft services)          -> Java bot if the account owns Java
//!   - Bedrock: via our own Xbox/PlayFab flow            -> Bedrock bot if it owns Bedrock
//!
//! "Stay signed in": only the Microsoft refresh token is stored
//! (accounts.json, readable only by your user), never a password.

use crate::bedrock_login;
use crate::state::{self, BotConfig, BotInfo, Edition};
use azalea::account::Account;
use azalea::auth::cache::ExpiringValue;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug)]
pub enum LoginState {
    Idle,
    Requesting,
    Waiting { uri: String, code: String, what: String },
    Finishing,
    Error(String),
}

impl LoginState {
    pub fn busy(&self) -> bool {
        matches!(self, Self::Requesting | Self::Waiting { .. } | Self::Finishing)
    }
}

#[derive(Default)]
struct Store {
    state: Option<LoginState>,
    java: HashMap<String, Account>,
    bedrock: HashMap<String, bedrock_login::Session>,
    /// Name of the most recently created bot (the UI selects it).
    new_bot: Option<String>,
    /// Counter so a cancelled login cannot change anything anymore.
    attempt: u64,
}

static STORE: OnceLock<Mutex<Store>> = OnceLock::new();

fn store() -> &'static Mutex<Store> {
    STORE.get_or_init(|| Mutex::new(Store::default()))
}

pub fn state() -> LoginState {
    store().lock().unwrap().state.clone().unwrap_or(LoginState::Idle)
}

fn set(attempt: u64, st: LoginState) {
    let mut s = store().lock().unwrap();
    if s.attempt == attempt {
        s.state = Some(st);
    }
}

/// Cancel the sign-in or dismiss an error.
pub fn reset() {
    let mut s = store().lock().unwrap();
    s.attempt += 1;
    s.state = Some(LoginState::Idle);
}

pub fn logged_in(e: Edition, account: &str) -> bool {
    let s = store().lock().unwrap();
    match e {
        Edition::Java => s.java.contains_key(account),
        Edition::Bedrock => s.bedrock.contains_key(account),
    }
}

pub fn java_account(name: &str) -> Option<Account> {
    store().lock().unwrap().java.get(name).cloned()
}

pub fn bedrock_session(name: &str) -> Option<bedrock_login::Session> {
    store().lock().unwrap().bedrock.get(name).cloned()
}

/// Takes (once) the name of the newly created bot.
pub fn take_new_bot() -> Option<String> {
    store().lock().unwrap().new_bot.take()
}

// ---------- stay signed in (accounts.json) ----------

const SAVE_FILE: &str = "accounts.json";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Saved {
    refresh: String,
    #[serde(default)]
    java: Option<String>,
    #[serde(default)]
    bedrock: Option<String>,
    /// App id the refresh token belongs to (missing = Android/Bedrock id)
    #[serde(default)]
    client: Option<String>,
}

static SAVE_LOCK: Mutex<()> = Mutex::new(());

fn load_saved() -> Vec<Saved> {
    std::fs::read_to_string(state::file_path(SAVE_FILE))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_saved(list: &[Saved]) {
    let path = state::file_path(SAVE_FILE);
    if list.is_empty() {
        let _ = std::fs::remove_file(&path);
        return;
    }
    let Ok(text) = serde_json::to_string_pretty(list) else { return };
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)
        {
            let _ = f.write_all(text.as_bytes());
        }
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::write(&path, text);
    }
}

/// Saves/updates an account entry. `old_refresh` finds the old entry.
fn remember(old_refresh: Option<&str>, client: &str, refresh: &str, java: Option<&str>, bedrock: Option<&str>) {
    if refresh.is_empty() || (java.is_none() && bedrock.is_none()) {
        return;
    }
    let _g = SAVE_LOCK.lock().unwrap();
    let mut list = load_saved();
    list.retain(|s| {
        Some(s.refresh.as_str()) != old_refresh
            && !(java.is_some() && s.java.as_deref() == java)
            && !(bedrock.is_some() && s.bedrock.as_deref() == bedrock)
    });
    list.push(Saved {
        refresh: refresh.to_string(),
        java: java.map(str::to_string),
        bedrock: bedrock.map(str::to_string),
        client: Some(client.to_string()),
    });
    write_saved(&list);
}

/// Bot deleted: sign out this edition's account and remove it from storage.
pub fn forget_account(e: Edition, account: &str) {
    {
        let mut s = store().lock().unwrap();
        match e {
            Edition::Java => {
                s.java.remove(account);
            }
            Edition::Bedrock => {
                s.bedrock.remove(account);
            }
        }
    }
    let _g = SAVE_LOCK.lock().unwrap();
    let mut list = load_saved();
    for s in list.iter_mut() {
        match e {
            Edition::Java if s.java.as_deref() == Some(account) => s.java = None,
            Edition::Bedrock if s.bedrock.as_deref() == Some(account) => s.bedrock = None,
            _ => {}
        }
    }
    list.retain(|s| s.java.is_some() || s.bedrock.is_some());
    write_saved(&list);
}

// ---------- sign-in ----------

/// Gets Java and/or Bedrock with a refresh token. Returns the new refresh token
/// and the created bots.
async fn connect_all(refresh: &str, client_id: &str, want_java: bool, want_bedrock: bool) -> Result<(String, Option<String>, Option<String>, Vec<String>), String> {
    let client = reqwest::Client::new();
    let msa = azalea::auth::refresh_ms_auth_token(
        &client,
        refresh,
        Some(client_id),
        Some(bedrock_login::SCOPE),
    )
    .await
    .map_err(|_| "Microsoft sign-in expired – please sign in again".to_string())?;
    let new_refresh = if msa.data.refresh_token.is_empty() {
        refresh.to_string()
    } else {
        msa.data.refresh_token.clone()
    };
    let access = msa.data.access_token.clone();

    let mut notes = Vec::new();
    let mut bots = Vec::new();

    // Java
    let msa_copy = ExpiringValue {
        expires_at: msa.expires_at,
        data: msa.data.clone(),
    };
    let java_name = if !want_java { None } else { match Account::with_microsoft_access_token_and_custom_client_id_and_scope(
        msa_copy,
        Some(client_id),
        Some(bedrock_login::SCOPE),
    )
    .await
    {
        Ok(acc) => {
            let name = acc.username().to_string();
            store().lock().unwrap().java.insert(name.clone(), acc);
            bots.push(ensure_bot(Edition::Java, &name));
            Some(name)
        }
        Err(e) => {
            notes.push(format!("Java: {e}"));
            None
        }
    } };

    // Bedrock
    let (version, protocol) = crate::bedrock::version();
    let bedrock_name = if !want_bedrock { None } else { match bedrock_login::with_access(&access, &version, protocol).await {
        Ok(sess) => {
            let name = sess.gamertag.clone();
            store().lock().unwrap().bedrock.insert(name.clone(), sess);
            bots.push(ensure_bot(Edition::Bedrock, &name));
            Some(name)
        }
        Err(e) => {
            notes.push(format!("Bedrock: {e}"));
            None
        }
    } };

    if java_name.is_none() && bedrock_name.is_none() {
        return Err(if notes.is_empty() { "Nothing signed in".into() } else { notes.join(" · ") });
    }
    for bot in &bots {
        for n in &notes {
            state::log(bot, format!("Note: {n}"));
        }
    }
    Ok((new_refresh, java_name, bedrock_name, bots))
}

/// New account: show a code, wait, then set up Java and/or Bedrock.
pub fn start(rt: &tokio::runtime::Handle, want_java: bool, want_bedrock: bool) {
    if state().busy() {
        return;
    }
    let attempt = {
        let mut s = store().lock().unwrap();
        s.attempt += 1;
        s.state = Some(LoginState::Requesting);
        s.attempt
    };
    rt.spawn(async move {
        let result: Result<Vec<String>, String> = async {
            // Bedrock and Java need different app ids -> possibly two codes in a row
            let mut steps: Vec<(&str, bool, bool, &str)> = Vec::new();
            if want_bedrock {
                steps.push((bedrock_login::CLIENT_ID, false, true, "Bedrock"));
            }
            if want_java {
                steps.push((bedrock_login::JAVA_CLIENT_ID, true, false, "Java"));
            }
            let mut all_bots = Vec::new();
            let mut errors = Vec::new();
            for (client_id, j, b, what) in steps {
                let link = bedrock_login::request_code(client_id).await?;
                set(
                    attempt,
                    LoginState::Waiting {
                        uri: link.uri.clone(),
                        code: link.code.clone(),
                        what: what.to_string(),
                    },
                );
                let refresh = bedrock_login::wait_for_login(link).await?;
                if store().lock().unwrap().attempt != attempt {
                    return Err("cancelled".into());
                }
                set(attempt, LoginState::Finishing);
                match connect_all(&refresh, client_id, j, b).await {
                    Ok((new_refresh, java, bedrock, bots)) => {
                        remember(None, client_id, &new_refresh, java.as_deref(), bedrock.as_deref());
                        for bot in &bots {
                            state::log(bot, "Account signed in");
                        }
                        all_bots.extend(bots);
                    }
                    Err(e) => errors.push(e),
                }
            }
            if all_bots.is_empty() {
                return Err(errors.join(" · "));
            }
            Ok(all_bots)
        }
        .await;
        match result {
            Ok(bots) => {
                let mut s = store().lock().unwrap();
                if let Some(first) = bots.into_iter().next() {
                    s.new_bot = Some(first);
                }
                if s.attempt == attempt {
                    s.state = Some(LoginState::Idle);
                }
            }
            Err(e) if e == "cancelled" => {}
            Err(e) => {
                let names: Vec<String> = state::global().lock().unwrap().bots.iter().map(|b| b.config.name.clone()).collect();
                for n in names {
                    state::log(&n, format!("Sign-in error: {e}"));
                }
                set(attempt, LoginState::Error(e))
            }
        }
    });
}

/// Signs in with an existing Microsoft refresh token (no code). Tries both app ids.
pub fn start_with_token(rt: &tokio::runtime::Handle, token: String) {
    if state().busy() {
        return;
    }
    let token = token.trim().to_string();
    if token.is_empty() {
        set_error("No token entered");
        return;
    }
    let attempt = {
        let mut s = store().lock().unwrap();
        s.attempt += 1;
        s.state = Some(LoginState::Finishing);
        s.attempt
    };
    rt.spawn(async move {
        let mut all_bots = Vec::new();
        let mut errors = Vec::new();
        // try the Bedrock app id for Java+Bedrock first; if that fails, the Java app id.
        for (client_id, j, b) in [
            (bedrock_login::CLIENT_ID, true, true),
            (bedrock_login::JAVA_CLIENT_ID, true, false),
        ] {
            match connect_all(&token, client_id, j, b).await {
                Ok((new_refresh, java, bedrock, bots)) => {
                    remember(None, client_id, &new_refresh, java.as_deref(), bedrock.as_deref());
                    for bot in &bots {
                        state::log(bot, "Signed in with token");
                    }
                    all_bots.extend(bots);
                    break;
                }
                Err(e) => errors.push(e),
            }
        }
        if store().lock().unwrap().attempt != attempt {
            return;
        }
        if all_bots.is_empty() {
            set(attempt, LoginState::Error(format!("The token did not work. {}", errors.join(" · "))));
        } else {
            let mut s = store().lock().unwrap();
            if let Some(first) = all_bots.into_iter().next() {
                s.new_bot = Some(first);
            }
            if s.attempt == attempt {
                s.state = Some(LoginState::Idle);
            }
        }
    });
}

fn set_error(msg: &str) {
    let mut s = store().lock().unwrap();
    s.attempt += 1;
    s.state = Some(LoginState::Error(msg.to_string()));
}

/// On startup: quietly sign saved accounts in again.
pub fn restore_all(rt: &tokio::runtime::Handle) {
    for saved in load_saved() {
        rt.spawn(async move {
            let mut bots = Vec::new();
            if let Some(n) = &saved.java {
                bots.push(ensure_bot(Edition::Java, n));
            }
            if let Some(n) = &saved.bedrock {
                bots.push(ensure_bot(Edition::Bedrock, n));
            }
            for b in &bots {
                state::log(b, "Signing in saved account again …");
            }
            match connect_all(&saved.refresh, saved.client.as_deref().unwrap_or(bedrock_login::CLIENT_ID), saved.java.is_some(), saved.bedrock.is_some()).await {
                Ok((new_refresh, java, bedrock, _)) => {
                    remember(Some(&saved.refresh), saved.client.as_deref().unwrap_or(bedrock_login::CLIENT_ID), &new_refresh, java.as_deref(), bedrock.as_deref());
                    for b in &bots {
                        state::log(b, "Account signed in again");
                    }
                }
                Err(e) => {
                    for b in &bots {
                        state::log(b, format!("Error: {e}"));
                    }
                }
            }
        });
    }
}

/// Makes sure a bot exists for the account; returns its name.
fn ensure_bot(e: Edition, account: &str) -> String {
    let mut g = state::global().lock().unwrap();
    if let Some(b) = g
        .bots
        .iter()
        .find(|b| b.config.edition == e && b.config.account.as_deref() == Some(account))
    {
        return b.config.name.clone();
    }
    let mut name = account.to_string();
    if g.bots.iter().any(|b| b.config.name == name) {
        name = format!("{account} ({})", e.label());
    }
    // reuse the server of the last bot of the same edition
    let (host, port) = g
        .bots
        .iter()
        .rev()
        .find(|b| b.config.edition == e && !b.config.host.is_empty())
        .map(|b| (b.config.host.clone(), b.config.port))
        .unwrap_or_else(|| (String::new(), e.default_port()));
    g.bots.push(BotInfo::new(BotConfig {
        name: name.clone(),
        edition: e,
        host,
        port,
        use_account: true,
        account: Some(account.to_string()),
    }));
    drop(g);
    state::save_configs();
    name
}
