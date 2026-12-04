use crate::{
    api::{self, Event},
    cli::Tab,
    config::Config,
    history::History,
    prompts::*,
};
use anyhow::Result;
use async_channel::{Receiver, Sender};
use base64::engine::general_purpose::STANDARD;
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::{Arc, LazyLock};

static CODE_REGEXES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    CODE_PATTERNS
        .iter()
        .map(|p| {
            RegexBuilder::new(p)
                .case_insensitive(
                    ["error", "traceback", "failed", "warning"]
                        .iter()
                        .any(|w| p.to_lowercase().contains(w)),
                )
                .build()
                .unwrap()
        })
        .collect()
});
pub fn has_chinese(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}
pub fn should_translate(s: &str) -> bool {
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    letters > 0 && s.chars().filter(char::is_ascii_alphabetic).count() as f64 / letters as f64 > 0.5
}
pub fn is_code_or_error(s: &str) -> bool {
    if CODE_REGEXES.iter().any(|r| r.is_match(s)) {
        return true;
    }
    let lines = s.split('\n').collect::<Vec<_>>();
    lines.len() > 2
        && lines
            .iter()
            .filter(|l| l.starts_with("    ") || l.starts_with('\t'))
            .count() as f64
            / lines.len() as f64
            > 0.4
}
pub fn resolve_tab(s: &str, requested: Tab) -> Tab {
    if requested != Tab::Auto {
        requested
    } else if is_code_or_error(s) {
        Tab::Explain
    } else if should_translate(s) {
        Tab::Translate
    } else {
        Tab::Explain
    }
}
pub fn translate_prompt(s: &str) -> String {
    let language = if has_chinese(s) { "英文" } else { "中文" };
    format!(
        "你是一名专业翻译。请将用户提供的文本翻译成{language}。只输出翻译结果，不要输出解释或其他内容。如果文本已经是{language}，请原样返回。保留原始格式。"
    )
}
pub fn explain_prompt(s: &str, detailed: bool) -> (&'static str, &'static str) {
    match (is_code_or_error(s), detailed) {
        (true, true) => (
            CODE_EXPLAIN_DETAILED_PROMPT,
            CODE_EXPLAIN_DETAILED_PROMPT_VERSION,
        ),
        (true, false) => (CODE_EXPLAIN_PROMPT, CODE_EXPLAIN_PROMPT_VERSION),
        (false, true) => (EXPLAIN_DETAILED_PROMPT, EXPLAIN_DETAILED_PROMPT_VERSION),
        (false, false) => (EXPLAIN_PROMPT, EXPLAIN_PROMPT_VERSION),
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Message {
    pub role: String,
    pub content: String,
}
impl Message {
    pub fn user(s: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: s.into(),
        }
    }
    pub fn assistant(s: impl Into<String>) -> Self {
        Self {
            role: "assistant".into(),
            content: s.into(),
        }
    }
}
#[derive(Clone)]
pub struct Request {
    pub tab: Tab,
    pub source: String,
    pub translated: String,
    pub explanation: String,
    pub vision_result: String,
    pub history: Vec<Message>,
    pub input: String,
    pub image: Option<crate::desktop::Screenshot>,
    pub first_vision: bool,
    pub model: String,
    pub thinking: bool,
    pub detailed: bool,
    pub include_context: bool,
    pub use_cache: bool,
}
impl Default for Request {
    fn default() -> Self {
        Self {
            tab: Tab::Translate,
            source: String::new(),
            translated: String::new(),
            explanation: String::new(),
            vision_result: String::new(),
            history: vec![],
            input: String::new(),
            image: None,
            first_vision: false,
            model: crate::config::DEFAULT_MODEL.into(),
            thinking: false,
            detailed: false,
            include_context: true,
            use_cache: true,
        }
    }
}
pub fn encode_image(path: &std::path::Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut data_url = image_url_prefix(path).into_bytes();
    let length = usize::try_from(file.metadata()?.len())?;
    if let Some(encoded_len) = base64::encoded_len(length, true) {
        data_url.try_reserve_exact(encoded_len)?;
    }
    let mut encoder = base64::write::EncoderWriter::new(data_url, &STANDARD);
    let read = std::io::copy(&mut file, &mut encoder)?;
    anyhow::ensure!(read > 0, "截图文件为空，请重新截图");
    Ok(String::from_utf8(encoder.finish()?)?)
}

fn image_url_prefix(path: &std::path::Path) -> String {
    let mime = match path
        .extension()
        .and_then(|x| x.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => "image/png",
    };
    format!("data:{mime};base64,")
}

fn image_content(text: &str, image: String) -> Value {
    let mut part = json!({"type":"image_url","image_url":{}});
    part["image_url"]["url"] = Value::String(image);
    Value::Array(vec![json!({"type":"text","text":text}), part])
}
impl Request {
    pub const TEXT_CONFIRMATION_LIMIT: usize = 1000;

    /// Count the text actually sent, including context and history, but not
    /// system instructions or the image's base64 representation.
    pub fn upload_text_chars(&self) -> Result<usize> {
        let messages = self.messages_with_image(|_| Ok(String::new()))?;
        Ok(messages
            .iter()
            .filter(|message| message["role"] != "system")
            .map(|message| {
                let content = &message["content"];
                if let Some(text) = content.as_str() {
                    text.chars().count()
                } else {
                    content
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|part| part["type"] == "text")
                        .filter_map(|part| part["text"].as_str())
                        .map(|text| text.chars().count())
                        .sum()
                }
            })
            .sum())
    }

    pub fn messages(&self) -> Result<Vec<Value>> {
        self.messages_with_image(encode_image)
    }

    fn messages_with_image(
        &self,
        image_url: impl FnOnce(&std::path::Path) -> Result<String>,
    ) -> Result<Vec<Value>> {
        let pair = |system: String, user: Value| {
            vec![
                json!({"role":"system","content":system}),
                json!({"role":"user","content":user}),
            ]
        };
        if self.tab == Tab::Translate {
            return Ok(pair(translate_prompt(&self.source), json!(self.source)));
        }
        if self.tab == Tab::Explain {
            return Ok(pair(
                explain_prompt(&self.source, self.detailed).0.into(),
                json!(self.source),
            ));
        }
        let vision = self.tab == Tab::Vision;
        if vision && self.first_vision {
            let image = image_url(
                &self
                    .image
                    .as_ref()
                    .ok_or_else(|| anyhow::anyhow!("未找到截图文件，请重新截图"))?
                    .path,
            )?;
            return Ok(pair(
                if self.detailed {
                    VISION_DETAILED_PROMPT
                } else {
                    VISION_PROMPT
                }
                .into(),
                image_content("请分析这张截图。", image),
            ));
        }
        let mut messages = vec![
            json!({"role":"system","content":if vision{VISION_CHAT_SYSTEM_PROMPT}else{CHAT_SYSTEM_PROMPT}}),
        ];
        if self.include_context {
            if vision {
                if let Some(shot) = &self.image {
                    let image = image_url(&shot.path)?;
                    let mut message = json!({"role":"user"});
                    message["content"] =
                        image_content("以下是用户截取的屏幕截图，后续对话都围绕它进行：", image);
                    messages.push(message);
                    messages.push(json!({"role":"assistant","content":"好的，我已看到这张截图，请问有什么问题？"}));
                }
            } else {
                let mut parts = Vec::new();
                for (label, s) in [
                    ("原文", &self.source),
                    ("译文", &self.translated),
                    ("解释", &self.explanation),
                    ("识图结果", &self.vision_result),
                ] {
                    if !s.is_empty() {
                        parts.push(format!("{label}：{s}"));
                    }
                }
                if !parts.is_empty() {
                    messages.push(json!({"role":"user","content":format!("上下文信息如下：\n{}",parts.join("\n"))}));
                    messages.push(json!({"role":"assistant","content":"好的，我已了解这段文字的上下文，请问你有什么问题？"}));
                }
            }
        }
        for m in &self.history {
            messages.push(serde_json::to_value(m)?);
        }
        messages.push(json!({"role":"user","content":self.input}));
        Ok(messages)
    }
    pub fn cache_version(&self) -> Option<&'static str> {
        if !self.use_cache || self.thinking {
            return None;
        }
        match self.tab {
            Tab::Translate => Some(TRANSLATE_PROMPT_VERSION),
            Tab::Explain => Some(explain_prompt(&self.source, self.detailed).1),
            _ => None,
        }
    }
}
#[derive(Clone)]
pub struct Service {
    pub history: Option<Arc<History>>,
}

