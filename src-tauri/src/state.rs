use crate::{config::Store, hotkey::Controls};
use serde::Serialize;
use std::{sync::Mutex, time::Duration};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};
use windows::Win32::{
    Graphics::{
        Dwm::{DwmSetWindowAttribute, DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY},
        Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    },
    UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, SetWindowLongPtrW, ShowWindow, GWL_EXSTYLE,
        SW_HIDE, SW_SHOWNOACTIVATE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    },
};

pub struct State {
    pub store: Store,
    pub controls: Controls,
    pub settings_lock: Mutex<()>,
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Idle,
    Recording,
    Recognizing,
    Organizing,
    Injecting,
    Notice,
    Error,
}

#[derive(Clone, Serialize)]
pub struct OverlayState {
    pub phase: Phase,
    pub message: String,
    pub preview: String,
}

pub fn init_overlay(app: &AppHandle) -> anyhow::Result<()> {
    let overlay = app
        .get_webview_window("overlay")
        .ok_or_else(|| anyhow::anyhow!("找不到悬浮窗口"))?;
    overlay.set_ignore_cursor_events(true)?;
    let hwnd = overlay.hwnd()?;
    unsafe {
        let old = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            old | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize,
        );
        // 禁用 Windows DWM 为无边框透明窗口附加的默认阴影与方框边缘
        let policy = DWMNCRP_DISABLED.0 as u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY,
            (&policy as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
    }
    Ok(())
}

pub fn overlay(
    app: &AppHandle,
    phase: Phase,
    message: impl Into<String>,
    preview: impl Into<String>,
) {
    let state = OverlayState {
        phase,
        message: message.into(),
        preview: preview.into(),
    };
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(window) = handle.get_webview_window("overlay") else {
            return;
        };
        if let Ok(hwnd) = window.hwnd() {
            unsafe {
                if phase == Phase::Idle {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                } else {
                    if phase == Phase::Recording && !window.is_visible().unwrap_or(false) {
                        let monitor =
                            MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST);
                        let mut info = MONITORINFO {
                            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                            ..Default::default()
                        };
                        if GetMonitorInfoW(monitor, &mut info).as_bool() {
                            if let Ok(size) = window.outer_size() {
                                let gap = (44.0 * window.scale_factor().unwrap_or(1.0)) as i32;
                                let work = info.rcWork;
                                let _ = window.set_position(PhysicalPosition::new(
                                    work.left + (work.right - work.left - size.width as i32) / 2,
                                    work.bottom - size.height as i32 - gap,
                                ));
                            }
                        }
                    }
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
        let _ = window.emit("overlay-state", state);
    });
}

pub const NOTICE_TIME: Duration = Duration::from_millis(2500);
pub fn settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}
