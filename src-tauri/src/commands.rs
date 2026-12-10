//! Tauri commands: the only surface the UI uses to drive the core.

use std::path::PathBuf;
use std::sync::MutexGuard;
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_autostart::ManagerExt;

use crate::history::CallRecord;
use crate::links;
use crate::sip::{AccountConfig, AudioDevice, CallId, Codec, SipEngine, SipResult};
use crate::state::AppState;
use crate::storage::{
    self, CALL_LOG_FILE, CONTACTS_FILE, ChatMessage, Contact, MESSAGES_FILE, SETTINGS_FILE,
    Settings,
};
use tauri_plugin_dialog::DialogExt;

fn engine<'a>(state: &'a State<'_, AppState>) -> SipResult<MutexGuard<'a, Box<dyn SipEngine>>> {
    state
        .engine
        .lock()
        .map_err(|_| "SIP engine is unavailable".to_string())
}

/// Pushes devices and levels from `settings` into the engine.
pub fn apply_audio(engine: &mut dyn SipEngine, settings: &Settings, muted: bool) -> SipResult<()> {
    let mic = if muted { 0.0 } else { settings.mic_volume };
    engine.set_levels(mic, settings.speaker_volume);
    engine.set_ringtone(settings.ringtone.as_deref().map(std::path::Path::new))?;
    engine.set_ring_device(settings.ring_device.as_deref())?;
    engine.set_audio_devices(
        settings.mic_device.as_deref(),
        settings.speaker_device.as_deref(),
    )
}

/// Pushes NAT and codec choices into the engine. ICE and STUN take effect
/// at the next registration.
pub fn apply_network(engine: &mut dyn SipEngine, settings: &Settings) -> SipResult<()> {
    engine.set_ice(settings.ice);
    engine.set_codecs(&settings.codecs)?;
    engine.set_stun(&settings.stun_server)
}

/// The saved accounts, without their passwords. The first one places
/// outgoing calls.
#[tauri::command]
pub fn accounts_get(app: AppHandle) -> Vec<AccountConfig> {
    storage::load_accounts(&app)
}

/// Makes the engine's outgoing account match the saved order. An account
/// that could not be set up at all is simply skipped.
fn sync_default(engine: &mut dyn SipEngine, accounts: &[AccountConfig]) {
    for account in accounts {
        if engine.set_default_account(&account.aor()).is_ok() {
            break;
        }
    }
}

/// Saves the account and registers it. An empty password means "use the one
/// already in the credential store". `replaces` is the address the account
/// had before it was edited, if any.
#[tauri::command]
pub fn sip_register(
    app: AppHandle,
    state: State<'_, AppState>,
    mut account: AccountConfig,
    replaces: Option<String>,
) -> SipResult<()> {
    let aor = account.aor();
    let mut accounts = storage::load_accounts(&app);
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let mut engine = engine(&state)?;

    // A changed address is a different account as far as the server goes.
    let position = replaces
        .as_deref()
        .filter(|old| *old != aor)
        .and_then(|old| accounts.iter().position(|a| a.aor() == old));
    if let Some(index) = position {
        let old = accounts.remove(index).aor();
        engine.unregister(&old)?;
        storage::delete_password(&old)?;
    }

    if account.password.is_empty() {
        account.password = storage::load_password(&aor)?.ok_or("Enter the account password")?;
    } else {
        storage::store_password(&aor, &account.password)?;
    }
    match accounts.iter().position(|a| a.aor() == aor) {
        Some(existing) => accounts[existing] = account.clone(),
        None if accounts.len() >= storage::MAX_ACCOUNTS => {
            return Err(format!(
                "Talk SIP supports up to {} accounts",
                storage::MAX_ACCOUNTS
            ));
        }
        None => {
            let index = position.unwrap_or(accounts.len()).min(accounts.len());
            accounts.insert(index, account.clone());
        }
    }
    storage::save_accounts(&app, &accounts)?;

    engine.register(account)?;
    sync_default(engine.as_mut(), &accounts);
    // Contacts are watched through an account, so start again with it.
    sync_buddies(&app, engine.as_mut(), &settings);
    Ok(())
}

#[tauri::command]
pub fn sip_unregister(state: State<'_, AppState>, account: String) -> SipResult<()> {
    engine(&state)?.unregister(&account)
}

/// Unregisters and forgets a saved account and its password.
#[tauri::command]
pub fn account_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
) -> SipResult<()> {
    let mut engine = engine(&state)?;
    engine.unregister(&account)?;
    storage::delete_password(&account)?;
    let mut accounts = storage::load_accounts(&app);
    accounts.retain(|a| a.aor() != account);
    storage::save_accounts(&app, &accounts)?;
    sync_default(engine.as_mut(), &accounts);
    Ok(())
}

