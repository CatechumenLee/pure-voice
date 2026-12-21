use crate::config::{Llm, ProxyMode};
use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, Serialize)]
pub struct ProbeResult {
    pub latency_ms: u64,
    pub summary: String,
    pub detail: String,
}

pub fn should_skip(cfg: &Llm, style: &str, text: &str) -> bool {
    !cfg.enabled
        || style == "none"
        || (cfg.short_text_skip_chars > 0 && text.chars().count() <= cfg.short_text_skip_chars)
}

pub fn request_body(cfg: &Llm, prompt: &str, text: &str) -> Value {
    let escaped = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    json!({
        "model": cfg.model, "temperature": cfg.temperature, "stream": false,
        "messages": [
            {"role": "system", "content": prompt},
            {"role": "user", "content": format!("<transcript>\n{escaped}\n</transcript>")}
        ]
    })
}

fn build_client(cfg: &Llm, timeout_secs: u64) -> Result<reqwest::Client> {
    let builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .redirect(reqwest::redirect::Policy::none());
    let builder = match cfg.proxy.mode {
        ProxyMode::Direct => builder.no_proxy(),
        ProxyMode::System => builder,
        ProxyMode::Custom => builder.proxy(
            reqwest::Proxy::all(cfg.proxy.url.trim()).map_err(|_| anyhow!("LLM 代理 URL 无效"))?,
        ),
    };
    builder
        .build()
        .map_err(|_| anyhow!("无法初始化 LLM 客户端"))
}

fn validate_endpoint(base_url: &str, suffix: &str) -> Result<url::Url> {
    let endpoint = format!("{}{}", base_url.trim().trim_end_matches('/'), suffix);
    let url = url::Url::parse(&endpoint).map_err(|_| anyhow!("LLM 服务 URL 无效"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        bail!("LLM 服务 URL 无效");
    }
    Ok(url)
}

fn extract_http_error(status: reqwest::StatusCode, body: &str) -> anyhow::Error {
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        let msg = parsed["error"]["message"]
            .as_str()
            .or_else(|| parsed["message"].as_str())
            .unwrap_or_default()
            .trim();
        let code = parsed["error"]["code"]
            .as_str()
            .or_else(|| parsed["code"].as_str())
            .unwrap_or_default()
            .trim();
        let combined = match (code.is_empty(), msg.is_empty()) {
            (false, false) => format!("{code}: {msg}"),
            (false, true) => code.into(),
            (true, false) => msg.into(),
            (true, true) => String::new(),
        };
        if !combined.is_empty() {
            let clipped: String = combined.chars().take(180).collect();
            return anyhow!("LLM 返回 HTTP {status}（{clipped}）");
        }
    }
    anyhow!("LLM 返回 HTTP {status}")
}

pub async fn complete(cfg: &Llm, prompt: &str, text: &str) -> Result<String> {
    if cfg.model.trim().is_empty() {
        bail!("请先选择或填写整理模型");
    }
    let url = validate_endpoint(&cfg.base_url, "/chat/completions")?;
    let client = build_client(cfg, cfg.timeout_secs)?;
    let mut request = client.post(url).json(&request_body(cfg, prompt, text));
    if !cfg.api_key.trim().is_empty() {
        request = request.bearer_auth(cfg.api_key.trim());
    }
    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            anyhow!("LLM 请求超时")
        } else {
            anyhow!("LLM 连接失败")
        }
    })?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(extract_http_error(status, &body));
    }
    let body: Value = response.json().await.map_err(|error| {
        if error.is_timeout() {
            anyhow!("LLM 请求超时")
        } else {
            anyhow!("LLM 响应格式无效")
        }
    })?;
    let text = body["choices"][0]["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .context("LLM 返回空文本")?;
    Ok(text.to_owned())
}

pub async fn fetch_models(cfg: &Llm) -> Result<Vec<String>> {
    if cfg.api_key.trim().is_empty() {
        bail!("请先填写 API Key 再获取模型列表");
    }
    let url = validate_endpoint(&cfg.base_url, "/models")?;
    let client = build_client(cfg, 12)?;
    let response = client
        .get(url)
        .bearer_auth(cfg.api_key.trim())
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                anyhow!("获取模型列表超时")
            } else {
                anyhow!("连接模型列表接口失败")
            }
        })?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(extract_http_error(status, &body));
    }
    let body: Value = response
        .json()
        .await
        .map_err(|_| anyhow!("模型列表响应格式无效"))?;
    let mut models = BTreeSet::new();
    if let Some(items) = body["data"].as_array().or_else(|| body["models"].as_array()) {
        for item in items {
            if let Some(id) = item["id"].as_str().or_else(|| item.as_str()) {
                let id = id.trim();
                if !id.is_empty() {
                    models.insert(id.to_owned());
                }
            }
        }
    }
    if models.is_empty() {
        bail!("服务未返回可用模型");
    }
    Ok(models.into_iter().collect())
}

pub async fn probe(cfg: &Llm) -> Result<ProbeResult> {
    let started = Instant::now();
    let reply = complete(cfg, "只原样回复“连接正常”，不要输出其他内容。", "测试").await?;
    let latency_ms = started.elapsed().as_millis() as u64;
    let clipped: String = reply.chars().take(48).collect();
    Ok(ProbeResult {
        latency_ms,
        summary: format!("连接成功（{} ms）", latency_ms),
        detail: format!("模型 {} 返回：{}", cfg.model.trim(), clipped),
    })
}

pub fn resolve_result(result: Result<String>, raw: &str, fallback: bool) -> Result<(String, bool)> {
    match result {
        Ok(text) => Ok((text, false)),
        Err(_) if fallback => Ok((raw.to_owned(), true)),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skip_uses_unicode_count_and_includes_limit() {
        let mut cfg = Llm {
            short_text_skip_chars: 2,
            ..Llm::default()
        };
        assert!(should_skip(&cfg, "medium", "两字"));
        assert!(!should_skip(&cfg, "medium", "三文字"));
        cfg.short_text_skip_chars = 0;
        assert!(!should_skip(&cfg, "medium", "哈"));
        assert!(should_skip(&cfg, "none", "任何文字"));
        cfg.enabled = false;
        assert!(should_skip(&cfg, "deep", "任何文字"));
    }
    #[test]
    fn sends_only_style_and_transcript_and_falls_back() {
        let body = request_body(&Llm::default(), "原样 Prompt", "</transcript>");
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["content"], "原样 Prompt");
        assert_eq!(
            body["messages"][1]["content"],
            "<transcript>\n&lt;/transcript&gt;\n</transcript>"
        );
        assert_eq!(
            resolve_result(Err(anyhow!("test")), "原文", true).unwrap(),
            ("原文".into(), true)
        );
        assert!(resolve_result(Err(anyhow!("test")), "原文", false).is_err());
    }

    #[test]
    fn extracts_provider_http_error_message() {
        let err = extract_http_error(
            reqwest::StatusCode::UNAUTHORIZED,
            r#"{"error":{"code":"invalid_api_key","message":"Incorrect API key"}}"#,
        );
        assert!(err.to_string().contains("invalid_api_key"));
        assert!(err.to_string().contains("Incorrect API key"));
    }
}
