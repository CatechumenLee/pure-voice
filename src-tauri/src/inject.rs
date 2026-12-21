use crate::hotkey::{is_down, keyboard_input, send_inputs};
use anyhow::{bail, Context, Result};
use std::{
    ptr, thread,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;
use windows::{
    core::{w, PWSTR},
    Win32::{
        Foundation::{
            CloseHandle, GetLastError, GlobalFree, SetLastError, ERROR_SUCCESS, HANDLE, HGLOBAL,
            HWND,
        },
        Graphics::Gdi::{
            DeleteEnhMetaFile, DeleteMetaFile, DeleteObject, HENHMETAFILE, HGDIOBJ, HMETAFILE,
        },
        System::{
            DataExchange::*,
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE},
            Ole::{OleDuplicateData, CLIPBOARD_FORMAT},
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        },
    },
};

const CF_UNICODETEXT: u32 = 13;

struct Clipboard;
impl Clipboard {
    fn open(owner: HWND) -> Result<Self> {
        for _ in 0..15 {
            if unsafe { OpenClipboard(Some(owner)) }.is_ok() {
                return Ok(Self);
            }
            thread::sleep(Duration::from_millis(12));
        }
        bail!("无法打开剪贴板");
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct ClipData {
    format: u32,
    data: HANDLE,
}
impl ClipData {
    fn from_bytes(format: u32, bytes: &[u8]) -> Result<Self> {
        unsafe {
            let allocation = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let result = Self {
                format,
                data: HANDLE(allocation.0),
            };
            let output = GlobalLock(allocation);
            if output.is_null() {
                bail!("剪贴板内存锁定失败");
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), output.cast(), bytes.len());
            let _ = GlobalUnlock(allocation);
            Ok(result)
        }
    }
    fn publish(&mut self) -> Result<()> {
        unsafe {
            SetClipboardData(self.format, Some(self.data)).context("无法写入剪贴板")?;
        }
        self.data = HANDLE::default();
        Ok(())
    }
}
impl Drop for ClipData {
    fn drop(&mut self) {
        if self.data.is_invalid() {
            return;
        }
        unsafe {
            match self.format {
                2 | 9 | 0x82 => {
                    let _ = DeleteObject(HGDIOBJ(self.data.0));
                }
                14 | 0x8e => {
                    let _ = DeleteEnhMetaFile(Some(HENHMETAFILE(self.data.0)));
                }
                3 | 0x83 => {
                    #[repr(C)]
                    struct MetafilePict {
                        map: i32,
                        x: i32,
                        y: i32,
                        handle: HMETAFILE,
                    }
                    let global = HGLOBAL(self.data.0);
                    let data = GlobalLock(global).cast::<MetafilePict>();
                    if let Some(data) = data.as_ref() {
                        let _ = DeleteMetaFile(data.handle);
                    }
                    let _ = GlobalUnlock(global);
                    let _ = GlobalFree(Some(global));
                }
                _ => {
                    let _ = GlobalFree(Some(HGLOBAL(self.data.0)));
                }
            }
        }
    }
}

fn snapshot() -> Result<Vec<ClipData>> {
    let mut result = Vec::new();
    let mut format = 0;
    loop {
        unsafe {
            SetLastError(ERROR_SUCCESS);
            format = EnumClipboardFormats(format);
            if format == 0 {
                if GetLastError() != ERROR_SUCCESS {
                    bail!("无法枚举剪贴板格式");
                }
                return Ok(result);
            }
            if let Ok(original) = GetClipboardData(format) {
                let copy =
                    OleDuplicateData(original, CLIPBOARD_FORMAT(format as u16), GMEM_MOVEABLE);
                if !copy.is_invalid() {
                    result.push(ClipData { format, data: copy });
                }
            }
        }
    }
}
fn privacy_markers() -> Result<Vec<ClipData>> {
    let formats = unsafe {
        [
            RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
            RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
            RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")),
        ]
    };
    if formats.contains(&0) {
        bail!("无法注册剪贴板隐私标记");
    }
    formats
        .into_iter()
        .map(|id| ClipData::from_bytes(id, &0u32.to_le_bytes()))
        .collect()
}

fn replace(items: &mut [ClipData], privacy: &mut [ClipData]) -> Result<()> {
    unsafe {
        EmptyClipboard().context("无法清空剪贴板")?;
    }
    for item in privacy {
        item.publish()?;
    }
    let mut first_error = None;
    for item in items {
        if let Err(error) = item.publish() {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

fn friendly_app_name(exe: &str) -> String {
    let stem = exe
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(exe)
        .trim_end_matches(".exe")
        .trim_end_matches(".EXE");
    match stem.to_ascii_lowercase().as_str() {
        "code" => "VS Code".into(),
        "cursor" => "Cursor".into(),
        "windsurf" => "Windsurf".into(),
        "wechat" | "weixin" => "微信".into(),
        "qq" => "QQ".into(),
        "feishu" | "lark" => "飞书".into(),
        "dingtalk" => "钉钉".into(),
        "chrome" => "Chrome".into(),
        "msedge" => "Edge".into(),
        "firefox" => "Firefox".into(),
        "notepad" => "记事本".into(),
        "windowsterminal" => "终端".into(),
        "explorer" => "资源管理器".into(),
        "winword" => "Word".into(),
        "excel" => "Excel".into(),
        "powerpnt" => "PowerPoint".into(),
        "wps" => "WPS".into(),
        "obsidian" => "Obsidian".into(),
        "notion" => "Notion".into(),
        _ => stem.to_owned(),
    }
}

/// 获取目标窗口所属应用名与窗口标题（如编辑中的文件名/页面标题），仅用于本地历史记录标注。
pub fn window_info(target: isize) -> (String, String) {
    if target == 0 {
        return (String::new(), String::new());
    }
    let hwnd = HWND(target as *mut _);
    let title = unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len > 0 {
            let mut buf = vec![0u16; (len as usize).min(256) + 1];
            let copied = GetWindowTextW(hwnd, &mut buf);
            String::from_utf16_lossy(&buf[..copied as usize])
                .trim()
                .chars()
                .take(120)
                .collect::<String>()
        } else {
            String::new()
        }
    };
    let app = unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            String::new()
        } else if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut buf = vec![0u16; 512];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(process);
            if ok && size > 0 {
                let full = String::from_utf16_lossy(&buf[..size as usize]);
                friendly_app_name(&full)
            } else {
                String::new()
            }
        } else {
            String::new()
        }
    };
    (app, title)
}

