mod asr;
mod audio;
mod commands;
mod config;
mod hotkey;
mod inject;
mod llm;
mod normalize;
mod pipeline;
mod registry;
mod state;
mod tray;

use std::sync::Mutex;
use tauri::{Emitter, Manager};

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            state::settings(app)
        }))
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let store = config::Store::open()?;
            let config = store.config()?;
            config.validate()?;
            let show_main = !config.general.silent_start || config.asr.api_key.trim().is_empty();
            let controls = hotkey::Controls::new(config.general);
            app.manage(state::State {
                store,
                controls: controls.clone(),
                settings_lock: Mutex::new(()),
            });
            state::init_overlay(&handle)?;
            let (actions, receiver) = tokio::sync::mpsc::unbounded_channel();
            tray::setup(&handle, actions.clone())?;
            let captured = handle.clone();
            hotkey::start(controls, actions, move |keys| {
                let _ = captured.emit_to("main", "hotkey-recorded", keys);
            })?;
            tauri::async_runtime::spawn(pipeline::run(handle.clone(), receiver));
            if show_main {
                state::settings(&handle);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    window.state::<state::State>().controls.record(false);
                    let _ = window.emit("hotkey-recorded", Vec::<u16>::new());
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::save_config,
            commands::microphones,
            commands::record_hotkey,
            commands::test_asr,
            commands::fetch_asr_models,
            commands::test_llm,
            commands::fetch_llm_models,
            commands::try_style,
            commands::list_styles,
            commands::save_style,
            commands::copy_style,
            commands::delete_style,
            commands::reset_style,
            commands::get_hotwords,
            commands::save_hotwords,
            commands::get_history,
            commands::clear_history,
            commands::delete_history,
            commands::get_stats,
            commands::list_registry_packs,
            commands::get_registry_pack_detail,
            commands::import_registry_pack
        ])
        .build(tauri::generate_context!())
        .expect("PureVoice 启动失败");
    app.run(|_, _| {});
}
