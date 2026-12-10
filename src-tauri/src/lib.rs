mod commands;
mod history;
mod links;
mod net;
mod sip;
mod state;
mod storage;
mod store;
mod update;

use std::sync::{Arc, Mutex};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, UserAttentionType, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;

use history::{CallRecord, CallTracker, MAX_RECORDS};
use sip::{CallState, EventSink, SipEngine, SipEvent};
use state::AppState;
use storage::{CALL_LOG_FILE, ChatMessage, SETTINGS_FILE, Settings};

/// Name of the event the UI listens on for registration and call updates.
const SIP_EVENT: &str = "sip-event";
/// Tells the UI a call was added to the log; the payload is the new record.
const CALL_LOGGED_EVENT: &str = "call-logged";
/// A text message arrived; the payload is the saved `ChatMessage`.
const CHAT_EVENT: &str = "chat-message";
/// A phone link was opened while running; the payload is what to dial.
const DIAL_EVENT: &str = "dial-request";
/// Passed by the autostart entry so a login launch starts in the tray.
const MINIMIZED_ARG: &str = "--minimized";

#[cfg(has_pjsip)]
fn create_engine(sink: EventSink, verify_tls: bool) -> sip::SipResult<Box<dyn SipEngine>> {
    Ok(Box::new(sip::pjsip::PjsipEngine::start(
        sink, false, verify_tls,
    )?))
}

#[cfg(not(has_pjsip))]
fn create_engine(sink: EventSink, _verify_tls: bool) -> sip::SipResult<Box<dyn SipEngine>> {
    Ok(Box::new(sip::mock::MockEngine::new(sink)))
}

/// Adds a finished call to the saved log and tells the UI.
fn log_call(app: &AppHandle, record: CallRecord) {
    let mut log: Vec<CallRecord> = storage::load(app, CALL_LOG_FILE).unwrap_or_default();
    log.insert(0, record.clone());
    log.truncate(MAX_RECORDS);
    if let Err(e) = storage::save(app, CALL_LOG_FILE, &log) {
        eprintln!("could not save the call log: {e}");
    }
    let _ = app.emit(CALL_LOGGED_EVENT, record);
}

/// Puts the dialer in front of everything for an incoming call. Windows may
/// refuse to hand focus to a background app, so the window is also pinned
/// on top while it rings and the taskbar button flashes.
fn alert_incoming(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_always_on_top(true);
        let _ = window.set_focus();
        let _ = window.request_user_attention(Some(UserAttentionType::Critical));
    }
}

