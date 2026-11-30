use clap::{Parser, ValueEnum};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Tab {
    #[default]
    Auto,
    Translate,
    Explain,
    Chat,
    Vision,
}
impl Tab {
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动",
            Self::Translate => "翻译",
            Self::Explain => "解释",
            Self::Chat => "对话",
            Self::Vision => "识图",
        }
    }
}
#[derive(Parser, Debug)]
#[command(version, about = "原生 Rust/GPUI AI 划词翻译、解释、对话与识图")]
pub struct Args {
    /// Register desktop entries, URL handling and calibre integration.
    #[arg(long)]
    pub register: bool,
    #[arg(long, conflicts_with = "vision")]
    pub text: Option<String>,
    #[arg(short = 'i', long)]
    pub vision: bool,
    #[arg(long, value_enum, default_value = "auto")]
    pub tab: Tab,
    /// Open a pop-translate:// URL (also used by the desktop URL handler).
    pub url: Option<String>,
    /// Use an isolated configuration directory.
    #[arg(long)]
    pub config_dir: Option<std::path::PathBuf>,
    /// Open without reading or changing the clipboard.
    #[arg(long)]
    pub empty: bool,
}
pub fn parse_url(raw: &str) -> anyhow::Result<(Tab, String)> {
    let u = url::Url::parse(raw)?;
    anyhow::ensure!(u.scheme() == "pop-translate", "unsupported URL scheme");
    let candidate = u
        .host_str()
        .unwrap_or_else(|| u.path().trim_start_matches('/'))
        .to_lowercase();
    let tab = match candidate.as_str() {
        "translate" => Tab::Translate,
        "chat" => Tab::Chat,
        "auto" => Tab::Auto,
        _ => Tab::Explain,
    };
    let q = u.query_pairs().collect::<Vec<_>>();
    for key in ["q", "text"] {
        if let Some((_, v)) = q.iter().find(|(k, v)| k == key && !v.trim().is_empty()) {
            return Ok((tab, v.trim().into()));
        }
    }
    let text = u
        .fragment()
        .map(|f| {
            url::form_urlencoded::parse(format!("q={}", f.replace('+', "%2B")).as_bytes())
                .next()
                .map(|(_, v)| v.trim().to_owned())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    Ok((tab, text))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibre_url_decodes_without_shell() {
        let (t, s) =
            parse_url("pop-translate://explain?q=%E4%BD%A0%E5%A5%BD%20%26%20%24%28echo%20x%29")
                .unwrap();
        assert_eq!(t, Tab::Explain);
        assert_eq!(s, "你好 & $(echo x)");
        assert!(parse_url("https://example.com").is_err());
    }
    #[test]
    fn fragment_and_fallback() {
        assert_eq!(
            parse_url("pop-translate://invalid#C%2B%2B").unwrap(),
            (Tab::Explain, "C++".into())
        );
        assert_eq!(
            parse_url("pop-translate://chat?q=&text=hello").unwrap(),
            (Tab::Chat, "hello".into())
        );
    }
}
