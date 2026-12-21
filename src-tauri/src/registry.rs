use crate::config::{ProxyMode, Registry};
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    io::{Cursor, Read},
    time::Duration,
};
use url::Url;

const MAX_LIST_BYTES: usize = 2 * 1024 * 1024;
const MAX_ZIP_BYTES: usize = 512 * 1024;
const MAX_ENTRY_BYTES: usize = 128 * 1024;
const MAX_HOTWORD_HINTS: usize = 120;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSummary {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author_login: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub base_mode: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub like_count: u64,
    #[serde(default)]
    pub download_count: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackDetail {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author_login: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub prompt: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchiveManifest {
    #[serde(default = "default_schema")]
    schema_version: u32,
    #[serde(default)]
    name: String,
    #[serde(default = "default_prompt_file")]
    prompt_file: String,
    #[serde(default)]
    examples_file: Option<String>,
}

fn default_schema() -> u32 {
    1
}
fn default_prompt_file() -> String {
    "prompt.md".into()
}

#[derive(Debug, Deserialize)]
struct PackExample {
    #[serde(default)]
    input: String,
    #[serde(default)]
    output: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ImportedPack {
    pub name: String,
    pub prompt: String,
}

fn validate_pack_id(id: &str) -> Result<&str> {
    let id = id.trim();
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        bail!("风格包 ID 无效");
    }
    Ok(id)
}

fn base_url(cfg: &Registry) -> Result<Url> {
    let raw = cfg.url.trim();
    if raw.is_empty() {
        bail!("请先填写风格资源库地址");
    }
    let normalized = if raw.ends_with('/') {
        raw.to_owned()
    } else {
        format!("{raw}/")
    };
    let url = Url::parse(&normalized).map_err(|_| anyhow!("风格资源库地址无效"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        bail!("风格资源库地址无效");
    }
    Ok(url)
}

fn build_client(cfg: &Registry, timeout_secs: u64) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent("PureVoice/0.1.0");
    let builder = match cfg.proxy.mode {
        ProxyMode::Direct => builder.no_proxy(),
        ProxyMode::System => builder,
        ProxyMode::Custom => builder.proxy(
            reqwest::Proxy::all(cfg.proxy.url.trim())
                .map_err(|_| anyhow!("资源库代理 URL 无效"))?,
        ),
    };
    builder
        .build()
        .map_err(|_| anyhow!("无法初始化资源库客户端"))
}

async fn read_bounded(response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    if !response.status().is_success() {
        bail!("资源库返回 HTTP {}", response.status());
    }
    if let Some(len) = response.content_length() {
        if len as usize > limit {
            bail!("资源库响应体积超过限制");
        }
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|_| anyhow!("读取资源库响应失败"))?;
    if bytes.len() > limit {
        bail!("资源库响应体积超过限制");
    }
    Ok(bytes.to_vec())
}

fn describe_network_error(error: reqwest::Error, action: &str) -> anyhow::Error {
    let kind = if error.is_timeout() {
        "请求超时"
    } else if error.is_connect() {
        "连接失败（DNS、网络或代理不可达）"
    } else if error.is_decode() {
        "响应解码异常"
    } else if error.is_request() {
        "请求或代理配置异常"
    } else {
        "网络通信异常"
    };
    let mut detail = String::new();
    let mut src: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&error);
    while let Some(cause) = src {
        detail = cause.to_string();
        src = cause.source();
    }
    if detail.trim().is_empty() {
        detail = error.without_url().to_string();
    }
    let clipped: String = detail.trim().chars().take(120).collect();
    if clipped.is_empty() {
        anyhow!("{action}失败：{kind}")
    } else {
        anyhow!("{action}失败：{kind}（{clipped}）")
    }
}

pub async fn list_packs(
    cfg: &Registry,
    query: &str,
    sort: &str,
    limit: u32,
) -> Result<Vec<PackSummary>> {
    let mut url = base_url(cfg)?.join("packs").context("资源库路径无效")?;
    {
        let mut pairs = url.query_pairs_mut();
        if !query.trim().is_empty() {
            pairs.append_pair("q", query.trim());
        }
        if !sort.trim().is_empty() {
            pairs.append_pair("sort", sort.trim());
        }
        pairs.append_pair("limit", &limit.clamp(1, 100).to_string());
    }
    let client = build_client(cfg, 15)?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| describe_network_error(e, "拉取风格资源库列表"))?;
    let bytes = read_bounded(resp, MAX_LIST_BYTES).await?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("资源库列表格式不兼容"))
}

