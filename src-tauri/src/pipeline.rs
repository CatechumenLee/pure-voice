use crate::{
    asr::{dashscope::DashScope, StreamingAsrProvider},
    audio,
    config::{self, Config, History},
    hotkey::Action,
    inject, llm,
    normalize::Rules,
    state::{self, Phase, State},
};
use anyhow::{anyhow, Context, Result};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::{sync::mpsc, task::JoinHandle};
use tokio_util::sync::CancellationToken;

struct Session {
    stop: CancellationToken,
    cancel: CancellationToken,
    recording: Arc<AtomicBool>,
    job: JoinHandle<Result<bool>>,
}

pub async fn run(app: AppHandle, mut actions: mpsc::UnboundedReceiver<Action>) {
    let mut active: Option<Session> = None;
    let mut hide: Option<tokio::time::Instant> = None;
    loop {
        tokio::select! {
            biased;
            action = actions.recv() => {
                let Some(action) = action else {
                    if let Some(session) = active { session.cancel.cancel(); let _ = session.job.await; }
                    break;
                };
                if matches!(action, Action::Shutdown) {
                    if let Some(session) = active {
                        session.cancel.cancel();
                        let _ = session.job.await;
                    }
                    app.exit(0);
                    break;
                }
                if let Some(session) = &active {
                    match action {
                        Action::Cancel => {
                            session.cancel.cancel();
                            state::overlay(&app, Phase::Notice, "已取消", "");
                        }
                        Action::Toggle | Action::End if session.recording.swap(false, Ordering::AcqRel) => {
                            if !session.cancel.is_cancelled() {
                                state::overlay(&app, Phase::Recognizing, "识别中…", "");
                                session.stop.cancel();
                            }
                        }
                        _ => {}
                    }
                } else if matches!(action, Action::Begin | Action::Toggle) {
                    hide = None;
                    let target = inject::foreground();
                    let stop = CancellationToken::new();
                    let cancel = CancellationToken::new();
                    let recording = Arc::new(AtomicBool::new(true));
                    state::overlay(&app, Phase::Recording, "聆听中…", "");
                    let job = tokio::spawn(transcribe(app.clone(), target, stop.clone(), cancel.clone(), recording.clone()));
                    active = Some(Session { stop, cancel, recording, job });
                }
            }
            result = async { (&mut active.as_mut().unwrap().job).await }, if active.is_some() => {
                let cancelled = active.take().unwrap().cancel.is_cancelled();
                if !cancelled {
                    match result {
                        Ok(Ok(true)) => state::overlay(&app, Phase::Notice, "整理失败，已输出原文", ""),
                        Ok(Ok(false)) => state::overlay(&app, Phase::Idle, "", ""),
                        Ok(Err(error)) => {
                            let message = app.state::<State>().store.config()
                                .map_or_else(|_| "听写失败".into(), |cfg| config::redact(&error.to_string(), &cfg));
                            state::overlay(&app, Phase::Error, message, "");
                        }
                        Err(_) => state::overlay(&app, Phase::Error, "听写任务异常退出", ""),
                    }
                }
                hide = Some(tokio::time::Instant::now() + state::NOTICE_TIME);
            }
            _ = async { tokio::time::sleep_until(hide.unwrap()).await }, if hide.is_some() => {
                hide = None;
                state::overlay(&app, Phase::Idle, "", "");
            }
        }
    }
}