/// Undoes the pinning of [`alert_incoming`] once the call is answered or over.
fn settle_window(app: &AppHandle) {
    let (Some(window), Some(state)) = (app.get_webview_window("main"), app.try_state::<AppState>())
    else {
        return;
    };
    let pinned = state.settings.lock().is_ok_and(|s| s.always_on_top);
    let _ = window.set_always_on_top(pinned);
    let _ = window.request_user_attention(None);
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// macOS delivers a clicked phone link as an event, which can arrive before
/// the app has finished starting; it waits here until `setup` collects it.
#[cfg(target_os = "macos")]
static EARLY_LINK: Mutex<Option<String>> = Mutex::new(None);

/// Hands a clicked phone link to the UI, or keeps it for the UI to collect
/// when it is not up yet.
#[cfg(target_os = "macos")]
fn open_links(app: &AppHandle, urls: &[tauri::Url]) {
    use std::sync::atomic::Ordering;

    let Some(target) = urls
        .iter()
        .find_map(|url| links::parse_dial_link(url.as_str()))
    else {
        return;
    };
    match app.try_state::<AppState>() {
        Some(state) if state.ui_ready.load(Ordering::Relaxed) => {
            show_main_window(app);
            let _ = app.emit(DIAL_EVENT, target);
        }
        Some(state) => {
            if let Ok(mut pending) = state.pending_dial.lock() {
                *pending = Some(target);
            }
        }
        None => {
            if let Ok(mut early) = EARLY_LINK.lock() {
                *early = Some(target);
            }
        }
    }
}

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Talk SIP", true, None::<&str>)?;
    let exit = MenuItem::with_id(app, "exit", "Exit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &exit])?;

    let mut tray = TrayIconBuilder::new()
        .tooltip("Talk SIP")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => show_main_window(app),
            "exit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

pub fn run() {
    tauri::Builder::default()
        // Must be first: a second launch only raises the running window, since
        // two instances would fight over the SIP account.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            show_main_window(app);
            // The second launch may have been the system opening a phone link.
            if let Some(target) = args.iter().find_map(|arg| links::parse_dial_link(arg)) {
                let _ = app.emit(DIAL_EVENT, target);
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![MINIMIZED_ARG]),
        ))
        .setup(|app| {
            let handle = app.handle().clone();
            let tracker = Mutex::new(CallTracker::default());
            let sink: EventSink = Arc::new(move |event| {
                if let SipEvent::Message { remote, text } = event {
                    let message = ChatMessage::now(remote, false, text);
                    if let Err(e) = storage::append_message(&handle, &message) {
                        eprintln!("could not save a message: {e}");
                    }
                    let _ = handle.emit(CHAT_EVENT, message);
                    return;
                }
                let finished = tracker.lock().ok().and_then(|mut t| t.on_event(&event));
                if let Some(record) = finished {
                    log_call(&handle, record);
                }
                // Bring the dialer forward so an incoming call can be answered,
                // even when the window was closed to the tray.
                if let SipEvent::Call { state, .. } = &event {
                    if matches!(state, CallState::Incoming) {
                        alert_incoming(&handle);
                    } else {
                        settle_window(&handle);
                    }
                }
                let _ = handle.emit(SIP_EVENT, event);
            });

            let settings: Settings = storage::load(app.handle(), SETTINGS_FILE).unwrap_or_default();
            let mut engine = create_engine(sink, settings.verify_tls)?;
            if let Err(e) = commands::apply_network(engine.as_mut(), &settings) {
                eprintln!("could not apply network settings: {e}");
            }
            // A device that has since been unplugged must not stop the app.
            if let Err(e) = commands::apply_audio(engine.as_mut(), &settings, false) {
                eprintln!("could not apply audio settings: {e}");
            }

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_always_on_top(settings.always_on_top);
                if !std::env::args().any(|arg| arg == MINIMIZED_ARG) {
                    let _ = window.show();
                }
            }
            let state = AppState::new(engine, settings);
            if let Ok(mut pending) = state.pending_dial.lock() {
                *pending = std::env::args()
                    .skip(1)
                    .find_map(|arg| links::parse_dial_link(&arg));
            }
            #[cfg(target_os = "macos")]
            if let (Ok(mut pending), Ok(mut early)) = (state.pending_dial.lock(), EARLY_LINK.lock())
                && early.is_some()
            {
                *pending = early.take();
            }
            app.manage(state);
            build_tray(app.handle())?;
            Ok(())
        })
        // Closing the window keeps the phone running in the tray.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::accounts_get,
            commands::account_set_default,
            commands::account_remove,
            commands::sip_register,
            commands::sip_unregister,
            commands::sip_make_call,
            commands::sip_answer,
            commands::sip_hangup,
            commands::sip_set_hold,
            commands::sip_send_dtmf,
            commands::sip_transfer,
            commands::sip_transfer_to_call,
            commands::sip_set_conference,
            commands::recording_start,
            commands::recording_stop,
            commands::recordings_open,
            commands::set_dnd,
            commands::set_auto_answer,
            commands::set_mute,
            commands::audio_devices,
            commands::codecs,
            commands::settings_get,
            commands::settings_set,
            commands::call_log_get,
            commands::call_log_clear,
            commands::contacts_get,
            commands::contacts_set,
            commands::messages_get,
            commands::message_send,
            commands::messages_clear,
            commands::ringtone_pick,
            commands::pending_dial_take,
            commands::export_data,
            commands::import_data,
            commands::exit_app,
            net::net_probe,
            store::is_store_app,
            update::app_version,
            update::update_check,
            update::update_install,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Talk SIP")
        .run(|app, event| match event {
            RunEvent::Exit => {
                if let Ok(mut engine) = app.state::<AppState>().engine.lock() {
                    engine.shutdown();
                }
            }
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } => open_links(app, &urls),
            // Clicking the Dock icon brings back a window closed to the tray.
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => show_main_window(app),
            _ => {}
        });
}