/// Chooses the account that places outgoing calls and sends messages.
#[tauri::command]
pub fn account_set_default(
    app: AppHandle,
    state: State<'_, AppState>,
    account: String,
) -> SipResult<()> {
    let mut accounts = storage::load_accounts(&app);
    let index = accounts
        .iter()
        .position(|a| a.aor() == account)
        .ok_or("That account is not saved")?;
    let chosen = accounts.remove(index);
    accounts.insert(0, chosen);
    storage::save_accounts(&app, &accounts)?;
    sync_default(engine(&state)?.as_mut(), &accounts);
    Ok(())
}

#[tauri::command]
pub fn sip_make_call(state: State<'_, AppState>, target: String) -> SipResult<CallId> {
    engine(&state)?.make_call(target.trim())
}

#[tauri::command]
pub fn sip_answer(state: State<'_, AppState>, id: CallId) -> SipResult<()> {
    engine(&state)?.answer(id)
}

#[tauri::command]
pub fn sip_hangup(state: State<'_, AppState>, id: CallId) -> SipResult<()> {
    engine(&state)?.hangup(id)
}

#[tauri::command]
pub fn sip_set_hold(state: State<'_, AppState>, id: CallId, hold: bool) -> SipResult<()> {
    engine(&state)?.set_hold(id, hold)
}

#[tauri::command]
pub fn sip_send_dtmf(state: State<'_, AppState>, id: CallId, digits: String) -> SipResult<()> {
    engine(&state)?.send_dtmf(id, &digits)
}

#[tauri::command]
pub fn set_dnd(state: State<'_, AppState>, enabled: bool) -> SipResult<()> {
    engine(&state)?.set_dnd(enabled);
    Ok(())
}

#[tauri::command]
pub fn set_auto_answer(state: State<'_, AppState>, enabled: bool) -> SipResult<()> {
    engine(&state)?.set_auto_answer(enabled);
    Ok(())
}

/// Blind transfer of call `id` to a number or SIP address.
#[tauri::command]
pub fn sip_transfer(state: State<'_, AppState>, id: CallId, target: String) -> SipResult<()> {
    engine(&state)?.transfer(id, target.trim())
}

/// Attended transfer: connects the far ends of calls `id` and `to`.
#[tauri::command]
pub fn sip_transfer_to_call(state: State<'_, AppState>, id: CallId, to: CallId) -> SipResult<()> {
    engine(&state)?.transfer_to_call(id, to)
}

#[tauri::command]
pub fn sip_set_conference(state: State<'_, AppState>, enabled: bool) -> SipResult<()> {
    engine(&state)?.set_conference(enabled)
}

/// Where call recordings are saved: `Documents\Talk SIP Recordings`.
fn recordings_dir(app: &AppHandle) -> SipResult<PathBuf> {
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().app_data_dir())
        .map_err(|e| e.to_string())?;
    let dir = base.join("Talk SIP Recordings");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Starts recording the current calls. `name` becomes the file name, minus
/// anything a file name cannot hold. Returns the file's path.
#[tauri::command]
pub fn recording_start(
    app: AppHandle,
    state: State<'_, AppState>,
    name: String,
) -> SipResult<String> {
    let name: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || " -_+@.".contains(*c))
        .take(80)
        .collect();
    let name = name.trim_matches([' ', '.']);
    let name = if name.is_empty() { "call" } else { name };
    let path = recordings_dir(&app)?.join(format!("{name}.wav"));
    engine(&state)?.start_recording(&path)?;
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn recording_stop(state: State<'_, AppState>) -> SipResult<()> {
    engine(&state)?.stop_recording();
    Ok(())
}

/// Opens the recordings folder in the file manager.
#[tauri::command]
pub fn recordings_open(app: AppHandle) -> SipResult<()> {
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(recordings_dir(&app)?)
        .spawn()
        .map(drop)
        .map_err(|e| format!("Could not open the recordings folder: {e}"))
}

/// Silences the microphone without touching the saved volume.
#[tauri::command]
pub fn set_mute(state: State<'_, AppState>, muted: bool) -> SipResult<()> {
    state.muted.store(muted, Ordering::Relaxed);
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    let mic = if muted { 0.0 } else { settings.mic_volume };
    engine(&state)?.set_levels(mic, settings.speaker_volume);
    Ok(())
}

#[tauri::command]
pub fn audio_devices(state: State<'_, AppState>) -> SipResult<Vec<AudioDevice>> {
    Ok(engine(&state)?.audio_devices())
}