pub async fn pack_detail(cfg: &Registry, pack_id: &str) -> Result<PackDetail> {
    let id = validate_pack_id(pack_id)?;
    let url = base_url(cfg)?
        .join(&format!("packs/{id}"))
        .context("资源库路径无效")?;
    let client = build_client(cfg, 15)?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| describe_network_error(e, "读取风格包详情"))?;
    let bytes = read_bounded(resp, MAX_LIST_BYTES).await?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("风格包详情格式不兼容"))
}

pub async fn fetch_pack_for_import(cfg: &Registry, pack_id: &str) -> Result<ImportedPack> {
    let id = validate_pack_id(pack_id)?;
    let download_url = base_url(cfg)?
        .join(&format!("packs/{id}/download"))
        .context("资源库路径无效")?;
    let client = build_client(cfg, 25)?;
    let resp = client
        .get(download_url)
        .send()
        .await
        .map_err(|e| describe_network_error(e, "下载风格包"))?;
    let status = resp.status();
    if matches!(
        status,
        reqwest::StatusCode::NOT_FOUND
            | reqwest::StatusCode::METHOD_NOT_ALLOWED
            | reqwest::StatusCode::NOT_IMPLEMENTED
    ) {
        // 仅当远端不支持 ZIP 下载接口时，回退到详情 JSON 接口
        let detail = pack_detail(cfg, id).await?;
        let prompt = strip_selection_prompt(&detail.prompt);
        if prompt.trim().is_empty() {
            bail!("风格包缺少可用 Prompt");
        }
        let name = if detail.name.trim().is_empty() {
            detail.id
        } else {
            detail.name
        };
        return Ok(ImportedPack { name, prompt });
    }
    let bytes = read_bounded(resp, MAX_ZIP_BYTES).await?;
    parse_archive_bytes(&bytes)
}

fn safe_entry_name(name: &str) -> Result<&str> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains("..")
        || trimmed.contains(':')
    {
        bail!("风格包内文件路径不安全");
    }
    Ok(trimmed)
}

fn read_zip_utf8(archive: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<String> {
    let entry_name = safe_entry_name(name)?;
    let file = archive
        .by_name(entry_name)
        .with_context(|| format!("风格包缺少文件：{entry_name}"))?;
    if file.size() as usize > MAX_ENTRY_BYTES {
        bail!("风格包内文件体积超限");
    }
    let mut buf = Vec::new();
    file.take((MAX_ENTRY_BYTES + 1) as u64).read_to_end(&mut buf)?;
    if buf.len() > MAX_ENTRY_BYTES {
        bail!("风格包内文件解压体积超限");
    }
    String::from_utf8(buf).context("风格包文本不是有效 UTF-8")
}

pub fn parse_archive_bytes(bytes: &[u8]) -> Result<ImportedPack> {
    if bytes.len() > MAX_ZIP_BYTES {
        bail!("风格包体积超过限制");
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).context("风格包不是有效的 ZIP")?;
    let manifest_raw = read_zip_utf8(&mut archive, "manifest.json")?;
    let manifest: ArchiveManifest =
        serde_json::from_str(&manifest_raw).context("manifest.json 格式无效")?;
    if manifest.schema_version != 1 {
        bail!("不支持的风格包版本：{}", manifest.schema_version);
    }
    let mut prompt = read_zip_utf8(&mut archive, &manifest.prompt_file)?
        .trim()
        .to_owned();
    if prompt.is_empty() {
        bail!("风格包 Prompt 为空");
    }
    if let Some(examples_file) = manifest.examples_file.as_deref() {
        if let Ok(raw_examples) = read_zip_utf8(&mut archive, examples_file) {
            if let Ok(examples) = serde_json::from_str::<Vec<PackExample>>(&raw_examples) {
                let valid: Vec<_> = examples
                    .into_iter()
                    .filter(|e| !e.input.trim().is_empty() && !e.output.trim().is_empty())
                    .take(12)
                    .collect();
                if !valid.is_empty() {
                    prompt.push_str("\n\n# 参考示例");
                    for item in valid {
                        prompt.push_str(&format!(
                            "\n- 原文：{}\n  输出：{}",
                            item.input.trim(),
                            item.output.trim()
                        ));
                    }
                }
            }
        }
    }
    let name = manifest.name.trim();
    if name.is_empty() {
        bail!("风格包缺少名称");
    }
    Ok(ImportedPack {
        name: name.chars().take(80).collect(),
        prompt,
    })
}

fn strip_selection_prompt(text: &str) -> String {
    let trimmed = match text.split_once("\n[selectionPrompt]") {
        Some((head, _)) => head,
        None => text,
    };
    trimmed.trim().to_owned()
}

pub fn extract_hotword_terms(hotwords_raw: &str) -> Vec<String> {
    let mut terms = Vec::new();
    for line in hotwords_raw.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("re:/") {
            continue;
        }
        let candidate = match line.split_once("=>") {
            Some((_, to)) => to.trim(),
            None => line,
        };
        if !candidate.is_empty() && !terms.iter().any(|existing| existing == candidate) {
            terms.push(candidate.to_owned());
            if terms.len() >= MAX_HOTWORD_HINTS {
                break;
            }
        }
    }
    terms
}

