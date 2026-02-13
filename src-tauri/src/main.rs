#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod config;
mod models;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager, State};

use crate::adb::{ExtractMethod, InstallMethod};
use crate::models::{AdbInfo, DownloadResult, ExtractResult, InstallResult, Settings};

struct AppState {
    settings: Mutex<Settings>,
}

fn parse_extract_method(method: &str) -> ExtractMethod {
    match method {
        "pull" => ExtractMethod::Pull,
        "exec-out" => ExtractMethod::ExecOut,
        "shell-cat" => ExtractMethod::ShellCat,
        _ => ExtractMethod::Auto,
    }
}

fn parse_install_method(method: &str) -> InstallMethod {
    match method {
        "adb-install" => InstallMethod::AdbInstall,
        "push-pm" => InstallMethod::PushPm,
        _ => InstallMethod::Auto,
    }
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Result<Settings, String> {
    Ok(state.settings.lock().map_err(|_| "Settings lock error".to_string())?.clone())
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<AppState>, settings: Settings) -> Result<Settings, String> {
    let mut guard = state
        .settings
        .lock()
        .map_err(|_| "Settings lock error".to_string())?;
    *guard = settings.clone();
    config::save_settings(&app, &settings)?;
    Ok(settings)
}

#[tauri::command]
fn validate_adb(adb_path: String, serial: Option<String>) -> Result<AdbInfo, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::adb_info(&adb_path, serial.as_deref())
}

#[tauri::command]
fn list_devices(adb_path: String) -> Result<Vec<models::Device>, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::list_devices(&adb_path)
}

#[tauri::command]
fn list_packages(adb_path: String, serial: String) -> Result<Vec<String>, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::list_packages(&adb_path, &serial)
}

#[tauri::command]
fn get_apk_paths(adb_path: String, serial: String, package: String) -> Result<Vec<String>, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::apk_paths(&adb_path, &serial, &package)
}

#[tauri::command]
fn extract_apks(
    adb_path: String,
    serial: String,
    package: String,
    output_dir: String,
    method: String,
) -> Result<ExtractResult, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    let output_path = PathBuf::from(output_dir);
    adb::extract_apks(&adb_path, &serial, &package, &output_path, parse_extract_method(&method))
}

#[tauri::command]
fn install_apks(
    adb_path: String,
    serial: String,
    files: Vec<String>,
    replace: bool,
    method: String,
) -> Result<InstallResult, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::install_apks(&adb_path, &serial, &files, replace, parse_install_method(&method))
}

#[tauri::command]
fn download_platform_tools(dest_dir: String) -> Result<DownloadResult, String> {
    let path = PathBuf::from(dest_dir);
    adb::download_platform_tools(&path)
}

#[tauri::command]
fn bundle_apks(package: String, files: Vec<String>, output_dir: String) -> Result<String, String> {
    let path = PathBuf::from(output_dir);
    adb::bundle_apks(&package, &files, &path)
}

#[tauri::command]
fn is_package_installed(adb_path: String, serial: String, package: String) -> Result<bool, String> {
    if adb_path.trim().is_empty() {
        return Err("ADB path is required".to_string());
    }
    adb::is_package_installed(&adb_path, &serial, &package)
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            settings: Mutex::new(Settings::default()),
        })
        .setup(|app| {
            if let Ok(settings) = config::load_settings(&app.handle()) {
                let state: State<AppState> = app.state();
                if let Ok(mut guard) = state.settings.lock() {
                    *guard = settings;
                    drop(guard);
                }
                drop(state);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            validate_adb,
            list_devices,
            list_packages,
            get_apk_paths,
            extract_apks,
            install_apks,
            download_platform_tools,
            is_package_installed,
            bundle_apks
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
