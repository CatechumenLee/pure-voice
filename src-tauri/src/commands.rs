use crate::{
    asr::{
        dashscope::{self, AsrModelCatalog, DashScope},
        StreamingAsrProvider,
    },
    audio,
    config::{self, Asr, Config, History, Llm, Registry, Stats, Style},
    llm::{self, ProbeResult},
    normalize::Rules,
    registry::{self, PackDetail, PackSummary},
    state::State,
    tray,
};
use std::time::Instant;
use tauri::{AppHandle, State as Managed, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;

type Ipc<T> = Result<T, String>;

fn safe(error: anyhow::Error, state: &State) -> String {
    let message = error.to_string();
    state
        .store
        .config()
        .map_or(message.clone(), |cfg| config::redact(&message, &cfg))
}

fn settings(window: &WebviewWindow) -> Ipc<()> {
    if window.label() == "main" {
        Ok(())
    } else {
        Err("此操作只在设置窗口可用".into())
    }
}

#[tauri::command]
pub fn get_config(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<Config> {
    settings(&window)?;
    state.store.config().map_err(|e| safe(e, &state))
}

#[tauri::command]
pub fn save_config(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    config: Config,
) -> Ipc<()> {
    settings(&window)?;
    let locked = state.settings_lock.lock().unwrap();
    config.validate().map_err(|e| safe(e, &state))?;
    if config.active_style != "none" && state.store.style(&config.active_style).is_err() {
        return Err("请先选择存在的整理风格".into());
    }
    let prev_autostart = state
        .store
        .config()
        .map(|c| c.general.autostart)
        .unwrap_or(false);
    let mut autostart_changed = false;
    if prev_autostart != config.general.autostart {
        let autolaunch = app.autolaunch();
        let update = if config.general.autostart {
            autolaunch.enable()
        } else {
            autolaunch.disable()
        };
        update.map_err(|_| "无法修改开机启动设置")?;
        autostart_changed = true;
    }
    if let Err(error) = state.store.save_config(&config) {
        if autostart_changed {
            let autolaunch = app.autolaunch();
            let _ = if prev_autostart {
                autolaunch.enable()
            } else {
                autolaunch.disable()
            };
        }
        return Err(safe(error, &state));
    }
    state.controls.update(config.general);
    drop(locked);
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单".into())
}

#[tauri::command]
pub fn microphones(window: WebviewWindow) -> Ipc<Vec<String>> {
    settings(&window)?;
    audio::microphones().map_err(|_| "无法枚举麦克风".into())
}

#[tauri::command]
pub fn record_hotkey(window: WebviewWindow, state: Managed<'_, State>, enabled: bool) -> Ipc<()> {
    settings(&window)?;
    state.controls.record(enabled);
    Ok(())
}

#[tauri::command]
pub async fn test_asr(
    window: WebviewWindow,
    state: Managed<'_, State>,
    config: Asr,
) -> Ipc<ProbeResult> {
    settings(&window)?;
    let started = Instant::now();
    let model = config.model.trim().to_owned();
    let key = config.api_key.trim().to_owned();
    DashScope(config).test().await.map_err(|e| {
        let msg = safe(e, &state);
        if key.is_empty() {
            msg
        } else {
            msg.replace(&key, "[已隐藏]")
        }
    })?;
    let latency_ms = started.elapsed().as_millis() as u64;
    Ok(ProbeResult {
        latency_ms,
        summary: format!("连接成功（{latency_ms} ms）"),
        detail: format!("流式握手与静音测试通过 · 模型 {model}"),
    })
}

#[tauri::command]
pub async fn fetch_asr_models(
    window: WebviewWindow,
    state: Managed<'_, State>,
    config: Asr,
) -> Ipc<AsrModelCatalog> {
    settings(&window)?;
    let key = config.api_key.trim().to_owned();
    dashscope::fetch_models(&config).await.map_err(|e| {
        let msg = safe(e, &state);
        if key.is_empty() {
            msg
        } else {
            msg.replace(&key, "[已隐藏]")
        }
    })
}

#[tauri::command]
pub async fn test_llm(
    window: WebviewWindow,
    state: Managed<'_, State>,
    config: Llm,
) -> Ipc<ProbeResult> {
    settings(&window)?;
    let key = config.api_key.trim().to_owned();
    llm::probe(&config).await.map_err(|e| {
        let msg = safe(e, &state);
        if key.is_empty() {
            msg
        } else {
            msg.replace(&key, "[已隐藏]")
        }
    })
}

#[tauri::command]
pub async fn fetch_llm_models(
    window: WebviewWindow,
    state: Managed<'_, State>,
    config: Llm,
) -> Ipc<Vec<String>> {
    settings(&window)?;
    let key = config.api_key.trim().to_owned();
    llm::fetch_models(&config).await.map_err(|e| {
        let msg = safe(e, &state);
        if key.is_empty() {
            msg
        } else {
            msg.replace(&key, "[已隐藏]")
        }
    })
}

#[tauri::command]
pub async fn try_style(
    window: WebviewWindow,
    state: Managed<'_, State>,
    config: Config,
    id: String,
    prompt: String,
    text: String,
) -> Ipc<String> {
    settings(&window)?;
    config.validate().map_err(|e| safe(e, &state))?;
    let hotwords_raw = state.store.hotwords().map_err(|e| safe(e, &state))?;
    let text = Rules::parse(&hotwords_raw)
        .map_err(|e| safe(e, &state))?
        .apply(&text, config.remove_trailing_period);
    if llm::should_skip(&config.llm, &id, &text) || text.is_empty() {
        return Ok(text);
    }
    let rendered_prompt = registry::render_prompt_template(&prompt, &hotwords_raw);
    let (text, fallback) = llm::resolve_result(
        llm::complete(&config.llm, &rendered_prompt, &text).await,
        &text,
        config.llm.fallback_to_raw_on_error,
    )
    .map_err(|e| safe(e, &state))?;
    if fallback {
        return Ok(format!("整理失败，已输出原文\n\n{text}"));
    }
    Ok(if config.remove_trailing_period {
        crate::normalize::strip_trailing_period(&text).into()
    } else {
        text
    })
}

#[tauri::command]
pub fn list_styles(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<Vec<Style>> {
    settings(&window)?;
    state.store.styles().map_err(|e| safe(e, &state))
}

#[tauri::command]
pub fn save_style(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    id: Option<String>,
    name: String,
    prompt: String,
) -> Ipc<Style> {
    settings(&window)?;
    let style = state
        .store
        .save_style(id.as_deref(), &name, &prompt)
        .map_err(|e| safe(e, &state))?;
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单")?;
    Ok(style)
}

#[tauri::command]
pub fn copy_style(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    id: String,
) -> Ipc<Style> {
    settings(&window)?;
    let style = state.store.copy_style(&id).map_err(|e| safe(e, &state))?;
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单")?;
    Ok(style)
}

#[tauri::command]
pub fn delete_style(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    id: String,
) -> Ipc<String> {
    settings(&window)?;
    let locked = state.settings_lock.lock().unwrap();
    let mut cfg = state.store.config().map_err(|e| safe(e, &state))?;
    if cfg.active_style == id {
        let styles = state.store.styles().map_err(|e| safe(e, &state))?;
        cfg.active_style = ["medium", "none", "light", "deep"]
            .into_iter()
            .find(|&pref| pref != id && styles.iter().any(|s| s.id == pref))
            .or_else(|| styles.iter().find(|s| s.id != id).map(|s| s.id.as_str()))
            .unwrap_or("none")
            .into();
        state.store.save_config(&cfg).map_err(|e| safe(e, &state))?;
    }
    state.store.delete_style(&id).map_err(|e| safe(e, &state))?;
    drop(locked);
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单")?;
    Ok(cfg.active_style)
}

#[tauri::command]
pub fn reset_style(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    id: String,
) -> Ipc<Style> {
    settings(&window)?;
    let style = state.store.reset_style(&id).map_err(|e| safe(e, &state))?;
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单")?;
    Ok(style)
}

#[tauri::command]
pub fn get_hotwords(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<String> {
    settings(&window)?;
    state.store.hotwords().map_err(|e| safe(e, &state))
}
#[tauri::command]
pub fn save_hotwords(window: WebviewWindow, state: Managed<'_, State>, text: String) -> Ipc<()> {
    settings(&window)?;
    state
        .store
        .save_hotwords(&text)
        .map_err(|e| safe(e, &state))
}
#[tauri::command]
pub fn get_history(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<Vec<History>> {
    settings(&window)?;
    state.store.history().map_err(|e| safe(e, &state))
}
#[tauri::command]
pub fn clear_history(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<()> {
    settings(&window)?;
    state.store.clear_history().map_err(|e| safe(e, &state))
}

#[tauri::command]
pub fn get_stats(window: WebviewWindow, state: Managed<'_, State>) -> Ipc<Stats> {
    settings(&window)?;
    state.store.stats().map_err(|e| safe(e, &state))
}

#[tauri::command]
pub fn delete_history(
    window: WebviewWindow,
    state: Managed<'_, State>,
    id: String,
    at: u64,
) -> Ipc<()> {
    settings(&window)?;
    state
        .store
        .delete_history(&id, at)
        .map_err(|e| safe(e, &state))
}

#[tauri::command]
pub async fn list_registry_packs(
    window: WebviewWindow,
    config: Registry,
    query: String,
    sort: String,
    limit: Option<u32>,
) -> Ipc<Vec<PackSummary>> {
    settings(&window)?;
    registry::list_packs(&config, &query, &sort, limit.unwrap_or(24))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn get_registry_pack_detail(
    window: WebviewWindow,
    config: Registry,
    pack_id: String,
) -> Ipc<PackDetail> {
    settings(&window)?;
    registry::pack_detail(&config, &pack_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn import_registry_pack(
    window: WebviewWindow,
    app: AppHandle,
    state: Managed<'_, State>,
    config: Registry,
    pack_id: String,
) -> Ipc<Style> {
    settings(&window)?;
    let imported = registry::fetch_pack_for_import(&config, &pack_id)
        .await
        .map_err(|e| e.to_string())?;
    let style = state
        .store
        .save_style(None, &imported.name, &imported.prompt)
        .map_err(|e| safe(e, &state))?;
    tray::refresh(&app).map_err(|_| "无法刷新托盘菜单")?;
    Ok(style)
}
