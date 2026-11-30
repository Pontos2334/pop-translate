use crate::config::Config;
use anyhow::{Result, anyhow};
use async_channel::Sender;
use base64::{Engine, engine::general_purpose::STANDARD};
use futures_util::StreamExt;
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::io::AsyncReadExt;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Delta(String),
    Reasoning(String),
    Usage(Value),
    Cached,
    Done,
    Error(String),
}

pub fn sanitize_error(message: &str) -> String {
    let mut value = message.to_owned();
    for (pattern, replacement) in [
        (r"(?i)authorization.?\s*bearer\s+\S+", "[已隐藏]"),
        (r"(?i)(api[_-]?key\s*[:=]\s*)\S+", "$1***"),
        (r"sk-[a-zA-Z0-9]{4}[a-zA-Z0-9]*", "sk-****"),
    ] {
        value = Regex::new(pattern)
            .unwrap()
            .replace_all(&value, replacement)
            .into_owned();
    }
    value
}
pub fn build_payload(messages: Vec<Value>, model: &str, thinking: bool) -> Value {
    let mut payload = json!({
        "model": model,
        "temperature": 0.3,
        "stream": true,
        "stream_options": {"include_usage": true},
        "thinking": {"type": if thinking { "enabled" } else { "disabled" }},
    });
    payload["messages"] = Value::Array(messages);
    payload
}

/// SSE decoder keeps bytes until a complete line, including UTF-8 split across TCP chunks.
#[derive(Default)]
pub struct SseDecoder {
    pending: Vec<u8>,
    data: String,
    pub done: bool,
}
impl SseDecoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Event>> {
        self.pending.extend_from_slice(bytes);
        anyhow::ensure!(
            self.pending.len() < 16 * 1024 * 1024,
            "API 返回的数据行过长"
        );
        let mut result = Vec::new();
        while let Some(n) = self.pending.iter().position(|b| *b == b'\n') {
            let line = self.pending.drain(..=n).collect::<Vec<_>>();
            let line = String::from_utf8_lossy(&line)
                .trim_end_matches(['\r', '\n'])
                .to_owned();
            self.line(&line, &mut result)?;
            if self.done {
                break;
            }
        }
        Ok(result)
    }
    fn line(&mut self, line: &str, out: &mut Vec<Event>) -> Result<()> {
        if line.is_empty() {
            return self.dispatch(out);
        }
        if let Some(s) = line.strip_prefix("data:") {
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(s.strip_prefix(' ').unwrap_or(s));
        }
        Ok(())
    }
    fn dispatch(&mut self, out: &mut Vec<Event>) -> Result<()> {
        let raw = std::mem::take(&mut self.data);
        let raw = raw.trim();
        if raw.is_empty() {
            return Ok(());
        }
        if raw == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            return Ok(());
        };
        decode_value(&value, out)
    }
    pub fn finish(&mut self) -> Result<Vec<Event>> {
        let mut out = Vec::new();
        if !self.pending.is_empty() {
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.pending)).to_string();
            self.line(line.trim_end_matches('\r'), &mut out)?;
        }
        self.dispatch(&mut out)?;
        Ok(out)
    }
}
fn decode_value(value: &Value, out: &mut Vec<Event>) -> Result<()> {
    if value.get("error").is_some() {
        return Err(anyhow!("API 返回错误，请检查模型名称、账户额度和请求设置"));
    }
    if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
        out.push(Event::Usage(usage.clone()));
    }
    let Some(choice) = value.get("choices").and_then(|v| v.get(0)) else {
        return Ok(());
    };
    let delta = choice
        .get("delta")
        .or_else(|| choice.get("message"))
        .unwrap_or(&Value::Null);
    for key in ["reasoning_content", "reasoning", "thinking"] {
        if let Some(s) = delta
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            out.push(Event::Reasoning(s.into()));
            break;
        }
    }
    if let Some(s) = delta
        .get("content")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
    {
        out.push(Event::Delta(s.into()));
    }
    Ok(())
}
fn http_message(status: u16) -> String {
    match status {
        401 | 403 => "API Key 无效，请检查配置".into(),
        429 => "API 请求过于频繁或额度不足（429）".into(),
        _ => format!("API 请求失败（{status}）"),
    }
}

pub async fn stream(
    config: &Config,
    payload: Value,
    timeout: Duration,
    tx: &Sender<Event>,
) -> Result<String> {
    stream_with_image(config, payload, None, timeout, tx).await
}

pub(crate) struct ImageUpload {
    pub path: PathBuf,
    pub prefix: String,
}

