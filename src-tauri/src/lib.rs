pub mod approval;
pub mod chat;
pub mod conversations;
pub mod crash;
pub mod guard;
pub mod menu;
pub mod providers;
pub mod shell;
pub mod state;
pub mod store;
pub mod tray;
pub mod update;
pub mod voice;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, Runtime, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub struct QuitFlag(pub AtomicBool);
pub struct TrayAvailable(pub AtomicBool);

pub fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn quit_app<R: Runtime>(app: &AppHandle<R>) {
    app.state::<QuitFlag>().0.store(true, Ordering::SeqCst);
    app.exit(0);
}

pub fn toggle_quick_panel<R: Runtime>(app: &AppHandle<R>) -> bool {
    let Some(window) = app.get_webview_window("orb") else {
        return false;
    };
    let visible = window.is_visible().unwrap_or(false);
    if visible {
        let _ = window.hide();
        false
    } else {
        let _ = window.show();
        let _ = window.set_focus();
        true
    }
}

pub fn run() {
    let builder = tauri::Builder::default();

    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
        show_main_window(app);
    }));

    builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_quick_panel(app);
                    }
                })
                .build(),
        )
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::all()
                        & !tauri_plugin_window_state::StateFlags::VISIBLE,
                )
                .build(),
        )
        .manage(QuitFlag(AtomicBool::new(false)))
        .manage(TrayAvailable(AtomicBool::new(false)))
        .manage(state::AppState::new())
        .invoke_handler(shell::handler())
        .setup(|app| {
            menu::install(app)?;
            if let Err(error) = tray::install(app) {
                eprintln!("Ultron: tray icon unavailable, closing the window will quit ({error})");
            }
            if let Err(error) = app
                .global_shortcut()
                .register("CommandOrControl+Shift+Space")
            {
                eprintln!("Ultron: global quick-panel shortcut unavailable ({error})");
            }
            guard::spawn_reminder_watcher(app.handle().clone());
            let state = app.state::<state::AppState>();
            if let Ok(data_dir) = state.data_dir(app.handle()) {
                crash::install_panic_hook(data_dir);
            }
            Ok(())
        })
        .on_menu_event(|app, event| menu::handle_menu_event(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                let quitting = app.state::<QuitFlag>().0.load(Ordering::SeqCst);
                let tray_available = app.state::<TrayAvailable>().0.load(Ordering::SeqCst);
                if tray_available && !quitting {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("failed to run Ultron");
}
