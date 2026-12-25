// SPDX-FileCopyrightText: The Foliolight Contributors
// SPDX-License-Identifier: Apache-2.0

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use foliolight_service::{Failure, Host, Service, folders};
use serde_json::Value;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

struct Desktop(AppHandle);

fn real_path(chosen: Option<tauri_plugin_dialog::FilePath>) -> Option<PathBuf> {
    chosen.and_then(|p| p.into_path().ok())
}

impl Host for Desktop {
    fn choose_folder(&self) -> Option<PathBuf> {
        real_path(self.0.dialog().file().blocking_pick_folder())
    }
    fn choose_file(&self) -> Option<PathBuf> {
        real_path(self.0.dialog().file().blocking_pick_file())
    }
    fn choose_save(&self, file_name: &str, folder: Option<&Path>) -> Option<PathBuf> {
        let mut dialog = self.0.dialog().file().set_file_name(file_name);
        if let Some((_, ending)) = file_name.rsplit_once('.') {
            dialog = dialog.add_filter(ending.to_uppercase(), &[ending]);
        }
        if let Some(folder) = folder {
            dialog = dialog.set_directory(folder);
        }
        real_path(dialog.blocking_save_file())
    }
    fn open(&self, path: &Path) -> io::Result<()> {
        tauri_plugin_opener::open_path(path, None::<&str>).map_err(io::Error::other)
    }
    fn reveal(&self, path: &Path) -> io::Result<()> {
        tauri_plugin_opener::reveal_item_in_dir(path).map_err(io::Error::other)
    }
    fn open_page(&self, address: &str) -> io::Result<()> {
        tauri_plugin_opener::open_url(address, None::<&str>).map_err(io::Error::other)
    }
    fn downloads(&self) -> Option<PathBuf> {
        self.0.path().download_dir().ok()
    }
}

/// The only thing the window can call. Every request is checked inside.
#[tauri::command]
async fn call(
    service: State<'_, Arc<Service>>,
    command: String,
    args: Value,
) -> Result<Value, Failure> {
    let service = Arc::clone(&service);
    tauri::async_runtime::spawn_blocking(move || service.call(&command, args))
        .await
        .unwrap_or_else(|_| Err(Failure::new("internal")))
}

/// Without the WebView2 runtime there is no window to show a message in.
fn has_web_view() -> bool {
    if tauri::webview_version().is_ok() {
        return true;
    }
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Foliolight")
        .set_description(
            "Foliolight needs the Microsoft Edge WebView2 runtime, which is not on this \
             computer.\n\nAsk your IT team to install \"WebView2 Runtime\" from Microsoft. \
             Then start Foliolight again.",
        )
        .show();
    false
}

fn is_own_page(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" => url.host_str() == Some("localhost"),
        "http" | "https" => url.host_str() == Some("tauri.localhost"),
        _ => false,
    }
}

/// The path in `--config PATH` or `--config=PATH`.
fn config_argument(mut args: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    while let Some(arg) = args.next() {
        if arg == "--config" {
            return args.next().map(PathBuf::from);
        }
        if let Some(path) = arg.to_str().and_then(|a| a.strip_prefix("--config=")) {
            return Some(PathBuf::from(path));
        }
    }
    None
}

fn main() {
    if !has_web_view() {
        std::process::exit(1);
    }
    let config = config_argument(std::env::args_os().skip(1));
    let program = std::env::current_exe().unwrap_or_default();
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let folders = folders::find(config.as_deref(), &program, &env);
    let started = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![call])
        .setup(move |app| {
            let host = Arc::new(Desktop(app.handle().clone()));
            let webview = folders.webview.clone();
            app.manage(Arc::new(Service::new(host, folders)));
            let mut window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title("Foliolight")
                .inner_size(1280.0, 820.0)
                .min_inner_size(960.0, 640.0)
                .zoom_hotkeys_enabled(true)
                .on_navigation(is_own_page)
                .on_new_window(|_, _| NewWindowResponse::Deny);
            if let Some(folder) = webview {
                window = window.data_directory(folder);
            }
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = started {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Foliolight")
            .set_description(format!("Foliolight could not start.\n\n{error}"))
            .show();
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_ways_to_give_a_settings_path() {
        let read = |args: &[&str]| config_argument(args.iter().map(OsString::from));
        assert_eq!(read(&["--config", "a b"]), Some("a b".into()));
        assert_eq!(read(&["x", "--config=a b"]), Some("a b".into()));
        assert_eq!(read(&["--config"]), None);
        assert_eq!(read(&["a.json"]), None);
    }
}