impl ImageUpload {
    async fn body(&self, payload: &Value) -> Result<(usize, reqwest::Body)> {
        const IMAGE_FIELD: &str = "\"image_url\":{\"url\":\"";
        let mut json = serde_json::to_string(payload)?;
        // The application builds exactly one image_url object with an empty URL.
        // Matching an object field also avoids matches inside JSON-escaped user text.
        let (index, _) = json
            .match_indices(IMAGE_FIELD)
            .next()
            .ok_or_else(|| anyhow!("missing image field in API payload"))?;
        let suffix = json.split_off(index + IMAGE_FIELD.len());
        json.push_str(&self.prefix);

        let file = tokio::fs::File::open(&self.path).await?;
        let length = usize::try_from(file.metadata().await?.len())?;
        anyhow::ensure!(length > 0, "截图文件为空，请重新截图");
        let content_length = base64::encoded_len(length, true)
            .and_then(|encoded| encoded.checked_add(json.len()))
            .and_then(|encoded| encoded.checked_add(suffix.len()))
            .ok_or_else(|| anyhow!("截图文件过大"))?;
        // Align all intermediate reads to whole base64 groups. Only the last
        // chunk can contain padding. Reopening the file on retry resets the stream.
        const CHUNK: usize = 48 * 1024;
        let chunks = futures_util::stream::try_unfold(
            (file, length, vec![0; CHUNK], Some(suffix.into_bytes())),
            |(mut file, remaining, mut input, mut suffix)| async move {
                let count = remaining.min(CHUNK);
                if count == 0 {
                    return Ok::<_, std::io::Error>(
                        suffix.take().map(|bytes| (bytes, (file, 0, input, suffix))),
                    );
                }
                file.read_exact(&mut input[..count]).await?;
                let encoded = STANDARD.encode(&input[..count]).into_bytes();
                Ok(Some((encoded, (file, remaining - count, input, suffix))))
            },
        );
        let body = futures_util::stream::once(async { Ok(json.into_bytes()) }).chain(chunks);
        Ok((content_length, reqwest::Body::wrap_stream(body)))
    }
}

fn shared_client() -> Result<reqwest::Client> {
    let build = || {
        reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .pool_idle_timeout(Duration::from_secs(90))
            .build()
            .map_err(Into::into)
    };
    let Ok(handle) = tokio::runtime::Handle::try_current() else {
        return build();
    };
    let id = handle.id();
    static CLIENTS: OnceLock<Mutex<HashMap<tokio::runtime::Id, reqwest::Client>>> = OnceLock::new();
    let cache = CLIENTS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(client) = guard.get(&id)
    {
        return Ok(client.clone());
    }
    let client = build()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 {
            guard.clear();
        }
        guard.insert(id, client.clone());
    }
    Ok(client)
}