pub fn paste(
    owner: isize,
    target: isize,
    text: &str,
    restore: bool,
    cancel: &CancellationToken,
) -> Result<()> {
    let owner = HWND(owner as *mut _);
    let mut modifiers = [0xa0, 0xa1, 0xa2, 0xa3, 0xa4, 0xa5, 0x5b, 0x5c];
    let deadline = Instant::now() + Duration::from_millis(350);
    while modifiers.iter().any(|&vk| is_down(vk)) && Instant::now() < deadline {
        if cancel.is_cancelled() {
            bail!("已取消");
        }
        thread::sleep(Duration::from_millis(10));
    }
    if cancel.is_cancelled() {
        bail!("已取消");
    }
    if target == 0 || foreground() != target {
        bail!("目标窗口已变化，请重新听写");
    }

    let unicode: Vec<u8> = text
        .replace('\0', "")
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut value = [ClipData::from_bytes(CF_UNICODETEXT, &unicode)?];
    let mut privacy = privacy_markers()?;
    let mut restore_privacy = restore.then(privacy_markers).transpose()?;
    let guard = Clipboard::open(owner)?;
    let mut previous = if restore { snapshot()? } else { Vec::new() };
    previous.retain(|item| !privacy.iter().any(|marker| marker.format == item.format));
    let written = replace(&mut value, &mut privacy);
    if let Err(error) = written {
        if let Some(markers) = restore_privacy.as_mut() {
            let _ = replace(&mut previous, markers);
        }
        return Err(error);
    }
    drop(guard);
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let paste_result = if cancel.is_cancelled() {
        Err(anyhow::anyhow!("已取消"))
    } else if foreground() != target {
        Err(anyhow::anyhow!("目标窗口已变化，请重新听写"))
    } else {
        // Recheck just before sending and release any modifier that is still held.
        modifiers.sort_by_key(|&vk| !is_down(vk));
        let mut inputs: Vec<_> = modifiers
            .into_iter()
            .filter(|&vk| is_down(vk))
            .map(|vk| keyboard_input(vk, true))
            .collect();
        inputs.extend([
            keyboard_input(0xa2, false),
            keyboard_input(0x56, false),
            keyboard_input(0x56, true),
            keyboard_input(0xa2, true),
        ]);
        if send_inputs(&inputs) == inputs.len() as u32 {
            Ok(())
        } else {
            let _ = send_inputs(&[keyboard_input(0x56, true), keyboard_input(0xa2, true)]);
            Err(anyhow::anyhow!("无法向目标窗口发送 Ctrl+V"))
        }
    };
    if let Some(markers) = restore_privacy.as_mut() {
        if paste_result.is_ok() {
            thread::sleep(Duration::from_millis(250));
        }
        if unsafe { GetClipboardSequenceNumber() } == sequence {
            if let Ok(_guard) = Clipboard::open(owner) {
                if unsafe { GetClipboardSequenceNumber() } == sequence {
                    let restore_err = if previous.is_empty() {
                        unsafe { EmptyClipboard() }.err().map(anyhow::Error::from)
                    } else {
                        replace(&mut previous, markers).err()
                    };
                    if let Some(err) = restore_err {
                        eprintln!("恢复剪贴板快照失败（不影响已上屏内容）：{err}");
                    }
                }
            }
        }
    }
    paste_result
}