/// A request can run while the UI starts. Its bounded queue retains early
/// events, and dropping the owner cancels even a request not yet attached to a page.
pub struct RequestTask {
    job: tokio::task::JoinHandle<()>,
    events: Receiver<Event>,
}
impl RequestTask {
    pub fn events(&self) -> Receiver<Event> {
        self.events.clone()
    }

    pub fn abort(&self) {
        self.job.abort();
    }
}
impl Drop for RequestTask {
    fn drop(&mut self) {
        self.abort();
    }
}

impl Service {
    pub fn start(
        &self,
        config: Config,
        request: Request,
        runtime: &tokio::runtime::Handle,
    ) -> RequestTask {
        let (tx, events) = async_channel::bounded(128);
        let service = self.clone();
        let job = runtime.spawn(async move { service.execute(config, request, tx).await });
        RequestTask { job, events }
    }

    pub async fn execute(&self, config: Config, request: Request, tx: Sender<Event>) {
        let result = self.execute_inner(&config, &request, &tx).await;
        let event = match result {
            Ok(()) => Event::Done,
            Err(e) => Event::Error(api::sanitize_error(&e.to_string())),
        };
        let _ = tx.send(event).await;
    }
    async fn execute_inner(
        &self,
        config: &Config,
        request: &Request,
        tx: &Sender<Event>,
    ) -> Result<()> {
        if let (Some(h), Some(v)) = (&self.history, request.cache_version()) {
            match h.lookup(&request.source, &request.model, v) {
                Ok(Some(s)) => {
                    tx.send(Event::Cached).await?;
                    tx.send(Event::Delta(s)).await?;
                    return Ok(());
                }
                Err(e) => tracing::warn!("缓存读取失败: {}", api::sanitize_error(&e.to_string())),
                _ => {}
            }
        }
        let mut attachment = None;
        let messages = request.messages_with_image(|path| {
            attachment = Some((path.to_owned(), image_url_prefix(path)));
            Ok(String::new())
        })?;
        let payload = api::build_payload(messages, &request.model, request.thinking);
        let upload = attachment.map(|(path, prefix)| api::ImageUpload { path, prefix });
        let result = api::stream_with_image(
            config,
            payload,
            upload.as_ref(),
            config.request_timeout(
                request.thinking,
                request.detailed,
                request.tab == Tab::Chat,
                request.tab == Tab::Vision,
            ),
            tx,
        )
        .await?;
        anyhow::ensure!(
            !result.trim().is_empty(),
            "模型未返回正文，请重试或更换模型"
        );
        if let (Some(h), Some(v)) = (&self.history, request.cache_version()) {
            if let Err(e) = h.save(&request.source, result.trim(), &request.model, v) {
                tracing::warn!("缓存保存失败: {}", api::sanitize_error(&e.to_string()));
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upload_text_counts_unicode_characters_and_includes_context_and_history() {
        let mut request = Request {
            source: "你".repeat(1000),
            ..Request::default()
        };
        assert_eq!(
            request.upload_text_chars().unwrap(),
            Request::TEXT_CONFIRMATION_LIMIT
        );
        request.source.push('🌏');
        assert_eq!(request.upload_text_chars().unwrap(), 1001);
        request.tab = Tab::Chat;
        request.include_context = false;
        request.input = "问".repeat(600);
        request.history = vec![Message::user("答".repeat(401))];
        assert_eq!(request.upload_text_chars().unwrap(), 1001);
        request.include_context = true;
        assert!(request.upload_text_chars().unwrap() > 2002);
    }

    #[test]
    fn upload_text_count_does_not_read_or_count_image_bytes() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("image.png");
        std::fs::write(&path, b"fixture").unwrap();
        let image = crate::desktop::Screenshot::existing(path.clone()).unwrap();
        std::fs::remove_file(path).unwrap();
        let request = Request {
            tab: Tab::Vision,
            first_vision: true,
            image: Some(image),
            source: "unused".repeat(1000),
            ..Request::default()
        };
        assert!(request.upload_text_chars().unwrap() < Request::TEXT_CONFIRMATION_LIMIT);
    }

    #[test]
    fn routing_and_languages() {
        assert_eq!(resolve_tab("Hello there", Tab::Auto), Tab::Translate);
        assert_eq!(resolve_tab("你好", Tab::Auto), Tab::Explain);
        assert_eq!(resolve_tab("def foo():\n    pass", Tab::Auto), Tab::Explain);
        assert_eq!(resolve_tab("hello", Tab::Chat), Tab::Chat);
        assert!(translate_prompt("你好").contains("翻译成英文"));
        assert!(translate_prompt("hello").contains("翻译成中文"));
    }
    #[test]
    fn prompts_and_cache_versions_are_separate() {
        assert_eq!(explain_prompt("abc", false).1, "explain:v2");
        assert_eq!(
            explain_prompt("TypeError: boom", true).1,
            "code-explain-detailed:v2"
        );
        assert!(
            Request {
                thinking: true,
                ..Request::default()
            }
            .cache_version()
            .is_none()
        );
    }
    #[test]
    fn chat_context_can_be_cleared() {
        let r = Request {
            tab: Tab::Chat,
            source: "secret context".into(),
            input: "question".into(),
            include_context: false,
            ..Request::default()
        };
        let s = serde_json::to_string(&r.messages().unwrap()).unwrap();
        assert!(!s.contains("secret context"));
        assert!(s.contains("question"));
    }
    #[test]
    fn screenshot_included_in_every_followup_but_can_be_disabled() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.png");
        std::fs::write(&p, b"test-png").unwrap();
        let mut r = Request {
            tab: Tab::Vision,
            image: Some(crate::desktop::Screenshot::existing(p).unwrap()),
            input: "more".into(),
            ..Request::default()
        };
        assert!(
            serde_json::to_string(&r.messages().unwrap())
                .unwrap()
                .contains("data:image/png;base64,")
        );
        r.include_context = false;
        assert!(
            !serde_json::to_string(&r.messages().unwrap())
                .unwrap()
                .contains("image_url")
        );
    }
    #[tokio::test]
    async fn cache_hit_never_accesses_network() {
        let d = tempfile::tempdir().unwrap();
        let h = Arc::new(History::open(d.path()).unwrap());
        h.save("test", "cached", "deepseek-flash", "translate:v2")
            .unwrap();
        let service = Service { history: Some(h) };
        let (tx, rx) = async_channel::unbounded();
        service
            .execute(
                Config {
                    api_url: "http://127.0.0.1:1".into(),
                    ..Config::default()
                },
                Request {
                    source: "test".into(),
                    ..Request::default()
                },
                tx,
            )
            .await;
        assert_eq!(rx.recv().await.unwrap(), Event::Cached);
        assert_eq!(rx.recv().await.unwrap(), Event::Delta("cached".into()));
        assert_eq!(rx.recv().await.unwrap(), Event::Done);
    }

    #[tokio::test]
    async fn startup_cache_result_survives_late_ui_attachment() {
        let d = tempfile::tempdir().unwrap();
        let history = Arc::new(History::open(d.path()).unwrap());
        history
            .save("test", "cached", "deepseek-flash", "translate:v2")
            .unwrap();
        let task = Service {
            history: Some(history),
        }
        .start(
            Config {
                api_url: "http://127.0.0.1:1".into(),
                ..Config::default()
            },
            Request {
                source: "test".into(),
                ..Request::default()
            },
            &tokio::runtime::Handle::current(),
        );
        // Simulate window initialization finishing after the backend request.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while !task.job.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        let events = task.events();
        assert_eq!(events.recv().await.unwrap(), Event::Cached);
        assert_eq!(events.recv().await.unwrap(), Event::Delta("cached".into()));
        assert_eq!(events.recv().await.unwrap(), Event::Done);
        assert!(events.recv().await.is_err());
    }
}