pub(crate) async fn stream_with_image(
    config: &Config,
    mut payload: Value,
    image: Option<&ImageUpload>,
    timeout: Duration,
    tx: &Sender<Event>,
) -> Result<String> {
    let started = Instant::now();
    let client = shared_client()?;
    tracing::debug!(
        elapsed_ms = started.elapsed().as_millis(),
        "request: HTTP client ready"
    );
    let mut attempt = 0;
    let mut usage_fallback = false;
    let mut thinking_fallback = false;
    loop {
        let request = client
            .post(config.api_url.trim())
            .timeout(timeout)
            .bearer_auth(config.api_key.trim());
        let request = if let Some(image) = image {
            let (length, body) = image.body(&payload).await?;
            request
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .header(reqwest::header::CONTENT_LENGTH, length)
                .body(body)
        } else {
            request.json(&payload)
        };
        let response = request.send().await;
        let response = match response {
            Ok(r) => r,
            Err(e) => {
                let max = if e.is_timeout() { 1 } else { 2 };
                if attempt < max {
                    tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                    attempt += 1;
                    continue;
                }
                return Err(anyhow!(if e.is_timeout() {
                    "翻译超时，请稍后重试"
                } else {
                    "网络连接失败，请检查网络和 API 地址"
                }));
            }
        };
        let status = response.status();
        if status.as_u16() == 400 {
            let thinking_is_disabled = payload
                .get("thinking")
                .and_then(|v| v.get("type"))
                .and_then(Value::as_str)
                == Some("disabled");
            let can_drop_usage = !usage_fallback && payload.get("stream_options").is_some();
            let can_drop_thinking = !thinking_fallback && thinking_is_disabled;
            if can_drop_usage || can_drop_thinking {
                let err_body = response.text().await.unwrap_or_default().to_lowercase();
                if can_drop_thinking && err_body.contains("thinking") {
                    payload.as_object_mut().unwrap().remove("thinking");
                    thinking_fallback = true;
                } else if can_drop_usage {
                    payload.as_object_mut().unwrap().remove("stream_options");
                    usage_fallback = true;
                } else {
                    payload.as_object_mut().unwrap().remove("thinking");
                    thinking_fallback = true;
                }
                continue;
            }
        }
        if !status.is_success() {
            if status.is_server_error() && attempt < 2 {
                tokio::time::sleep(Duration::from_secs(1 << attempt)).await;
                attempt += 1;
                continue;
            }
            return Err(anyhow!(http_message(status.as_u16())));
        }
        let mut result = String::new();
        if response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.contains("application/json"))
        {
            let value: Value = response
                .json()
                .await
                .map_err(|_| anyhow!("API 返回了无效的 JSON"))?;
            let mut events = Vec::new();
            decode_value(&value, &mut events)?;
            for e in events {
                if let Event::Delta(s) = &e {
                    result.push_str(s);
                }
                tx.send(e).await.map_err(|_| anyhow!("请求已取消"))?;
            }
            return Ok(result);
        }
        let mut decoder = SseDecoder::default();
        let mut bytes = response.bytes_stream();
        while let Some(chunk) = bytes.next().await {
            let chunk = chunk.map_err(|e| {
                anyhow!(if e.is_timeout() {
                    "翻译超时，请稍后重试"
                } else {
                    "网络流中断，请重新生成"
                })
            })?;
            for e in decoder.push(&chunk)? {
                if let Event::Delta(s) = &e {
                    result.push_str(s);
                }
                tx.send(e).await.map_err(|_| anyhow!("请求已取消"))?;
            }
            if decoder.done {
                break;
            }
        }
        for e in decoder.finish()? {
            if let Event::Delta(s) = &e {
                result.push_str(s);
            }
            tx.send(e).await.map_err(|_| anyhow!("请求已取消"))?;
        }
        return Ok(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_unicode_sse_and_usage() {
        let input = "data: {\"choices\":[{\"delta\":{\"content\":\"你好🌏\"}}]}\r\n\r\ndata: {\"choices\":[],\"usage\":{\"completion_tokens\":3}}\n\ndata: [DONE]\n\n";
        let mut d = SseDecoder::default();
        let mut out = Vec::new();
        for b in input.as_bytes() {
            out.extend(d.push(&[*b]).unwrap());
        }
        assert!(d.done);
        assert_eq!(out[0], Event::Delta("你好🌏".into()));
        assert!(matches!(out[1], Event::Usage(_)));
    }
    #[test]
    fn reasoning_aliases_and_unterminated_frame() {
        for alias in ["reasoning_content", "reasoning", "thinking"] {
            let mut d = SseDecoder::default();
            let line = format!("data: {}", json!({"choices":[{"delta":{alias:"思考"}}]}));
            d.push(line.as_bytes()).unwrap();
            assert_eq!(d.finish().unwrap(), vec![Event::Reasoning("思考".into())]);
        }
    }
    #[test]
    fn malformed_chunks_and_comments_are_ignored() {
        let mut d = SseDecoder::default();
        assert!(d.push(b": ping\n\ndata: invalid\n\n").unwrap().is_empty());
        assert!(
            d.push(b"data: {\"error\":{\"message\":\"secret\"}}\n\n")
                .is_err()
        );
    }
    #[test]
    fn credentials_are_redacted() {
        let s = sanitize_error("Authorization: Bearer sk-abcdef123456 api_key=mysecret sk-abcdef");
        assert!(!s.contains("mysecret"));
        assert!(!s.contains("abcdef"));
    }
    #[test]
    fn request_matches_existing_contract() {
        let enabled = build_payload(vec![json!({"role":"user","content":"hi"})], "model", true);
        assert_eq!(enabled["thinking"]["type"], "enabled");
        assert_eq!(enabled["stream_options"]["include_usage"], true);
        assert_eq!(enabled["model"], "model");

        let disabled = build_payload(vec![json!({"role":"user","content":"hi"})], "model", false);
        assert_eq!(disabled["thinking"]["type"], "disabled");
        assert_eq!(disabled["stream_options"]["include_usage"], true);
    }
    #[tokio::test]
    async fn http_stream_and_stream_options_fallback() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            for i in 0..2 {
                let (mut s, _) = listener.accept().await.unwrap();
                let mut buffer = vec![0; 16384];
                let n = s.read(&mut buffer).await.unwrap();
                let raw = String::from_utf8_lossy(&buffer[..n]);
                if i == 0 {
                    assert!(raw.contains("stream_options"));
                    s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
                } else {
                    assert!(!raw.contains("stream_options"));
                    let body = "data: {\"choices\":[{\"delta\":{\"reasoning\":\"hmm\",\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";
                    s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
                }
            }
        });
        let c = Config {
            api_key: "fake".into(),
            api_url: format!("http://{addr}"),
            ..Config::default()
        };
        let (tx, rx) = async_channel::unbounded();
        assert_eq!(
            stream(
                &c,
                build_payload(vec![], "m", false),
                Duration::from_secs(3),
                &tx
            )
            .await
            .unwrap(),
            "ok"
        );
        server.await.unwrap();
        assert_eq!(rx.recv().await.unwrap(), Event::Reasoning("hmm".into()));
        assert_eq!(rx.recv().await.unwrap(), Event::Delta("ok".into()));
    }
}