#[tauri::command]
pub fn codecs(state: State<'_, AppState>) -> SipResult<Vec<Codec>> {
    Ok(engine(&state)?.codecs())
}

#[tauri::command]
pub fn settings_get(app: AppHandle, state: State<'_, AppState>) -> SipResult<Settings> {
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    // In the Store build Windows owns both of these.
    let packaged = crate::store::is_packaged();
    settings.run_at_startup = !packaged && app.autolaunch().is_enabled().unwrap_or(false);
    settings.handle_links = !packaged && links::is_registered();
    Ok(settings)
}

/// Saves `settings` and applies everything that can change while running.
fn apply_settings(app: &AppHandle, state: &AppState, settings: Settings) -> SipResult<()> {
    storage::save(app, SETTINGS_FILE, &settings)?;
    *state.settings.lock().map_err(|e| e.to_string())? = settings.clone();

    if let Some(window) = app.get_webview_window("main") {
        window
            .set_always_on_top(settings.always_on_top)
            .map_err(|e| e.to_string())?;
    }

    let autolaunch = app.autolaunch();
    let packaged = crate::store::is_packaged();
    if !packaged && autolaunch.is_enabled().unwrap_or(false) != settings.run_at_startup {
        let result = if settings.run_at_startup {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        result.map_err(|e| format!("Could not change the startup setting: {e}"))?;
    }
    if !packaged && links::is_registered() != settings.handle_links {
        links::set_registered(settings.handle_links)?;
    }

    let muted = state.muted.load(Ordering::Relaxed);
    let mut engine = state
        .engine
        .lock()
        .map_err(|_| "SIP engine is unavailable".to_string())?;
    sync_buddies(app, engine.as_mut(), &settings);
    apply_network(engine.as_mut(), &settings)?;
    apply_audio(engine.as_mut(), &settings, muted)
}

/// Watches the saved contacts' online status, if that is switched on.
pub fn sync_buddies(app: &AppHandle, engine: &mut dyn SipEngine, settings: &Settings) {
    let targets: Vec<String> = if settings.presence {
        storage::load::<Vec<Contact>>(app, CONTACTS_FILE)
            .unwrap_or_default()
            .into_iter()
            .map(|contact| contact.number)
            .collect()
    } else {
        Vec::new()
    };
    engine.set_buddies(&targets);
}

/// Saves the settings and applies them immediately.
#[tauri::command]
pub fn settings_set(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> SipResult<()> {
    apply_settings(&app, &state, settings)
}

/// The number from a phone link the app was started with, once.
#[tauri::command]
pub fn pending_dial_take(state: State<'_, AppState>) -> Option<String> {
    state.ui_ready.store(true, Ordering::Relaxed);
    state.pending_dial.lock().ok()?.take()
}

/// Settings, contacts and the accounts (never their passwords) in one file.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Backup {
    app: String,
    version: u32,
    #[serde(default)]
    settings: Option<Settings>,
    /// Written by versions that had a single account.
    #[serde(default, skip_serializing)]
    account: Option<AccountConfig>,
    #[serde(default)]
    accounts: Vec<AccountConfig>,
    #[serde(default)]
    contacts: Vec<Contact>,
}

const BACKUP_APP: &str = "Talk SIP";

/// Writes a backup to a file the user chooses. Returns its path, or `None`
/// when cancelled.
#[tauri::command(async)]
pub fn export_data(app: AppHandle, state: State<'_, AppState>) -> SipResult<Option<String>> {
    let Some(file) = app
        .dialog()
        .file()
        .set_title("Export Talk SIP settings")
        .set_file_name("talk-sip-backup.json")
        .add_filter("Talk SIP backup", &["json"])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let backup = Backup {
        app: BACKUP_APP.into(),
        version: 1,
        settings: Some(state.settings.lock().map_err(|e| e.to_string())?.clone()),
        account: None,
        accounts: storage::load_accounts(&app),
        contacts: storage::load(&app, CONTACTS_FILE).unwrap_or_default(),
    };
    let text = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("Could not write the file: {e}"))?;
    Ok(Some(path.to_string_lossy().into_owned()))
}

#[derive(serde::Serialize)]
pub struct ImportSummary {
    /// Contacts added or updated.
    contacts: usize,
    /// Accounts added or updated.
    accounts: usize,
    settings: bool,
}

