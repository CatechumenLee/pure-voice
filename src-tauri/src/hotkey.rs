use crate::config::General;
use anyhow::{bail, Result};
use std::{
    cell::RefCell,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use windows::Win32::{
    Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Input::KeyboardAndMouse::{
            GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
            KEYEVENTF_KEYUP, VIRTUAL_KEY,
        },
        WindowsAndMessaging::*,
    },
};

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Begin,
    End,
    Toggle,
    Cancel,
    Shutdown,
}

#[derive(Clone)]
pub struct Controls(Arc<Mutex<Options>>);
struct Options {
    general: General,
    recording: bool,
    generation: u64,
}
impl Controls {
    pub fn new(general: General) -> Self {
        Self(Arc::new(Mutex::new(Options {
            general,
            recording: false,
            generation: 0,
        })))
    }
    pub fn update(&self, general: General) {
        let mut options = self.0.lock().unwrap();
        options.general = general;
        options.generation += 1;
    }
    pub fn record(&self, recording: bool) {
        let mut options = self.0.lock().unwrap();
        if options.recording != recording {
            options.recording = recording;
            options.generation += 1;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Keyboard,
    Mouse,
}
struct Press {
    source: Source,
    since: Instant,
    mode: crate::config::Trigger,
    threshold: Duration,
}
struct Engine {
    config: Controls,
    general: General,
    generation: u64,
    recording: bool,
    record_until: Instant,
    captured: Vec<u16>,
    keys: [bool; 256],
    active: Option<Press>,
    keyboard_down: bool,
    middle_down: bool,
    esc_down: bool,
    tx: mpsc::UnboundedSender<Action>,
    on_record: Box<dyn Fn(Vec<u16>)>,
}

impl Engine {
    fn refresh(&mut self) {
        let options = self.config.0.lock().unwrap();
        if self.generation == options.generation {
            return;
        }
        let general = options.general.clone();
        self.generation = options.generation;
        self.recording = options.recording;
        drop(options);
        if self.active.take().is_some() {
            let _ = self.tx.send(Action::End);
        }
        self.general = general;
        self.keyboard_down = self.general.hotkey.iter().all(|&k| is_down(k));
        self.middle_down = is_down(4);
        self.captured.clear();
        self.keys.fill(false);
        self.record_until = Instant::now() + Duration::from_secs(15);
    }
    fn edge(&mut self, source: Source, down: bool) {
        use crate::config::Trigger::*;
        let previous = match source {
            Source::Keyboard => &mut self.keyboard_down,
            Source::Mouse => &mut self.middle_down,
        };
        if *previous == down {
            return;
        }
        *previous = down;
        if self.recording || (source == Source::Mouse && !self.general.middle_mouse) {
            return;
        }
        if down {
            if self.active.is_some() {
                return;
            }
            let mode = self.general.mode;
            let action = match mode {
                Toggle | Hybrid => Action::Toggle,
                PushToTalk => Action::Begin,
            };
            let _ = self.tx.send(action);
            self.active = Some(Press {
                source,
                since: Instant::now(),
                mode,
                threshold: Duration::from_millis(self.general.hold_threshold_ms),
            });
        } else if self.active.as_ref().is_some_and(|p| p.source == source) {
            let press = self.active.take().unwrap();
            if press.mode == PushToTalk
                || (press.mode == Hybrid && press.since.elapsed() >= press.threshold)
            {
                let _ = self.tx.send(Action::End);
            }
        }
    }
    fn esc(&mut self, down: bool) {
        if down && !self.esc_down {
            self.active = None;
            let _ = self.tx.send(Action::Cancel);
        }
        self.esc_down = down;
    }
    fn finish_capture(&mut self, commit: bool) {
        self.config.record(false);
        self.recording = false;
        let keys = std::mem::take(&mut self.captured);
        (self.on_record)(if commit { keys } else { Vec::new() });
    }
    fn key(&mut self, vk: u16, down: bool) -> bool {
        self.refresh();
        if vk == 0x1b && self.recording {
            if down {
                self.finish_capture(false);
            }
            return false;
        }
        if vk == 0x1b {
            self.esc(down);
            return false;
        }
        let was_down = self.keys[vk as usize];
        self.keys[vk as usize] = down;
        if self.recording {
            if vk < 8 || vk == 0xe8 {
                return false;
            }
            if down && !was_down && self.captured.len() < 5 {
                if !self.captured.contains(&vk) {
                    self.captured.push(vk);
                }
            } else if !down && self.captured.contains(&vk) {
                self.finish_capture(true);
            }
            return true;
        }
        let hotkey = &self.general.hotkey;
        if !hotkey.contains(&vk) && !matches!(vk, 0xa0..=0xa5) {
            return false;
        }
        let held = hotkey.iter().all(|&k| {
            if k == vk {
                down
            } else if generic_modifier(vk) == Some(k) {
                let other = if vk % 2 == 0 { vk + 1 } else { vk - 1 };
                down || is_down(other)
            } else {
                is_down(k)
            }
        });
        let single_alt = hotkey.len() == 1
            && (hotkey[0] == vk || generic_modifier(vk) == Some(hotkey[0]))
            && matches!(vk, 0x12 | 0xa4 | 0xa5);
        if single_alt && held != self.keyboard_down {
            // The release callback runs while the receiving thread still sees Alt held.
            neutral_key();
        }
        let was_held = self.keyboard_down;
        // 组合热键命中或释放时，拦截非修饰主键，避免向目标输入框敲出空格或字符。
        let is_non_modifier_primary = hotkey.len() > 1
            && hotkey.contains(&vk)
            && !matches!(vk, 0x10..=0x12 | 0x5b | 0x5c | 0xa0..=0xa5);
        self.edge(Source::Keyboard, held);
        is_non_modifier_primary && (held || was_held)
    }
    fn poll(&mut self) {
        self.refresh();
        if self.recording {
            if Instant::now() >= self.record_until {
                self.finish_capture(false);
            }
            return;
        }
        let down = self.general.hotkey.iter().all(|&k| is_down(k));
        self.edge(Source::Keyboard, down);
        self.edge(Source::Mouse, is_down(4));
        self.esc(is_down(0x1b));
    }
}

fn generic_modifier(vk: u16) -> Option<u16> {
    match vk {
        0xa0 | 0xa1 => Some(0x10),
        0xa2 | 0xa3 => Some(0x11),
        0xa4 | 0xa5 => Some(0x12),
        _ => None,
    }
}
pub fn is_down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}
pub fn keyboard_input(vk: u16, release: bool) -> INPUT {
    use windows::Win32::UI::Input::KeyboardAndMouse::KEYEVENTF_EXTENDEDKEY;
    let mut flags = if release {
        KEYEVENTF_KEYUP
    } else {
        Default::default()
    };
    if matches!(vk, 0xa3 | 0xa5 | 0x5b | 0x5c) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
pub fn send_inputs(inputs: &[INPUT]) -> u32 {
    unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) }
}
fn neutral_key() {
    let _ = send_inputs(&[keyboard_input(0xe8, false), keyboard_input(0xe8, true)]);
}

