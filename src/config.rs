use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

pub const DEFAULT_MODEL: &str = "deepseek-flash";
pub const DEFAULT_URL: &str = "https://api.deepseek.com/chat/completions";
pub const DEFAULT_THEME: &str = "lavender";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub api_key: String,
    pub api_url: String,
    pub model: String,
    pub vision_model: String,
    pub timeout: u64,
    pub theme: String,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            api_url: DEFAULT_URL.into(),
            model: DEFAULT_MODEL.into(),
            vision_model: DEFAULT_MODEL.into(),
            timeout: 60,
            theme: DEFAULT_THEME.into(),
        }
    }
}
impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("api_key", &"[REDACTED]")
            .field("model", &self.model)
            .field("vision_model", &self.vision_model)
            .field("timeout", &self.timeout)
            .field("theme", &self.theme)
            .finish()
    }
}
impl Config {
    pub fn directory() -> PathBuf {
        std::env::var_os("POP_TRANSLATE_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                    .join(".config/pop-translate")
            })
    }
    pub fn load(directory: &Path) -> Self {
        let env = std::env::vars()
            .filter(|(k, _)| k.starts_with("POP_TRANSLATE_"))
            .collect();
        Self::load_with_env(directory, &env)
    }
    pub fn load_with_env(directory: &Path, env: &HashMap<String, String>) -> Self {
        let mut result = Self::default();
        if let Ok(bytes) = fs::read(directory.join("config.json")) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                for (key, target) in [
                    ("api_key", &mut result.api_key),
                    ("api_url", &mut result.api_url),
                    ("model", &mut result.model),
                    ("vision_model", &mut result.vision_model),
                    ("theme", &mut result.theme),
                ] {
                    if let Some(s) = value
                        .get(key)
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                    {
                        *target = s.to_owned();
                    }
                }
                if let Some(n) = value
                    .get("timeout")
                    .and_then(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
                    .filter(|n| *n > 0)
                {
                    result.timeout = if n == 15 { 60 } else { n };
                }
            }
        }
        if ["deepseek-chat", "deepseek-reasoner", "deepseek-v4-flash"]
            .contains(&result.model.as_str())
        {
            result.model = DEFAULT_MODEL.into();
        }
        if result.vision_model == "deepseek-v4-flash-vision-exp" {
            result.vision_model = DEFAULT_MODEL.into();
        }
        for (key, target) in [
            ("POP_TRANSLATE_API_KEY", &mut result.api_key),
            ("POP_TRANSLATE_API_URL", &mut result.api_url),
            ("POP_TRANSLATE_MODEL", &mut result.model),
            ("POP_TRANSLATE_VISION_MODEL", &mut result.vision_model),
            ("POP_TRANSLATE_THEME", &mut result.theme),
        ] {
            if let Some(value) = env.get(key).filter(|v| !v.is_empty()) {
                *target = value.clone();
            }
        }
        result
    }
    pub fn has_api_key(&self) -> bool {
        !self.api_key.trim().is_empty()
    }
    pub fn validate(&self) -> Result<()> {
        anyhow::ensure!(self.has_api_key(), "请输入 API Key");
        let u = url::Url::parse(self.api_url.trim()).context("API 地址格式无效")?;
        anyhow::ensure!(
            matches!(u.scheme(), "http" | "https") && u.host_str().is_some(),
            "API 地址必须为 HTTP 或 HTTPS 地址"
        );
        anyhow::ensure!(!self.model.trim().is_empty(), "请输入模型名称");
        anyhow::ensure!(!self.vision_model.trim().is_empty(), "请输入视觉模型名称");
        Ok(())
    }
    pub fn save(&self, directory: &Path) -> Result<()> {
        self.validate()?;
        fs::create_dir_all(directory).context("无法创建配置目录")?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        use std::io::Write;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(directory.join("config.json"))
            .context("保存配置失败")?;
        Ok(())
    }
    pub fn request_timeout(
        &self,
        thinking: bool,
        detailed: bool,
        chat: bool,
        vision: bool,
    ) -> Duration {
        Duration::from_secs(self.timeout.max(if thinking {
            240
        } else if vision && detailed {
            240
        } else if vision {
            120
        } else if detailed || chat {
            90
        } else {
            0
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_migrate_and_env_wins() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("config.json"),r#"{"model":"deepseek-chat","vision_model":"deepseek-v4-flash-vision-exp","timeout":15,"api_key":"saved"}"#).unwrap();
        let c = Config::load_with_env(
            d.path(),
            &HashMap::from([("POP_TRANSLATE_MODEL".into(), "custom".into())]),
        );
        assert_eq!(c.model, "custom");
        assert_eq!(c.vision_model, DEFAULT_MODEL);
        assert_eq!(c.timeout, 60);
        assert_eq!(c.api_key, "saved");
        assert!(!format!("{c:?}").contains("saved"));
    }
    #[test]
    fn save_roundtrip_and_bad_file() {
        let d = tempfile::tempdir().unwrap();
        let c = Config {
            api_key: "test".into(),
            theme: "aqua".into(),
            ..Config::default()
        };
        c.save(d.path()).unwrap();
        let loaded = Config::load_with_env(d.path(), &HashMap::new());
        assert_eq!(loaded.api_key, "test");
        assert_eq!(loaded.theme, "aqua");
        assert_eq!(
            Config::load_with_env(
                d.path(),
                &HashMap::from([("POP_TRANSLATE_THEME".into(), "peach".into())])
            )
            .theme,
            "peach"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(d.path().join("config.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
        fs::write(d.path().join("config.json"), "not json").unwrap();
        let fallback = Config::load_with_env(d.path(), &HashMap::new());
        assert_eq!(fallback.model, DEFAULT_MODEL);
        assert_eq!(fallback.theme, DEFAULT_THEME);
    }
}
