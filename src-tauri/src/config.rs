use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    #[default]
    Hybrid,
    Toggle,
    PushToTalk,
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProxyMode {
    #[default]
    Direct,
    System,
    Custom,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Proxy {
    pub mode: ProxyMode,
    pub url: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct General {
    pub hotkey: Vec<u16>,
    pub mode: Trigger,
    pub hold_threshold_ms: u64,
    pub middle_mouse: bool,
    pub microphone: String,
    pub mute_system: bool,
    pub sound: bool,
    pub restore_clipboard: bool,
    pub autostart: bool,
    pub silent_start: bool,
    pub theme: String,
}
impl Default for General {
    fn default() -> Self {
        Self {
            hotkey: vec![0xa5],
            mode: Trigger::Hybrid,
            hold_threshold_ms: 320,
            middle_mouse: false,
            microphone: String::new(),
            mute_system: false,
            sound: true,
            restore_clipboard: true,
            autostart: false,
            silent_start: false,
            theme: "system".into(),
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Asr {
    pub provider: String,
    pub url: String,
    pub model: String,
    pub api_key: String,
    pub workspace_id: String,
    pub language: String,
    pub proxy: Proxy,
}
impl Default for Asr {
    fn default() -> Self {
        Self {
            provider: "aliyun".into(),
            url: "wss://dashscope.aliyuncs.com/api-ws/v1/inference".into(),
            model: "qwen-audio-3.1-asr-flash-streaming".into(),
            api_key: String::new(),
            workspace_id: String::new(),
            language: "zh".into(),
            proxy: Proxy::default(),
        }
    }
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct LlmProfile {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub proxy: Proxy,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Llm {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub short_text_skip_chars: usize,
    pub fallback_to_raw_on_error: bool,
    pub temperature: f64,
    pub timeout_secs: u64,
    pub proxy: Proxy,
    pub profiles: BTreeMap<String, LlmProfile>,
}
impl Default for Llm {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert(
            "aliyun".into(),
            LlmProfile {
                base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
                model: "qwen3.8-flash".into(),
                api_key: String::new(),
                proxy: Proxy::default(),
            },
        );
        profiles.insert(
            "deepseek".into(),
            LlmProfile {
                base_url: "https://api.deepseek.com/v1".into(),
                model: "deepseek-chat".into(),
                api_key: String::new(),
                proxy: Proxy::default(),
            },
        );
        profiles.insert(
            "custom".into(),
            LlmProfile {
                base_url: String::new(),
                model: String::new(),
                api_key: String::new(),
                proxy: Proxy::default(),
            },
        );
        Self {
            enabled: true,
            provider: "aliyun".into(),
            base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".into(),
            model: "qwen3.8-flash".into(),
            api_key: String::new(),
            short_text_skip_chars: 6,
            fallback_to_raw_on_error: true,
            temperature: 0.1,
            timeout_secs: 15,
            proxy: Proxy::default(),
            profiles,
        }
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Registry {
    pub url: String,
    pub proxy: Proxy,
}
impl Default for Registry {
    fn default() -> Self {
        Self {
            url: "https://apic.openless.top".into(),
            proxy: Proxy::default(),
        }
    }
}

pub const CURRENT_CONFIG_VERSION: u32 = 1;
fn default_config_version() -> u32 {
    CURRENT_CONFIG_VERSION
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Config {
    #[serde(default = "default_config_version")]
    pub config_version: u32,
    pub general: General,
    pub asr: Asr,
    pub llm: Llm,
    pub registry: Registry,
    pub active_style: String,
    pub remove_trailing_period: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            general: General::default(),
            asr: Asr::default(),
            llm: Llm::default(),
            registry: Registry::default(),
            active_style: "medium".into(),
            remove_trailing_period: false,
        }
    }
}
fn validate_url(raw: &str, schemes: &[&str], label: &str) -> Result<()> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| anyhow::anyhow!("{label}格式无效"))?;
    if !schemes.contains(&parsed.scheme())
        || parsed.host().is_none()
        || parsed.fragment().is_some()
    {
        bail!("{label}格式无效");
    }
    Ok(())
}
fn validate_proxy(proxy: &Proxy, label: &str) -> Result<()> {
    if matches!(proxy.mode, ProxyMode::Custom) {
        validate_url(
            &proxy.url,
            &["http", "https", "socks5", "socks5h"],
            label,
        )?;
    }
    Ok(())
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        let g = &self.general;
        if g.hotkey.is_empty()
            || g.hotkey.len() > 5
            || g.hotkey
                .iter()
                .any(|k| !(8..=254).contains(k) || matches!(*k, 0x1b | 0xe8))
            || !(100..=1500).contains(&g.hold_threshold_ms)
        {
            bail!("热键或长按阈值无效");
        }
        if !valid_id(&self.active_style)
            || !self.llm.temperature.is_finite()
            || !(0.0..=2.0).contains(&self.llm.temperature)
            || !(1..=120).contains(&self.llm.timeout_secs)
        {
            bail!("整理风格、温度或超时设置无效");
        }
        validate_url(&self.asr.url, &["ws", "wss"], "ASR WebSocket URL")?;
        validate_url(&self.llm.base_url, &["http", "https"], "LLM Base URL")?;
        validate_url(&self.registry.url, &["http", "https"], "风格资源库 URL")?;
        validate_proxy(&self.asr.proxy, "ASR 代理 URL")?;
        validate_proxy(&self.llm.proxy, "LLM 代理 URL")?;
        validate_proxy(&self.registry.proxy, "资源库代理 URL")?;
        for profile in self.llm.profiles.values() {
            validate_url(&profile.base_url, &["http", "https"], "LLM 渠道 Base URL")?;
            validate_proxy(&profile.proxy, "LLM 渠道代理 URL")?;
        }
        Ok(())
    }
}

const BUILTINS: &[(&str, &str, &str)] = &[
    ("none", "不整理", include_str!("../../styles/none.md")),
    ("light", "轻度整理", include_str!("../../styles/light.md")),
    ("medium", "中度整理", include_str!("../../styles/medium.md")),
    ("deep", "深度整理", include_str!("../../styles/deep.md")),
];
#[derive(Deserialize, Serialize, Clone)]
pub struct Style {
    pub id: String,
    pub name: String,
    pub prompt: String,
    pub builtin: bool,
}
#[derive(Clone, Deserialize, Serialize)]
pub struct History {
    #[serde(default)]
    pub id: String,
    pub at: u64,
    pub raw: String,
    pub text: String,
    pub style: String,
    #[serde(default)]
    pub style_name: String,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub window_title: String,
    #[serde(default)]
    pub recording_ms: u64,
    pub elapsed_ms: u64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DailyStats {
    pub count: u64,
    pub chars: u64,
    pub recording_ms: u64,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Stats {
    pub total_sessions: u64,
    pub total_chars: u64,
    pub total_recording_ms: u64,
    pub daily: BTreeMap<String, DailyStats>,
    pub apps: BTreeMap<String, u64>,
    pub styles: BTreeMap<String, u64>,
}

pub struct Store {
    root: PathBuf,
    lock: Mutex<()>,
}
impl Store {
    pub fn open() -> Result<Self> {
        let root = std::env::var_os("PUREVOICE_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("PureVoice")))
            .context("无法定位 PureVoice 数据目录")?;
        Self::new(root)
    }
    fn new(root: PathBuf) -> Result<Self> {
        fs::create_dir_all(root.join("styles"))?;
        let store = Self {
            root,
            lock: Mutex::new(()),
        };
        if !store.root.join("config.toml").exists() {
            store.save_config(&Config::default())?;
        }
        // The marker survives deletion of individual built-in styles.
        if !store.root.join(".styles-initialized").exists() {
            for (id, _, _) in BUILTINS {
                if !store.style_path(id)?.exists() {
                    store.reset_style(id)?;
                }
            }
            atomic_write(&store.root.join(".styles-initialized"), b"1")?;
        }
        Ok(store)
    }
    pub fn config(&self) -> Result<Config> {
        let parsed: Config = toml::from_str(&fs::read_to_string(self.root.join("config.toml"))?)
            .map_err(|_| anyhow::anyhow!("config.toml 格式错误"))?;
        migrate_config(parsed)
    }
    pub fn save_config(&self, c: &Config) -> Result<()> {
        c.validate()?;
        let mut normalized = c.clone();
        normalized.llm.temperature = (normalized.llm.temperature * 10.0).round() / 10.0;
        let _guard = self.lock.lock().unwrap();
        atomic_write(
            &self.root.join("config.toml"),
            toml::to_string_pretty(&normalized)?.as_bytes(),
        )
    }
    fn style_path(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            bail!("风格 ID 无效");
        }
        Ok(self.root.join("styles").join(format!("{id}.md")))
    }
    pub fn style(&self, id: &str) -> Result<Style> {
        let content = fs::read_to_string(self.style_path(id)?)?;
        let (name, prompt) = content
            .strip_prefix("+++\n")
            .or_else(|| content.strip_prefix("+++\r\n"))
            .and_then(|rest| {
                rest.split_once("\n+++\n")
                    .or_else(|| rest.split_once("\r\n+++\r\n"))
            })
            .and_then(|(meta, body)| {
                toml::from_str::<StyleMeta>(meta)
                    .ok()
                    .map(|m| (m.name, body))
            })
            .unwrap_or_else(|| (id.to_owned(), content.as_str()));
        Ok(Style {
            id: id.into(),
            name,
            prompt: prompt.into(),
            builtin: builtin(id).is_some(),
        })
    }
    pub fn styles(&self) -> Result<Vec<Style>> {
        let mut styles = Vec::new();
        for file in fs::read_dir(self.root.join("styles"))? {
            let file = file?;
            let path = file.path();
            if path.extension().is_some_and(|x| x == "md") {
                if let Some(id) = path
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .filter(|s| valid_id(s))
                {
                    styles.push(self.style(id)?);
                }
            }
        }
        styles.sort_by_key(|s| {
            (
                BUILTINS
                    .iter()
                    .position(|b| b.0 == s.id)
                    .unwrap_or(BUILTINS.len()),
                s.name.clone(),
            )
        });
        Ok(styles)
    }
    pub fn save_style(&self, id: Option<&str>, name: &str, prompt: &str) -> Result<Style> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            bail!("风格名称须为 1 至 80 个字符");
        }
        if prompt.trim().is_empty() || prompt.len() > 128 * 1024 {
            bail!("Prompt 不能为空或超过 128 KiB");
        }
        let id = id
            .map(str::to_owned)
            .unwrap_or_else(|| Uuid::new_v4().simple().to_string());
        let meta = toml::to_string(&StyleMeta { name: name.into() })?;
        let body = format!("+++\n{meta}+++\n{prompt}");
        let _guard = self.lock.lock().unwrap();
        atomic_write(&self.style_path(&id)?, body.as_bytes())?;
        self.style(&id)
    }
    pub fn copy_style(&self, id: &str) -> Result<Style> {
        let s = self.style(id)?;
        let name = format!("{} 副本", s.name.chars().take(76).collect::<String>());
        self.save_style(None, &name, &s.prompt)
    }
    pub fn delete_style(&self, id: &str) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        fs::remove_file(self.style_path(id)?)?;
        Ok(())
    }
    pub fn reset_style(&self, id: &str) -> Result<Style> {
        let (_, name, prompt) = builtin(id).context("仅内置风格有默认模板")?;
        self.save_style(Some(id), name, prompt)
    }
    pub fn hotwords(&self) -> Result<String> {
        read_optional(&self.root.join("hotwords.txt"))
    }
    pub fn save_hotwords(&self, text: &str) -> Result<()> {
        crate::normalize::Rules::parse(text)?;
        let _guard = self.lock.lock().unwrap();
        atomic_write(&self.root.join("hotwords.txt"), text.as_bytes())
    }
    pub fn history(&self) -> Result<Vec<History>> {
        Ok(read_optional(&self.root.join("history.jsonl"))?
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect())
    }
    pub fn append_history(&self, item: History) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut history = self.history()?;
        history.push(item);
        let mut jsonl = String::new();
        for item in &history[history.len().saturating_sub(100)..] {
            jsonl.push_str(&serde_json::to_string(item)?);
            jsonl.push('\n');
        }
        atomic_write(&self.root.join("history.jsonl"), jsonl.as_bytes())
    }
    pub fn clear_history(&self) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        atomic_write(&self.root.join("history.jsonl"), b"")
    }
    pub fn delete_history(&self, id: &str, at: u64) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let mut history = self.history()?;
        if !id.is_empty() {
            history.retain(|item| item.id != id);
        } else {
            let mut removed = false;
            history.retain(|item| {
                if !removed && item.id.is_empty() && item.at == at {
                    removed = true;
                    false
                } else {
                    true
                }
            });
        }
        let mut jsonl = String::new();
        for item in &history {
            jsonl.push_str(&serde_json::to_string(item)?);
            jsonl.push('\n');
        }
        atomic_write(&self.root.join("history.jsonl"), jsonl.as_bytes())
    }
    pub fn stats(&self) -> Result<Stats> {
        let path = self.root.join("stats.json");
        if path.exists() {
            let raw = fs::read_to_string(&path)?;
            if let Ok(parsed) = serde_json::from_str::<Stats>(&raw) {
                return Ok(parsed);
            }
        }
        // 首次从已有 history.jsonl 自动初始化统计，不丢既有记录
        let mut stats = Stats::default();
        for item in self.history()? {
            accumulate_stats(&mut stats, &item);
        }
        if stats.total_sessions > 0 {
            let _ = self.save_stats(&stats);
        }
        Ok(stats)
    }
    fn save_stats(&self, stats: &Stats) -> Result<()> {
        let json = serde_json::to_string_pretty(stats)?;
        atomic_write(&self.root.join("stats.json"), json.as_bytes())
    }
    pub fn record_stats(&self, item: &History) -> Result<()> {
        let _guard = self.lock.lock().unwrap();
        let path = self.root.join("stats.json");
        let mut stats = if path.exists() {
            fs::read_to_string(&path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Stats>(&raw).ok())
                .unwrap_or_default()
        } else {
            let mut init = Stats::default();
            for existing in self.history().unwrap_or_default() {
                accumulate_stats(&mut init, &existing);
            }
            init
        };
        accumulate_stats(&mut stats, item);
        self.save_stats(&stats)
    }
}

