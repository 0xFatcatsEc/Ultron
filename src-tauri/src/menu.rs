use tauri::{
    menu::{MenuBuilder, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder},
    App, AppHandle, Emitter, Manager, Runtime,
};

use crate::{quit_app, show_main_window, toggle_quick_panel};

pub const MENU_ACTION_EVENT: &str = "menu-action";

pub fn action_for_menu_id(id: &str) -> Option<&'static str> {
    match id {
        "new-session" => Some("new-session"),
        "open-note" => Some("open-note"),
        "save-transcript" => Some("save-transcript"),
        "command-palette" => Some("command-palette"),
        "toggle-theme" => Some("toggle-theme"),
        "focus-composer" => Some("focus-composer"),
        "push-to-talk" => Some("push-to-talk"),
        "toggle-wake-word" => Some("toggle-wake-word"),
        "toggle-mute" => Some("toggle-mute"),
        "stop-speaking" => Some("stop-speaking"),
        "open-guard" => Some("open-guard"),
        "emergency-stop" => Some("emergency-stop"),
        "about-ultron" => Some("about"),
        "check-updates" => Some("check-updates"),
        "privacy" => Some("privacy"),
        "shell-help" => Some("help"),
        _ => None,
    }
}

pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        "quit-ultron" => {
            quit_app(app);
        }
        "close-to-tray" => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.hide();
            }
        }
        "quick-panel" => {
            toggle_quick_panel(app);
        }
        "emergency-stop" => {
            let _ = app.emit(MENU_ACTION_EVENT, "emergency-stop");
        }
        _ => {
            if let Some(action) = action_for_menu_id(id) {
                if action == "stop-speaking" {
                    let _ = app.emit(MENU_ACTION_EVENT, action);
                } else {
                    show_main_window(app);
                    let _ = app.emit(MENU_ACTION_EVENT, action);
                }
            }
        }
    }
}

