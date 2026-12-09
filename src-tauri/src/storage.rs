//! On-disk settings and the saved account.
//!
//! JSON files live in the app's config directory. The account password is
//! never written there: it goes to the OS credential store (Windows
//! Credential Manager).

use std::fs;
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::sip::{AccountConfig, SipResult};

/// The single account of earlier versions; read once, then replaced.
const LEGACY_ACCOUNT_FILE: &str = "account.json";
pub const ACCOUNTS_FILE: &str = "accounts.json";
/// Matches the number of account slots in the engine.
pub const MAX_ACCOUNTS: usize = 4;
pub const SETTINGS_FILE: &str = "settings.json";
pub const CALL_LOG_FILE: &str = "call-log.json";
pub const CONTACTS_FILE: &str = "contacts.json";
pub const MESSAGES_FILE: &str = "messages.json";

/// Oldest chat messages are dropped beyond this.
pub const MAX_MESSAGES: usize = 2000;

const CREDENTIAL_SERVICE: &str = "Talk SIP";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Device names as reported by the engine; `None` is the system default.
    pub mic_device: Option<String>,
    pub speaker_device: Option<String>,
    /// Output that incoming calls ring on; `None` uses the speaker device.
    pub ring_device: Option<String>,
    /// 1.0 is unchanged; the UI offers 0.0 to 2.0.
    pub mic_volume: f32,
    pub speaker_volume: f32,
    pub always_on_top: bool,
    /// Mirrors the OS autostart entry rather than the saved file.
    pub run_at_startup: bool,
    /// Refuse TLS servers with an untrusted or mismatched certificate.
    /// Read once at startup.
    pub verify_tls: bool,
    /// `host` or `host:port`; empty for none.
    pub stun_server: String,
    pub ice: bool,
    /// Enabled codec ids, preferred first; empty keeps the engine's defaults.
    pub codecs: Vec<String>,
    /// WAV file to ring with; `None` uses the built-in ring.
    pub ringtone: Option<String>,
    /// Watch contacts' online status (SIP presence).
    pub presence: bool,
    /// Open `tel:` and `sip:` links. Mirrors the registry, not the file.
    pub handle_links: bool,
    /// One-click buttons shown on the keypad.
    pub shortcuts: Vec<Shortcut>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Shortcut {
    pub label: String,
    /// A number or address; for `Dtmf`, the tones to send.
    pub number: String,
    pub action: ShortcutAction,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutAction {
    Call,
    Transfer,
    Dtmf,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Contact {
    pub name: String,
    /// A number, or a full SIP address such as `alice@example.com`.
    pub number: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// The other party: a number or SIP address.
    pub peer: String,
    pub outgoing: bool,
    pub text: String,
    /// Unix time in milliseconds.
    pub at: u64,
}

impl ChatMessage {
    pub fn now(peer: String, outgoing: bool, text: String) -> Self {
        let at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        Self {
            peer,
            outgoing,
            text,
            at,
        }
    }
}

/// Appends a chat message to the saved history, oldest first.
pub fn append_message(app: &AppHandle, message: &ChatMessage) -> SipResult<()> {
    let mut all: Vec<ChatMessage> = load(app, MESSAGES_FILE).unwrap_or_default();
    all.push(message.clone());
    if all.len() > MAX_MESSAGES {
        all.drain(..all.len() - MAX_MESSAGES);
    }
    save(app, MESSAGES_FILE, &all)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mic_device: None,
            speaker_device: None,
            ring_device: None,
            mic_volume: 1.0,
            speaker_volume: 1.0,
            always_on_top: false,
            run_at_startup: false,
            verify_tls: false,
            stun_server: String::new(),
            ice: false,
            codecs: Vec::new(),
            ringtone: None,
            presence: false,
            handle_links: false,
            shortcuts: Vec::new(),
        }
    }
}

fn config_file(app: &AppHandle, name: &str) -> SipResult<PathBuf> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(name))
}

/// Returns `None` when the file is missing or unreadable.
pub fn load<T: DeserializeOwned>(app: &AppHandle, name: &str) -> Option<T> {
    let text = fs::read_to_string(config_file(app, name).ok()?).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save<T: Serialize>(app: &AppHandle, name: &str, value: &T) -> SipResult<()> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    fs::write(config_file(app, name)?, text).map_err(|e| e.to_string())
}

pub fn remove(app: &AppHandle, name: &str) -> SipResult<()> {
    match fs::remove_file(config_file(app, name)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
        _ => Ok(()),
    }
}

fn credential(aor: &str) -> SipResult<keyring::Entry> {
    keyring::Entry::new(CREDENTIAL_SERVICE, aor).map_err(|e| e.to_string())
}

/// The saved accounts. The first one places outgoing calls.
pub fn load_accounts(app: &AppHandle) -> Vec<AccountConfig> {
    load(app, ACCOUNTS_FILE)
        .or_else(|| load::<AccountConfig>(app, LEGACY_ACCOUNT_FILE).map(|account| vec![account]))
        .unwrap_or_default()
}

pub fn save_accounts(app: &AppHandle, accounts: &[AccountConfig]) -> SipResult<()> {
    save(app, ACCOUNTS_FILE, &accounts)?;
    remove(app, LEGACY_ACCOUNT_FILE)
}

pub fn store_password(aor: &str, password: &str) -> SipResult<()> {
    credential(aor)?
        .set_password(password)
        .map_err(|e| format!("Could not save the password: {e}"))
}

pub fn load_password(aor: &str) -> SipResult<Option<String>> {
    match credential(aor)?.get_password() {
        Ok(password) => Ok(Some(password)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Could not read the saved password: {e}")),
    }
}

pub fn delete_password(aor: &str) -> SipResult<()> {
    match credential(aor)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}