thread_local! { static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) }; }
unsafe extern "system" fn keyboard(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == 0 {
        let event = unsafe { &*(lp.0 as *const KBDLLHOOKSTRUCT) };
        if event.vkCode < 256 && event.flags.0 & 0x10 == 0 {
            let kind = wp.0 as u32;
            if matches!(kind, WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP) {
                let down = matches!(kind, WM_KEYDOWN | WM_SYSKEYDOWN);
                let swallow = ENGINE.with(|e| {
                    e.borrow_mut()
                        .as_mut()
                        .is_some_and(|e| e.key(event.vkCode as u16, down))
                });
                if swallow {
                    return LRESULT(1);
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}
unsafe extern "system" fn mouse(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let kind = wp.0 as u32;
    if code == 0 && matches!(kind, WM_MBUTTONDOWN | WM_MBUTTONUP) {
        let event = unsafe { &*(lp.0 as *const MSLLHOOKSTRUCT) };
        if event.flags & 1 == 0 {
            let swallow = ENGINE.with(|e| {
                e.borrow_mut().as_mut().is_some_and(|e| {
                    e.refresh();
                    e.edge(Source::Mouse, kind == WM_MBUTTONDOWN);
                    e.general.middle_mouse && !e.recording
                })
            });
            if swallow {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wp, lp) }
}

pub fn start(
    config: Controls,
    tx: mpsc::UnboundedSender<Action>,
    on_record: impl Fn(Vec<u16>) + Send + 'static,
) -> Result<()> {
    let (ready, initialized) = std::sync::mpsc::sync_channel(1);
    thread::Builder::new()
        .name("purevoice-hooks".into())
        .spawn(move || unsafe {
            let general = config.0.lock().unwrap().general.clone();
            ENGINE.with(|e| {
                *e.borrow_mut() = Some(Engine {
                    config,
                    general,
                    generation: 0,
                    recording: false,
                    record_until: Instant::now(),
                    captured: Vec::new(),
                    keys: [false; 256],
                    active: None,
                    keyboard_down: false,
                    middle_down: false,
                    esc_down: false,
                    tx,
                    on_record: Box::new(on_record),
                })
            });
            let module = GetModuleHandleW(None).ok().map(|h| HINSTANCE(h.0));
            let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
            let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0);
            let timer = SetTimer(None, 0, 15, None);
            let good = k.is_ok() && m.is_ok() && timer != 0;
            let _ = ready.send(good);
            if timer != 0 {
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).0 > 0 {
                    if message.message == WM_TIMER {
                        ENGINE.with(|e| {
                            if let Some(engine) = e.borrow_mut().as_mut() {
                                engine.poll();
                            }
                        });
                    }
                    DispatchMessageW(&message);
                }
                let _ = KillTimer(None, timer);
            }
            if let Ok(hook) = k {
                let _ = UnhookWindowsHookEx(hook);
            }
            if let Ok(hook) = m {
                let _ = UnhookWindowsHookEx(hook);
            }
        })?;
    if !initialized.recv_timeout(Duration::from_secs(3))? {
        bail!("无法安装全局键鼠钩子");
    }
    Ok(())
}