fn accumulate_stats(stats: &mut Stats, item: &History) {
    let chars = item.text.chars().count() as u64;
    // 旧记录没有 recording_ms 时，按中文平均语速约 180 字/分估算一个合理下限，避免 0 除
    let rec_ms = if item.recording_ms > 0 {
        item.recording_ms
    } else {
        (chars * 330).max(1000)
    };
    stats.total_sessions += 1;
    stats.total_chars += chars;
    stats.total_recording_ms += rec_ms;
    let day = format_local_day(item.at);
    let entry = stats.daily.entry(day).or_default();
    entry.count += 1;
    entry.chars += chars;
    entry.recording_ms += rec_ms;
    if !item.app_name.trim().is_empty() {
        *stats.apps.entry(item.app_name.trim().to_owned()).or_insert(0) += 1;
    }
    let style_label = if !item.style_name.trim().is_empty() {
        item.style_name.trim().to_owned()
    } else if !item.style.trim().is_empty() {
        item.style.trim().to_owned()
    } else {
        "直接说".into()
    };
    *stats.styles.entry(style_label).or_insert(0) += 1;
}

/// 将 Unix 秒时间戳转为本地日期字符串 `YYYY-MM-DD`（零额外 crate 依赖）。
fn format_local_day(unix_secs: u64) -> String {
    // Windows 常用 UTC+8 兜底；若可用 Win32 时区偏移则读取真实本地时区
    let offset_secs = local_utc_offset_secs();
    let local = unix_secs as i64 + offset_secs;
    let days = local.div_euclid(86_400);
    // Howard Hinnant civil_from_days 算法
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

#[cfg(windows)]
fn local_utc_offset_secs() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    unsafe {
        let mut info = TIME_ZONE_INFORMATION::default();
        let state = GetTimeZoneInformation(&mut info);
        // Bias 是 UTC = local + bias（分钟），因此 local = UTC - bias
        let bias_mins = match state {
            2 => info.Bias + info.DaylightBias,
            1 => info.Bias + info.StandardBias,
            _ => info.Bias,
        };
        -(bias_mins as i64) * 60
    }
}

