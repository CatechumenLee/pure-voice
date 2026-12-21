use super::{
    proxy::{self, Transport},
    Preview, StreamingAsrProvider,
};
use crate::config::{Asr, ProxyMode};
use anyhow::{anyhow, bail, Context, Result};
use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::mpsc,
    time::{self, Instant},
};
use tokio_tungstenite::{
    client_async_tls,
    tungstenite::{client::IntoClientRequest, http::HeaderValue, Message},
    MaybeTlsStream, WebSocketStream,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const CONNECT: Duration = Duration::from_secs(8);
const FINISH: Duration = Duration::from_secs(10);
const FRAME_SEND: Duration = Duration::from_millis(800);
type Socket = WebSocketStream<MaybeTlsStream<Box<dyn Transport>>>;

pub struct DashScope(pub Asr);

pub fn run_frame(id: &str, cfg: &Asr) -> Value {
    let mut parameters = json!({"format":"pcm","sample_rate":16000});
    if !cfg.language.trim().is_empty() {
        parameters["language_hints"] = json!(cfg
            .language
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>());
    }
    json!({"header":{"action":"run-task","task_id":id,"streaming":"duplex"},
        "payload":{"task_group":"audio","task":"asr","function":"recognition",
        "model":cfg.model,"input":{},"parameters":parameters}})
}
pub fn finish_frame(id: &str) -> Value {
    json!({"header":{"action":"finish-task","task_id":id,"streaming":"duplex"},"payload":{"input":{}}})
}

#[derive(Default)]
struct Transcript {
    final_text: String,
    draft: String,
    last_final: Option<String>,
}
impl Transcript {
    fn update(&mut self, payload: &Value) {
        let output = payload.get("output").unwrap_or(payload);
        let result = output
            .get("sentence")
            .or_else(|| output.get("transcription"))
            .or_else(|| output.get("result"))
            .unwrap_or(output);
        if result.get("heartbeat").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let Some(text) = result
            .as_str()
            .or_else(|| result["text"].as_str())
            .or_else(|| result["transcript"].as_str())
            .or_else(|| result["sentence"]["text"].as_str())
        else {
            return;
        };
        let final_segment = [result, &result["sentence"], output, payload]
            .iter()
            .any(|value| {
                ["sentence_end", "is_final", "final"]
                    .iter()
                    .any(|key| value[*key].as_bool() == Some(true))
            });
        if final_segment {
            let segment = result
                .get("sentence_id")
                .or_else(|| result.get("begin_time"))
                .or_else(|| result.get("sentence_index"))
                .map(Value::to_string);
            if segment.is_none() || self.last_final != segment {
                self.final_text.push_str(text);
                self.last_final = segment;
            }
            self.draft.clear();
        } else {
            self.draft = text.into();
        }
    }
    fn text(&self) -> String {
        format!("{}{}", self.final_text, self.draft)
    }
}

impl DashScope {
    async fn start(&self, id: &str) -> Result<Socket> {
        let cfg = &self.0;
        if cfg.api_key.trim().is_empty() {
            bail!("请在语音识别设置中填写 API Key");
        }
        let url = url::Url::parse(cfg.url.trim()).map_err(|_| anyhow!("ASR WebSocket URL 无效"))?;
        if !matches!(url.scheme(), "ws" | "wss")
            || url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.fragment().is_some()
        {
            bail!("ASR WebSocket URL 无效");
        }
        let mut request = url
            .as_str()
            .into_client_request()
            .map_err(|_| anyhow!("ASR WebSocket URL 无效"))?;
        let mut authorization = HeaderValue::from_str(&format!("Bearer {}", cfg.api_key.trim()))
            .map_err(|_| anyhow!("ASR API Key 格式无效"))?;
        authorization.set_sensitive(true);
        request.headers_mut().insert("authorization", authorization);
        if !cfg.workspace_id.trim().is_empty() {
            request.headers_mut().insert(
                "x-dashscope-workspace",
                HeaderValue::from_str(cfg.workspace_id.trim())
                    .map_err(|_| anyhow!("Workspace ID 格式无效"))?,
            );
        }
        let transport = proxy::connect(&url, &cfg.proxy).await?;
        let (mut ws, _) =
            client_async_tls(request, transport)
                .await
                .map_err(|error| match error {
                    tokio_tungstenite::tungstenite::Error::Http(response) => {
                        anyhow!("ASR 握手返回 HTTP {}", response.status())
                    }
                    _ => anyhow!("ASR WebSocket 握手失败"),
                })?;
        send(
            &mut ws,
            Message::Text(run_frame(id, cfg).to_string().into()),
        )
        .await?;
        loop {
            if let Some(message) = event(&mut ws, id).await? {
                match event_name(&message) {
                    "task-started" => return Ok(ws),
                    "task-failed" => return Err(task_failure(&message)),
                    _ => {}
                }
            }
        }
    }
}

fn event_name(value: &Value) -> &str {
    value["header"]["event"].as_str().unwrap_or_default()
}
fn task_failure(message: &Value) -> anyhow::Error {
    let code = message["header"]["error_code"]
        .as_str()
        .unwrap_or_default()
        .trim();
    let detail = message["header"]["error_message"]
        .as_str()
        .or_else(|| message["payload"]["message"].as_str())
        .unwrap_or_default()
        .trim();
    let summary: String = match (code.is_empty(), detail.is_empty()) {
        (false, false) => format!("{code}: {detail}"),
        (false, true) => code.into(),
        (true, false) => detail.into(),
        (true, true) => "请检查模型、额度与工作空间".into(),
    };
    let clipped: String = summary.chars().take(180).collect();
    anyhow!("ASR 服务拒绝任务（{clipped}）")
}

#[derive(Clone, Debug, Serialize)]
pub struct AsrModelCatalog {
    pub models: Vec<String>,
    pub remote_count: usize,
    pub note: String,
}

const RECOMMENDED_ASR_MODELS: &[&str] = &[
    "qwen-audio-3.1-asr-flash-streaming",
    "fun-asr-realtime",
    "paraformer-realtime-v2",
    "paraformer-realtime-8k-v2",
    "qwen3-asr-flash-realtime",
];

pub fn models_endpoint_for_ws(ws_url: &str) -> Result<url::Url> {
    let parsed = url::Url::parse(ws_url.trim()).map_err(|_| anyhow!("ASR WebSocket URL 无效"))?;
    let host = parsed.host_str().context("ASR URL 缺少主机")?;
    let target = format!("https://{host}/compatible-mode/v1/models");
    url::Url::parse(&target).map_err(|_| anyhow!("无法推导模型列表地址"))
}

pub fn is_asr_model_id(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    ["asr", "paraformer", "fun-asr", "sensevoice", "whisper", "speech", "audio"]
        .iter()
        .any(|kw| lower.contains(kw))
        && !lower.contains("tts")
        && !lower.contains("cosyvoice")
        && !lower.contains("sambert")
}

pub async fn fetch_models(cfg: &Asr) -> Result<AsrModelCatalog> {
    if cfg.api_key.trim().is_empty() {
        bail!("请先填写阿里云百炼 API Key");
    }
    let endpoint = models_endpoint_for_ws(&cfg.url)?;
    let builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .redirect(reqwest::redirect::Policy::none());
    let builder = match cfg.proxy.mode {
        ProxyMode::Direct => builder.no_proxy(),
        ProxyMode::System => builder,
        ProxyMode::Custom => builder.proxy(
            reqwest::Proxy::all(cfg.proxy.url.trim())
                .map_err(|_| anyhow!("ASR 代理 URL 无效"))?,
        ),
    };
    let client = builder
        .build()
        .map_err(|_| anyhow!("无法初始化模型查询客户端"))?;
    let resp = client
        .get(endpoint)
        .bearer_auth(cfg.api_key.trim())
        .send()
        .await
        .map_err(|e| {
            if e.is_timeout() {
                anyhow!("获取 ASR 模型超时")
            } else {
                anyhow!("连接百炼模型列表失败")
            }
        })?;
    if !resp.status().is_success() {
        bail!("百炼模型接口返回 HTTP {}", resp.status());
    }
    let body: Value = resp.json().await.map_err(|_| anyhow!("百炼模型响应格式无效"))?;
    let mut remote = BTreeSet::new();
    if let Some(items) = body["data"].as_array().or_else(|| body["models"].as_array()) {
        for item in items {
            if let Some(id) = item["id"].as_str().or_else(|| item.as_str()) {
                let id = id.trim();
                if !id.is_empty() && is_asr_model_id(id) {
                    remote.insert(id.to_owned());
                }
            }
        }
    }
    let remote_count = remote.len();
    let mut merged = Vec::new();
    for preset in RECOMMENDED_ASR_MODELS {
        merged.push((*preset).to_owned());
    }
    for id in remote {
        if !merged.contains(&id) {
            merged.push(id);
        }
    }
    let note = if remote_count > 0 {
        format!("已从百炼获取到 {remote_count} 个语音识别模型，并与推荐流式模型合并")
    } else {
        "接口连通成功，但未在 /models 中枚举到流式 ASR 名称，已保留官方推荐流式模型".into()
    };
    Ok(AsrModelCatalog {
        models: merged,
        remote_count,
        note,
    })
}

async fn send(ws: &mut Socket, frame: Message) -> Result<()> {
    time::timeout(FRAME_SEND, ws.send(frame))
        .await
        .context("ASR 发送超时")?
        .map_err(|_| anyhow!("ASR 发送失败"))
}
async fn event(ws: &mut Socket, id: &str) -> Result<Option<Value>> {
    match ws.next().await {
        Some(Ok(Message::Text(text))) => {
            let parsed: Value =
                serde_json::from_str(&text).map_err(|_| anyhow!("ASR 响应格式无效"))?;
            Ok((parsed["header"]["task_id"]
                .as_str()
                .is_none_or(|other| other == id))
            .then_some(parsed))
        }
        Some(Ok(Message::Close(_))) | Some(Err(_)) | None => bail!("ASR WebSocket 已断开"),
        Some(Ok(Message::Ping(_))) => {
            time::timeout(FRAME_SEND, ws.flush())
                .await
                .context("ASR 心跳超时")?
                .map_err(|_| anyhow!("ASR 心跳发送失败"))?;
            Ok(None)
        }
        _ => Ok(None),
    }
}

// This separate loop keeps updating the caller's transcript when the deadline expires.
async fn drain(ws: &mut Socket, id: &str, preview: &Preview, state: &mut Transcript) -> Result<()> {
    loop {
        let Some(message) = event(ws, id).await? else {
            continue;
        };
        match event_name(&message) {
            "result-generated" => {
                state.update(&message["payload"]);
                preview(state.text());
            }
            "task-finished" => return Ok(()),
            "task-failed" => return Err(task_failure(&message)),
            _ => {}
        }
    }
}

#[async_trait]
impl StreamingAsrProvider for DashScope {
    async fn transcribe(
        &self,
        mut audio: mpsc::Receiver<Vec<u8>>,
        preview: Preview,
        cancel: CancellationToken,
    ) -> Result<String> {
        let work = async {
            let id = Uuid::new_v4().simple().to_string();
            let mut ws = time::timeout(CONNECT, self.start(&id))
                .await
                .context("ASR 启动超时")??;
            let mut state = Transcript::default();
            loop {
                tokio::select! {
                    pcm = audio.recv() => match pcm {
                        Some(bytes) => send(&mut ws, Message::Binary(bytes.into())).await?,
                        None => break,
                    },
                    response = event(&mut ws, &id) => {
                        let Some(message) = response? else { continue };
                        match event_name(&message) {
                            "result-generated" => { state.update(&message["payload"]); preview(state.text()); }
                            "task-finished" => return Ok(state.text()),
                            "task-failed" => return Err(task_failure(&message)),
                            _ => {}
                        }
                    },
                }
            }
            send(&mut ws, Message::Text(finish_frame(&id).to_string().into())).await?;
            let outcome = time::timeout_at(
                Instant::now() + FINISH,
                drain(&mut ws, &id, &preview, &mut state),
            )
            .await;
            finish_outcome(outcome, &state)
        };
        tokio::select! { biased; _ = cancel.cancelled() => Err(anyhow!("已取消")), result = work => result }
    }

    async fn test(&self) -> Result<()> {
        let (tx, rx) = mpsc::channel(4);
        tx.send(vec![0; 3200]).await?;
        drop(tx);
        self.transcribe(rx, Arc::new(|_| {}), CancellationToken::new())
            .await?;
        Ok(())
    }
}

fn finish_outcome(
    outcome: Result<Result<()>, time::error::Elapsed>,
    state: &Transcript,
) -> Result<String> {
    match outcome {
        Ok(result) => {
            result?;
            Ok(state.text())
        }
        Err(_) if !state.text().trim().is_empty() => Ok(state.text()),
        Err(_) => bail!("ASR 结束超时，未收到转写文本"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protocol_contains_required_inputs() {
        let run = run_frame("task", &Asr::default());
        assert_eq!(
            run["header"],
            json!({"action":"run-task","task_id":"task","streaming":"duplex"})
        );
        assert_eq!(run["payload"]["input"], json!({}));
        assert_eq!(
            run["payload"]["parameters"],
            json!({"format":"pcm","sample_rate":16000,"language_hints":["zh"]})
        );
        assert_eq!(finish_frame("task")["payload"], json!({"input":{}}));
    }
    #[test]
    fn updates_partial_and_final_across_payload_shapes() {
        let mut state = Transcript::default();
        state.update(
            &json!({"output":{"sentence":{"text":"前一句。","sentence_end":true,"begin_time":0}}}),
        );
        state.update(&json!({"output":{"transcription":"半句话"}}));
        assert_eq!(state.text(), "前一句。半句话");
        state.update(&json!({"output":{"transcription":{"text":"第二句。","is_final":true}}}));
        state.update(&json!({"output":{"transcription":{"text":"收尾"}}}));
        assert_eq!(state.text(), "前一句。第二句。收尾");
    }
    #[tokio::test(start_paused = true)]
    async fn finish_timeout_uses_partial_only_when_present() {
        let mut state = Transcript::default();
        let elapsed = time::timeout(FINISH, std::future::pending::<Result<()>>()).await;
        assert!(finish_outcome(elapsed, &state).is_err());
        state.draft = "超时前收到".into();
        let elapsed = time::timeout(FINISH, std::future::pending::<Result<()>>()).await;
        assert_eq!(finish_outcome(elapsed, &state).unwrap(), "超时前收到");
    }

    #[tokio::test]
    async fn queued_audio_is_sent_in_order_after_task_started() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let server = async {
            let (transport, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(transport).await.unwrap();
            let run: Value =
                serde_json::from_str(&socket.next().await.unwrap().unwrap().into_text().unwrap())
                    .unwrap();
            let id = run["header"]["task_id"].as_str().unwrap();
            assert_eq!(run["payload"]["input"], json!({}));
            assert!(time::timeout(Duration::from_millis(30), socket.next())
                .await
                .is_err());
            socket
                .send(Message::Text(
                    json!({"header":{"event":"task-started","task_id":id}})
                        .to_string()
                        .into(),
                ))
                .await
                .unwrap();
            for sample in [1, 2] {
                assert_eq!(
                    socket.next().await.unwrap().unwrap().into_data().as_ref(),
                    &[sample; 3200]
                );
            }
            let finish: Value =
                serde_json::from_str(&socket.next().await.unwrap().unwrap().into_text().unwrap())
                    .unwrap();
            assert_eq!(finish, finish_frame(id));
            for frame in [
                json!({"header":{"event":"result-generated","task_id":id},
                    "payload":{"output":{"sentence":{"text":"测试。","sentence_end":true}}}}),
                json!({"header":{"event":"task-finished","task_id":id}}),
            ] {
                socket
                    .send(Message::Text(frame.to_string().into()))
                    .await
                    .unwrap();
            }
        };
        let cfg = Asr {
            url,
            api_key: "example-in-tests".into(),
            ..Asr::default()
        };
        let (tx, audio) = mpsc::channel(2);
        tx.send(vec![1; 3200]).await.unwrap();
        tx.send(vec![2; 3200]).await.unwrap();
        drop(tx);
        let provider = DashScope(cfg);
        let client = provider.transcribe(audio, Arc::new(|_| {}), CancellationToken::new());
        let (text, ()) = time::timeout(Duration::from_secs(5), async {
            tokio::join!(client, server)
        })
        .await
        .unwrap();
        assert_eq!(text.unwrap(), "测试。");
    }

    #[test]
    fn derives_models_endpoint_and_filters_asr_models() {
        assert_eq!(
            models_endpoint_for_ws("wss://dashscope.aliyuncs.com/api-ws/v1/inference")
                .unwrap()
                .as_str(),
            "https://dashscope.aliyuncs.com/compatible-mode/v1/models"
        );
        assert!(is_asr_model_id("qwen-audio-3.1-asr-flash-streaming"));
        assert!(is_asr_model_id("paraformer-realtime-v2"));
        assert!(!is_asr_model_id("cosyvoice-v2"));
        assert!(!is_asr_model_id("qwen3.8-flash"));
    }
}