/// Reads a backup the user chooses. Contacts are merged by number and
/// accounts by address; settings are replaced. Passwords are not in the
/// file, so a newly imported account needs its password typed once. `None`
/// when cancelled.
#[tauri::command(async)]
pub fn import_data(app: AppHandle, state: State<'_, AppState>) -> SipResult<Option<ImportSummary>> {
    let Some(file) = app
        .dialog()
        .file()
        .set_title("Import Talk SIP settings")
        .add_filter("Talk SIP backup", &["json"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("Could not read the file: {e}"))?;
    let backup: Backup = serde_json::from_str(&text)
        .ok()
        .filter(|b: &Backup| b.app == BACKUP_APP)
        .ok_or("That file is not a Talk SIP backup")?;

    let mut contacts: Vec<Contact> = storage::load(&app, CONTACTS_FILE).unwrap_or_default();
    let mut changed = 0;
    for incoming in backup.contacts {
        match contacts.iter_mut().find(|c| c.number == incoming.number) {
            Some(existing) if *existing == incoming => {}
            Some(existing) => {
                *existing = incoming;
                changed += 1;
            }
            None => {
                contacts.push(incoming);
                changed += 1;
            }
        }
    }
    storage::save(&app, CONTACTS_FILE, &contacts)?;

    let mut accounts = storage::load_accounts(&app);
    let mut imported_accounts = 0;
    for incoming in backup.accounts.into_iter().chain(backup.account) {
        match accounts.iter().position(|a| a.aor() == incoming.aor()) {
            Some(existing) => accounts[existing] = incoming,
            None if accounts.len() >= storage::MAX_ACCOUNTS => continue,
            None => accounts.push(incoming),
        }
        imported_accounts += 1;
    }
    if imported_accounts > 0 {
        storage::save_accounts(&app, &accounts)?;
    }

    let settings = backup.settings.is_some();
    if let Some(mut imported) = backup.settings {
        // These describe this computer, not the one the backup came from.
        let current = state.settings.lock().map_err(|e| e.to_string())?.clone();
        imported.run_at_startup = current.run_at_startup;
        imported.handle_links = links::is_registered();
        apply_settings(&app, &state, imported)?;
    }
    Ok(Some(ImportSummary {
        contacts: changed,
        accounts: imported_accounts,
        settings,
    }))
}

/// Finished calls, newest first.
#[tauri::command]
pub fn call_log_get(app: AppHandle) -> Vec<CallRecord> {
    storage::load(&app, CALL_LOG_FILE).unwrap_or_default()
}

#[tauri::command]
pub fn call_log_clear(app: AppHandle) -> SipResult<()> {
    storage::remove(&app, CALL_LOG_FILE)
}

#[tauri::command]
pub fn contacts_get(app: AppHandle) -> Vec<Contact> {
    storage::load(&app, CONTACTS_FILE).unwrap_or_default()
}

/// Replaces the whole contact list.
#[tauri::command]
pub fn contacts_set(
    app: AppHandle,
    state: State<'_, AppState>,
    contacts: Vec<Contact>,
) -> SipResult<()> {
    storage::save(&app, CONTACTS_FILE, &contacts)?;
    let settings = state.settings.lock().map_err(|e| e.to_string())?.clone();
    sync_buddies(&app, engine(&state)?.as_mut(), &settings);
    Ok(())
}

/// Every saved chat message, oldest first.
#[tauri::command]
pub fn messages_get(app: AppHandle) -> Vec<ChatMessage> {
    storage::load(&app, MESSAGES_FILE).unwrap_or_default()
}

/// Sends a text message and saves it. A later refusal by the server arrives
/// as a `messagefailed` event.
#[tauri::command]
pub fn message_send(
    app: AppHandle,
    state: State<'_, AppState>,
    peer: String,
    text: String,
) -> SipResult<ChatMessage> {
    let (peer, text) = (peer.trim().to_string(), text.trim().to_string());
    if peer.is_empty() || text.is_empty() {
        return Err("Nothing to send".into());
    }
    engine(&state)?.send_message(&peer, &text)?;
    let message = ChatMessage::now(peer, true, text);
    storage::append_message(&app, &message)?;
    Ok(message)
}

/// Deletes the conversation with `peer`.
#[tauri::command]
pub fn messages_clear(app: AppHandle, peer: String) -> SipResult<()> {
    let mut all: Vec<ChatMessage> = storage::load(&app, MESSAGES_FILE).unwrap_or_default();
    all.retain(|m| m.peer != peer);
    storage::save(&app, MESSAGES_FILE, &all)
}

/// Lets the user choose a WAV file to ring with. Async so the dialog does
/// not block the main thread; `None` when cancelled.
#[tauri::command(async)]
pub fn ringtone_pick(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .set_title("Choose a ringtone")
        .add_filter("WAV audio", &["wav"])
        .blocking_pick_file()
        .and_then(|file| file.into_path().ok())
        .map(|path| path.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn exit_app(app: AppHandle) {
    app.exit(0);
}