async fn transcribe(
    app: AppHandle,
    target: isize,
    stop: CancellationToken,
    cancel: CancellationToken,
    recording: Arc<AtomicBool>,
) -> Result<bool> {
    let started = Instant::now();
    let state = app.state::<State>();
    let cfg = state.store.config()?;
    cfg.validate()?;
    if cfg.asr.api_key.trim().is_empty() {
        return Err(anyhow!("请在语音识别设置中填写 API Key"));
    }
    let capture_stop = CancellationToken::new();
    let capture_cancel = cancel.child_token();
    let meter_app = app.clone();
    let meter_cancel = cancel.clone();
    let meter_recording = recording.clone();
    let audio::Capture { pcm, mut finished } = audio::start(
        cfg.general.clone(),
        capture_stop.clone(),
        capture_cancel.clone(),
        move |rms| {
            if !meter_cancel.is_cancelled() && meter_recording.load(Ordering::Acquire) {
                let _ = meter_app.emit_to("overlay", "overlay-rms", rms);
            }
        },
    )?;
    let preview_app = app.clone();
    let preview_cancel = cancel.clone();
    let preview = Arc::new(move |text: String| {
        if !preview_cancel.is_cancelled() {
            let active = recording.load(Ordering::Acquire);
            let phase = if active {
                Phase::Recording
            } else {
                Phase::Recognizing
            };
            let tail: String = text
                .chars()
                .rev()
                .take(20)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            state::overlay(
                &preview_app,
                phase,
                if active {
                    "聆听中…"
                } else {
                    "识别中…"
                },
                tail,
            );
        }
    });
    let recording_started = Instant::now();
    let tail = async {
        stop.cancelled().await;
        tokio::time::sleep(Duration::from_millis(160)).await;
        capture_stop.cancel();
    };
    let provider = DashScope(cfg.asr.clone());
    let transcription = provider.transcribe(pcm, preview, cancel.clone());
    tokio::pin!(transcription, tail);
    let mut audio_done = false;
    let mut tail_done = false;
    let mut recording_ms = 0u64;
    let result = loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break Err(anyhow!("已取消")),
            ended = &mut finished, if !audio_done => {
                audio_done = true;
                if recording_ms == 0 {
                    recording_ms = recording_started.elapsed().as_millis() as u64;
                }
                match ended {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => break Err(error),
                    Err(_) => break Err(anyhow!("麦克风工作线程异常退出")),
                }
            }
            _ = &mut tail, if !tail_done => {
                tail_done = true;
                recording_ms = recording_started.elapsed().as_millis() as u64;
            }
            result = &mut transcription => break result,
        }
    };
    if recording_ms == 0 {
        recording_ms = recording_started.elapsed().as_millis() as u64;
    }
    capture_cancel.cancel();
    if !audio_done {
        match finished.await {
            Ok(Ok(())) => {}
            Ok(Err(audio_err)) => {
                if result.is_ok() {
                    return Err(audio_err);
                }
            }
            Err(_) => {
                if result.is_ok() {
                    return Err(anyhow!("麦克风工作线程异常退出"));
                }
            }
        }
    }
    let raw = result?;
    if raw.trim().is_empty() {
        return Err(anyhow!("未识别到语音"));
    }
    let (style, style_name, prompt) = match state.store.style(&cfg.active_style) {
        Ok(style) => (style.id, style.name, style.prompt),
        Err(_) => ("none".into(), "不整理".into(), String::new()),
    };
    let (app_name, window_title) = inject::window_info(target);
    let (text, fallback) = organize(&app, &cfg, &style, &prompt, &raw, &cancel).await?;
    if text.trim().is_empty() {
        return Err(anyhow!("本地规则处理后文本为空"));
    }
    if cancel.is_cancelled() {
        return Err(anyhow!("已取消"));
    }
    state::overlay(&app, Phase::Injecting, "正在上屏…", "");
    let hwnd = app
        .get_webview_window("overlay")
        .context("找不到剪贴板窗口")?
        .hwnd()?
        .0 as isize;
    let paste_text = text.clone();
    let paste_cancel = cancel.clone();
    let restore = cfg.general.restore_clipboard;
    tokio::task::spawn_blocking(move || {
        inject::paste(hwnd, target, &paste_text, restore, &paste_cancel)
    })
    .await??;
    let record = History {
        id: uuid::Uuid::new_v4().simple().to_string(),
        at: config::timestamp(),
        raw,
        text,
        style,
        style_name,
        app_name,
        window_title,
        recording_ms,
        elapsed_ms: started.elapsed().as_millis() as u64,
    };
    if let Err(error) = state.store.record_stats(&record) {
        eprintln!(
            "{}",
            config::redact(&format!("更新统计失败：{error}"), &cfg)
        );
    }
    if let Err(error) = state.store.append_history(record) {
        eprintln!(
            "{}",
            config::redact(&format!("保存本地历史失败：{error}"), &cfg)
        );
    } else {
        let _ = app.emit_to("main", "history-changed", ());
    }
    Ok(fallback)
}

async fn organize(
    app: &AppHandle,
    cfg: &Config,
    style: &str,
    prompt: &str,
    raw: &str,
    cancel: &CancellationToken,
) -> Result<(String, bool)> {
    let hotwords_raw = app.state::<State>().store.hotwords()?;
    let normalized = Rules::parse(&hotwords_raw)?.apply(raw, cfg.remove_trailing_period);
    if llm::should_skip(&cfg.llm, style, &normalized) || normalized.is_empty() {
        return Ok((normalized, false));
    }
    let rendered_prompt = crate::registry::render_prompt_template(prompt, &hotwords_raw);
    state::overlay(app, Phase::Organizing, "整理中…", "");
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(anyhow!("已取消")),
        result = llm::complete(&cfg.llm, &rendered_prompt, &normalized) => result,
    };
    let (text, fallback) =
        llm::resolve_result(result, &normalized, cfg.llm.fallback_to_raw_on_error)?;
    let text = if cfg.remove_trailing_period {
        crate::normalize::strip_trailing_period(&text).to_owned()
    } else {
        text
    };
    Ok((text, fallback))
}
