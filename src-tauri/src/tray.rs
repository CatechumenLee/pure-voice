use crate::state::{self, State};
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};

const TRAY: &str = "purevoice";
fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    menu.append(&MenuItem::with_id(
        app,
        "settings",
        "打开设置",
        true,
        None::<&str>,
    )?)?;
    let styles = Submenu::new(app, "整理风格", true)?;
    let state = app.state::<State>();
    let active = state
        .store
        .config()
        .map(|c| c.active_style)
        .unwrap_or_default();
    for style in state.store.styles().unwrap_or_default() {
        styles.append(&CheckMenuItem::with_id(
            app,
            format!("style/{}", style.id),
            style.name,
            true,
            active == style.id,
            None::<&str>,
        )?)?;
    }
    menu.append(&styles)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        "退出 PureVoice",
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

pub fn refresh(app: &AppHandle) -> tauri::Result<()> {
    if let Some(tray) = app.tray_by_id(TRAY) {
        tray.set_menu(Some(menu(app)?))?;
    }
    Ok(())
}

pub fn setup(
    app: &AppHandle,
    actions: tokio::sync::mpsc::UnboundedSender<crate::hotkey::Action>,
) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(TRAY)
        .menu(&menu(app)?)
        .tooltip("PureVoice")
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                state::settings(tray.app_handle());
            }
        })
        .on_menu_event(move |app, event| match event.id.as_ref() {
            "settings" => state::settings(app),
            "quit" => {
                let _ = actions.send(crate::hotkey::Action::Shutdown);
            }
            id => {
                if let Some(id) = id.strip_prefix("style/") {
                    let state = app.state::<State>();
                    let _guard = state.settings_lock.lock().unwrap();
                    if let Ok(mut cfg) = state.store.config() {
                        if state.store.style(id).is_ok() {
                            cfg.active_style = id.into();
                            if state.store.save_config(&cfg).is_ok() {
                                let _ = app.emit_to("main", "style-changed", id);
                            }
                        }
                    }
                    drop(_guard);
                    let _ = refresh(app);
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}
