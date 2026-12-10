//! Self-update from GitHub releases. Downloads are verified against the
//! public key in `tauri.conf.json` before anything is installed.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[derive(Serialize)]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

fn describe(error: tauri_plugin_updater::Error) -> String {
    format!("Could not check for updates: {error}")
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// The newer version on offer, if there is one.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    // The Microsoft Store updates its own copies.
    if crate::store::is_packaged() {
        return Ok(None);
    }
    let update = app
        .updater()
        .map_err(describe)?
        .check()
        .await
        .map_err(describe)?;
    Ok(update.map(|update| UpdateInfo {
        version: update.version.clone(),
        notes: update.body.clone(),
    }))
}

/// Downloads the new version, runs its installer and restarts into it.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    if crate::store::is_packaged() {
        return Err("This copy is updated by the Microsoft Store".into());
    }
    let update = app
        .updater()
        .map_err(describe)?
        .check()
        .await
        .map_err(describe)?
        .ok_or("Talk SIP is already up to date")?;
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| format!("The update could not be installed: {e}"))?;
    app.restart()
}
