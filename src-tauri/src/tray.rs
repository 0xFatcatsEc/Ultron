use tauri::{
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, Emitter, Manager, Runtime,
};

use crate::{
    menu::MENU_ACTION_EVENT, quit_app, show_main_window, toggle_quick_panel, TrayAvailable,
};

pub fn install<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let show = MenuItemBuilder::with_id("tray-show", "Show Ultron")
        .accelerator("CmdOrCtrl+Shift+O")
        .build(app)?;
    let new_session = MenuItemBuilder::with_id("tray-new", "New Session").build(app)?;
    let quick_panel = MenuItemBuilder::with_id("tray-quick-panel", "Quick Panel").build(app)?;
    let push_to_talk = MenuItemBuilder::with_id("tray-push-to-talk", "Push to Talk").build(app)?;
    let stop_speaking = MenuItemBuilder::with_id("tray-stop-speaking", "Stop Speaking").build(app)?;
    let emergency_stop = MenuItemBuilder::with_id("tray-emergency-stop", "Emergency Stop").build(app)?;
    let quit = MenuItemBuilder::with_id("tray-quit", "Quit Ultron").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&show)
        .item(&new_session)
        .item(&quick_panel)
        .item(&push_to_talk)
        .item(&stop_speaking)
        .item(&emergency_stop)
        .separator()
        .item(&quit)
        .build()?;

    let mut builder = TrayIconBuilder::with_id("ultron-tray")
        .tooltip("Ultron — Command Deck")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "tray-show" => show_main_window(app),
            "tray-new" => {
                show_main_window(app);
                let _ = app.emit(MENU_ACTION_EVENT, "new-session");
            }
            "tray-quick-panel" => {
                toggle_quick_panel(app);
            }
            "tray-push-to-talk" => {
                show_main_window(app);
                let _ = app.emit(MENU_ACTION_EVENT, "push-to-talk");
            }
            "tray-stop-speaking" => {
                let _ = app.emit(MENU_ACTION_EVENT, "stop-speaking");
            }
            "tray-emergency-stop" => {
                let _ = app.emit(MENU_ACTION_EVENT, "emergency-stop");
            }
            "tray-quit" => quit_app(app),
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
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    app.state::<TrayAvailable>()
        .0
        .store(true, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}