#[cfg(not(windows))]
fn local_utc_offset_secs() -> i64 {
    8 * 3600
}
#[derive(Deserialize, Serialize)]
struct StyleMeta {
    name: String,
}

fn migrate_config(mut cfg: Config) -> Result<Config> {
    if cfg.config_version > CURRENT_CONFIG_VERSION {
        bail!(
            "config.toml 版本（v{}）高于当前应用支持的版本（v{}），请升级 PureVoice",
            cfg.config_version,
            CURRENT_CONFIG_VERSION
        );
    }
    if cfg.config_version == 0 {
        cfg.config_version = CURRENT_CONFIG_VERSION;
    }
    Ok(cfg)
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn builtin(id: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    BUILTINS.iter().find(|b| b.0 == id)
}
fn read_optional(path: &Path) -> Result<String> {
    match fs::read_to_string(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}
fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().context("缺少数据目录")?)?;
    file.write_all(data)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn redact(message: &str, c: &Config) -> String {
    let mut result = message.to_owned();
    let mut secrets: Vec<&str> = vec![c.asr.api_key.trim(), c.llm.api_key.trim()];
    for profile in c.llm.profiles.values() {
        secrets.push(profile.api_key.trim());
    }
    for secret in secrets {
        if !secret.is_empty() {
            result = result.replace(secret, "[已隐藏]");
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn config_roundtrip_and_redaction() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().into()).unwrap();
        let mut cfg = store.config().unwrap();
        assert_eq!(cfg.general.hotkey, vec![0xa5]);
        cfg.asr.api_key = "synthetic-asr".into();
        cfg.llm.api_key = "synthetic-llm".into();
        store.save_config(&cfg).unwrap();
        let cfg = store.config().unwrap();
        assert_eq!(
            redact("Bearer synthetic-asr / synthetic-llm", &cfg),
            "Bearer [已隐藏] / [已隐藏]"
        );
    }
    #[test]
    fn style_crud_and_reset() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().into()).unwrap();
        assert_eq!(store.styles().unwrap().len(), 4);
        let style = store
            .save_style(None, "自定义", "# 提示词\n第二行")
            .unwrap();
        assert_eq!(style.prompt, "# 提示词\n第二行");
        let copy = store.copy_style(&style.id).unwrap();
        assert_ne!(copy.id, style.id);
        assert_eq!(copy.prompt, style.prompt);
        store.delete_style(&style.id).unwrap();
        store.delete_style("medium").unwrap();
        let store = Store::new(tmp.path().into()).unwrap();
        assert!(store.style("medium").is_err());
        assert!(store
            .reset_style("medium")
            .unwrap()
            .prompt
            .contains("不是 A 而是 B"));
        assert!(store.style("../config").is_err());
    }
    #[test]
    fn stats_accumulates_and_migrates_from_history() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path().into()).unwrap();
        let h = History {
            id: "h1".into(),
            at: 1_797_670_000,
            raw: "你好世界".into(),
            text: "你好世界".into(),
            style: "medium".into(),
            style_name: "中度整理".into(),
            app_name: "VS Code".into(),
            window_title: "main.rs".into(),
            recording_ms: 2_000,
            elapsed_ms: 2_500,
        };
        store.append_history(h.clone()).unwrap();
        let stats = store.stats().unwrap();
        assert_eq!(stats.total_sessions, 1);
        assert_eq!(stats.total_chars, 4);
        assert_eq!(stats.total_recording_ms, 2_000);
        assert_eq!(stats.apps.get("VS Code"), Some(&1));
        store.record_stats(&h).unwrap();
        assert_eq!(store.stats().unwrap().total_sessions, 2);
    }
    #[test]
    fn validates_urls_and_preserves_config_version() {
        let mut cfg = Config::default();
        assert_eq!(cfg.config_version, CURRENT_CONFIG_VERSION);
        assert!(cfg.validate().is_ok());
        cfg.asr.url = "https://not-ws.example.com".into();
        assert!(cfg.validate().is_err());
        cfg.asr.url = "wss://dashscope.aliyuncs.com/api-ws/v1/inference".into();
        cfg.llm.proxy = Proxy {
            mode: ProxyMode::Custom,
            url: "ftp://bad-proxy".into(),
        };
        assert!(cfg.validate().is_err());
        cfg.llm.proxy.url = "socks5h://127.0.0.1:7890".into();
        assert!(cfg.validate().is_ok());

        // 校验多渠道 profiles 里的 URL 与代理
        cfg.llm.profiles.get_mut("deepseek").unwrap().base_url = "not-a-url".into();
        assert!(cfg.validate().is_err());
        cfg.llm.profiles.get_mut("deepseek").unwrap().base_url = "https://api.deepseek.com/v1".into();
        cfg.llm.profiles.get_mut("deepseek").unwrap().proxy = Proxy {
            mode: ProxyMode::Custom,
            url: "ftp://bad".into(),
        };
        assert!(cfg.validate().is_err());
        cfg.llm.profiles.get_mut("deepseek").unwrap().proxy.mode = ProxyMode::Direct;
        assert!(cfg.validate().is_ok());

        // 校验 config_version 迁移与防降级保护
        let mut legacy = Config {
            config_version: 0,
            ..Config::default()
        };
        legacy = migrate_config(legacy).unwrap();
        assert_eq!(legacy.config_version, CURRENT_CONFIG_VERSION);
        let future = Config {
            config_version: CURRENT_CONFIG_VERSION + 1,
            ..Config::default()
        };
        assert!(migrate_config(future).is_err());
    }
}
