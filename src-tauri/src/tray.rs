use std::sync::OnceLock;

use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};
use tauri_plugin_autostart::ManagerExt;
use tracing::{info, warn};

/// Holds the status MenuItem so it can be updated after tray creation.
static STATUS_ITEM: OnceLock<MenuItem<tauri::Wry>> = OnceLock::new();

/// Build and register the system tray icon with a basic menu.
/// Only called in release builds.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let status_item = MenuItem::with_id(app, "tray-status", "Disconnected", false, None::<&str>)?;
    let open_item = MenuItem::with_id(app, "tray-open", "Open", true, None::<&str>)?;

    let autostart_enabled = app.autolaunch().is_enabled().unwrap_or(false);
    let autostart_item = CheckMenuItem::with_id(
        app,
        "tray-autostart",
        "Start on Login",
        true,
        autostart_enabled,
        None::<&str>,
    )?;

    let quit_item = MenuItem::with_id(app, "tray-quit", "Quit", true, None::<&str>)?;

    let menu = Menu::with_items(
        app,
        &[&status_item, &open_item, &autostart_item, &quit_item],
    )?;

    STATUS_ITEM.set(status_item).ok();

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| tauri::Error::AssetNotFound("default window icon".into()))?;

    TrayIconBuilder::new()
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .tooltip("Print Cloud Client")
        .on_menu_event(|app, event| match event.id.as_ref() {
            "tray-open" => show_main_window(app),
            "tray-autostart" => toggle_autostart(app),
            "tray-quit" => {
                info!("[TRAY] Quit requested");
                app.exit(0);
            }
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
        })
        .build(app)?;

    info!("[TRAY] System tray initialised");
    Ok(())
}

/// Update the connection status label shown in the tray menu.
pub fn update_tray_status(label: &str) {
    if let Some(item) = STATUS_ITEM.get() {
        if let Err(e) = item.set_text(label) {
            warn!("[TRAY] Failed to update status label: {}", e);
        }
    }
}

fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

fn toggle_autostart(app: &AppHandle) {
    let launcher = app.autolaunch();
    match launcher.is_enabled() {
        Ok(true) => {
            if let Err(e) = launcher.disable() {
                warn!("[TRAY] Failed to disable autostart: {}", e);
            } else {
                info!("[TRAY] Autostart disabled");
            }
        }
        Ok(false) => {
            if let Err(e) = launcher.enable() {
                warn!("[TRAY] Failed to enable autostart: {}", e);
            } else {
                info!("[TRAY] Autostart enabled");
            }
        }
        Err(e) => warn!("[TRAY] Failed to read autostart state: {}", e),
    }
}