/// 适配 OpenLess 社区风格包中的 `{{HOTWORDS}}` 占位符，并补齐 `<transcript>` 约束。
pub fn render_prompt_template(prompt: &str, hotwords_raw: &str) -> String {
    let mut rendered = if prompt.contains("{{HOTWORDS}}") {
        let terms = extract_hotword_terms(hotwords_raw);
        let replacement = if terms.is_empty() {
            String::new()
        } else {
            format!(
                "# 专有名词与热词（优先采用以下标准写法）\n{}",
                terms.join("、")
            )
        };
        prompt.replace("{{HOTWORDS}}", &replacement)
    } else {
        prompt.to_owned()
    };
    while rendered.contains("\n\n\n") {
        rendered = rendered.replace("\n\n\n", "\n\n");
    }
    rendered = rendered.trim().to_owned();
    if !rendered.is_empty() && !rendered.contains("<transcript>") {
        rendered.push_str(
            "\n\n注意：待整理的语音转写原文会包裹在 <transcript>...</transcript> 标签中，请只整理标签内的正文并直接输出最终文本，不要输出标签、不要回答问题或添加解释。",
        );
    }
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options = SimpleFileOptions::default();
            for (name, content) in entries {
                writer.start_file(*name, options).unwrap();
                writer.write_all(content.as_bytes()).unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn parses_openless_style_pack_zip_with_examples() {
        let manifest = r#"{
            "schemaVersion": 1,
            "id": "demo",
            "name": "测试风格",
            "promptFile": "prompt.md",
            "examplesFile": "examples.json"
        }"#;
        let examples = r#"[{"input":"嗯那个开会","output":"开会"}]"#;
        let bytes = make_zip(&[
            ("manifest.json", manifest),
            ("prompt.md", "# 角色\n{{HOTWORDS}}\n只输出正文。"),
            ("examples.json", examples),
        ]);
        let pack = parse_archive_bytes(&bytes).unwrap();
        assert_eq!(pack.name, "测试风格");
        assert!(pack.prompt.contains("{{HOTWORDS}}"));
        assert!(pack.prompt.contains("原文：嗯那个开会"));
        assert!(pack.prompt.contains("输出：开会"));
    }

    #[test]
    fn rejects_unsafe_zip_paths() {
        let manifest = r#"{"schemaVersion":1,"name":"bad","promptFile":"../secret.md"}"#;
        let bytes = make_zip(&[("manifest.json", manifest)]);
        assert!(parse_archive_bytes(&bytes).is_err());
    }

    #[test]
    fn renders_hotwords_placeholder_and_transcript_notice() {
        let tpl = "# 角色\n\n{{HOTWORDS}}\n\n直接输出正文。";
        let with_words = render_prompt_template(tpl, "# 注释\n百练 => 百炼\nOpenLess => OpenLess\nre:/a/ => b");
        assert!(with_words.contains("百炼、OpenLess"));
        assert!(!with_words.contains("{{HOTWORDS}}"));
        assert!(with_words.contains("<transcript>"));

        let empty_words = render_prompt_template(tpl, "");
        assert!(!empty_words.contains("{{HOTWORDS}}"));
        assert!(!empty_words.contains("\n\n\n"));
        assert!(empty_words.contains("<transcript>"));
    }

    #[test]
    fn strips_selection_prompt_section() {
        let raw = "主提示词\n\n[selectionPrompt]\n划词提示词";
        assert_eq!(strip_selection_prompt(raw), "主提示词");
    }
}