pub fn install<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let new_session = MenuItemBuilder::with_id("new-session", "New Session")
        .accelerator("CmdOrCtrl+N")
        .build(app)?;
    let open_note = MenuItemBuilder::with_id("open-note", "Open Note…")
        .accelerator("CmdOrCtrl+O")
        .build(app)?;
    let save_transcript = MenuItemBuilder::with_id("save-transcript", "Save Transcript…")
        .accelerator("CmdOrCtrl+S")
        .build(app)?;
    let close_to_tray = MenuItemBuilder::with_id("close-to-tray", "Close to Tray")
        .accelerator("CmdOrCtrl+W")
        .build(app)?;

    let mut file_menu = SubmenuBuilder::new(app, "File")
        .item(&new_session)
        .item(&open_note)
        .item(&save_transcript)
        .separator()
        .item(&close_to_tray);

    if !cfg!(target_os = "macos") {
        let quit = MenuItemBuilder::with_id("quit-ultron", "Quit Ultron")
            .accelerator("CmdOrCtrl+Q")
            .build(app)?;
        file_menu = file_menu.separator().item(&quit);
    }
    let file_menu = file_menu.build()?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;

    let command_palette = MenuItemBuilder::with_id("command-palette", "Command Palette…")
        .accelerator("CmdOrCtrl+K")
        .build(app)?;
    let toggle_theme = MenuItemBuilder::with_id("toggle-theme", "Toggle Appearance")
        .accelerator("CmdOrCtrl+Shift+D")
        .build(app)?;
    let focus_composer = MenuItemBuilder::with_id("focus-composer", "Focus Composer")
        .accelerator("CmdOrCtrl+L")
        .build(app)?;
    let zoom_in = PredefinedMenuItem::zoom_in(app, Some("Zoom In"))?;
    let zoom_out = PredefinedMenuItem::zoom_out(app, Some("Zoom Out"))?;
    let fullscreen = PredefinedMenuItem::fullscreen(app, Some("Toggle Fullscreen"))?;

    let view_menu = SubmenuBuilder::new(app, "View")
        .item(&command_palette)
        .item(&toggle_theme)
        .item(&focus_composer)
        .separator()
        .item(&fullscreen)
        .separator()
        .item(&zoom_in)
        .item(&zoom_out)
        .build()?;

    let push_to_talk = MenuItemBuilder::with_id("push-to-talk", "Push to Talk")
        .accelerator("CmdOrCtrl+Shift+V")
        .build(app)?;
    let toggle_wake_word = MenuItemBuilder::with_id("toggle-wake-word", "Toggle Wake Word").build(app)?;
    let toggle_mute = MenuItemBuilder::with_id("toggle-mute", "Mute Voice")
        .accelerator("CmdOrCtrl+Shift+U")
        .build(app)?;
    let stop_speaking = MenuItemBuilder::with_id("stop-speaking", "Stop Speaking")
        .accelerator("CmdOrCtrl+Shift+X")
        .build(app)?;
    let quick_panel = MenuItemBuilder::with_id("quick-panel", "Quick Panel").build(app)?;
    let voice_menu = SubmenuBuilder::new(app, "Voice")
        .item(&push_to_talk)
        .item(&toggle_wake_word)
        .item(&toggle_mute)
        .item(&stop_speaking)
        .separator()
        .item(&quick_panel)
        .build()?;

    let open_guard = MenuItemBuilder::with_id("open-guard", "Guarded Actions…")
        .accelerator("CmdOrCtrl+Shift+G")
        .build(app)?;
    let emergency_stop = MenuItemBuilder::with_id("emergency-stop", "Emergency Stop")
        .accelerator("CmdOrCtrl+Shift+Backspace")
        .build(app)?;
    let guard_menu = SubmenuBuilder::new(app, "Guard")
        .item(&open_guard)
        .separator()
        .item(&emergency_stop)
        .build()?;

    let minimize = PredefinedMenuItem::minimize(app, Some("Minimize"))?;
    let maximize = PredefinedMenuItem::maximize(app, Some("Maximize"))?;
    let window_menu = SubmenuBuilder::new(app, "Window")
        .item(&minimize)
        .item(&maximize)
        .build()?;

    let about = MenuItemBuilder::with_id("about-ultron", "About Ultron")
        .accelerator("F1")
        .build(app)?;
    let check_updates = MenuItemBuilder::with_id("check-updates", "Check for Updates…").build(app)?;
    let privacy = MenuItemBuilder::with_id("privacy", "Privacy…").build(app)?;
    let shell_help = MenuItemBuilder::with_id("shell-help", "Shell Commands").build(app)?;

    let (app_menu, help_menu) = if cfg!(target_os = "macos") {
        let app_menu = SubmenuBuilder::new(app, "Ultron")
            .item(&about)
            .item(&check_updates)
            .separator()
            .services()
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit_with_text("Quit Ultron")
            .build()?;
        let help_menu = SubmenuBuilder::new(app, "Help")
            .item(&privacy)
            .item(&shell_help)
            .build()?;
        (Some(app_menu), help_menu)
    } else {
        let help_menu = SubmenuBuilder::new(app, "Help")
            .item(&about)
            .item(&check_updates)
            .item(&privacy)
            .item(&shell_help)
            .build()?;
        (None, help_menu)
    };

    let mut root = MenuBuilder::new(app);
    if let Some(app_menu) = &app_menu {
        root = root.item(app_menu);
    }
    let menu = root
        .items(&[
            &file_menu,
            &edit_menu,
            &view_menu,
            &voice_menu,
            &guard_menu,
            &window_menu,
            &help_menu,
        ])
        .build()?;
    app.set_menu(menu)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_menu_ids_map_to_frontend_actions() {
        assert_eq!(action_for_menu_id("new-session"), Some("new-session"));
        assert_eq!(action_for_menu_id("open-note"), Some("open-note"));
        assert_eq!(action_for_menu_id("save-transcript"), Some("save-transcript"));
        assert_eq!(
            action_for_menu_id("command-palette"),
            Some("command-palette")
        );
        assert_eq!(action_for_menu_id("toggle-theme"), Some("toggle-theme"));
        assert_eq!(
            action_for_menu_id("focus-composer"),
            Some("focus-composer")
        );
        assert_eq!(action_for_menu_id("push-to-talk"), Some("push-to-talk"));
        assert_eq!(
            action_for_menu_id("toggle-wake-word"),
            Some("toggle-wake-word")
        );
        assert_eq!(action_for_menu_id("toggle-mute"), Some("toggle-mute"));
        assert_eq!(action_for_menu_id("stop-speaking"), Some("stop-speaking"));
        assert_eq!(action_for_menu_id("open-guard"), Some("open-guard"));
        assert_eq!(action_for_menu_id("emergency-stop"), Some("emergency-stop"));
        assert_eq!(action_for_menu_id("quick-panel"), None);
        assert_eq!(action_for_menu_id("about-ultron"), Some("about"));
        assert_eq!(action_for_menu_id("check-updates"), Some("check-updates"));
        assert_eq!(action_for_menu_id("privacy"), Some("privacy"));
        assert_eq!(action_for_menu_id("shell-help"), Some("help"));
        assert_eq!(action_for_menu_id("quit-ultron"), None);
        assert_eq!(action_for_menu_id("unknown"), None);
    }
}
