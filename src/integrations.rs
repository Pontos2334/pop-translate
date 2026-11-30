use anyhow::{Context, Result};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Preserve unrelated calibre preferences and create the same one-time backup as GTK.
pub fn configure_calibre(path: &Path) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let bytes = fs::read(path)?;
    let mut value: serde_json::Value =
        serde_json::from_slice(&bytes).context("calibre 配置不是有效 JSON")?;
    let object = value
        .as_object_mut()
        .context("calibre 配置必须为 JSON 对象")?;
    const URL: &str = "pop-translate://explain?q={q}";
    if object.get("net_search_url").and_then(|v| v.as_str()) == Some(URL) {
        return Ok(true);
    }
    object.insert("net_search_url".into(), URL.into());
    let backup = path.with_file_name(format!(
        "{}.bak-pop-translate",
        path.file_name().unwrap().to_string_lossy()
    ));
    if !backup.exists() {
        fs::copy(path, &backup)?;
    }
    let directory = path.parent().context("无效的 calibre 配置路径")?;
    let mut temp = tempfile::NamedTempFile::new_in(directory)?;
    use std::io::Write;
    temp.write_all(&serde_json::to_vec_pretty(&value)?)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(true)
}
pub async fn register(binary: &Path, home: &Path) -> Result<()> {
    let desktop_dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".local/share"))
        .join("applications");
    fs::create_dir_all(&desktop_dir)?;
    // Desktop Entry's Exec syntax needs escaping independently of shell quoting.
    let exe = binary
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('`', "\\`")
        .replace('$', "\\$")
        .replace('%', "%%");
    fs::write(
        desktop_dir.join("pop-translate-url.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Pop Translate URL Handler\nExec=\"{exe}\" %u\nNoDisplay=true\nTerminal=false\nMimeType=x-scheme-handler/pop-translate;\n"
        ),
    )?;
    fs::write(
        desktop_dir.join("pop-translate.desktop"),
        format!(
            "[Desktop Entry]\nType=Application\nName=Pop Translate\nComment=AI translation, explanation, chat and screenshot analysis\nExec=\"{exe}\" --empty\nTerminal=false\nCategories=Utility;Education;\nStartupWMClass=com.translate.popup\n"
        ),
    )?;
    if which::which("xdg-mime").is_ok() {
        let out = crate::desktop::run(
            "xdg-mime",
            &[
                "default",
                "pop-translate-url.desktop",
                "x-scheme-handler/pop-translate",
            ],
            None,
            10,
        )
        .await?;
        anyhow::ensure!(out.status.success(), "URL 处理器注册失败");
    }
    match configure_calibre(&home.join(".config/calibre/viewer-webengine.json")) {
        Ok(true) => println!("已配置 calibre 阅读器 URL"),
        Ok(false) => {
            println!("未找到 calibre 阅读器配置，可手动设置 pop-translate://explain?q={{q}}")
        }
        Err(e) => tracing::warn!("calibre 配置未修改：{e}"),
    }
    println!("已注册应用入口及 pop-translate:// URL 处理器");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calibre_backup_is_idempotent_and_preserves_unrelated_settings() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("viewer-webengine.json");
        let original = r#"{"font_size":22,"net_search_url":"https://old"}"#;
        fs::write(&p, original).unwrap();
        assert!(configure_calibre(&p).unwrap());
        assert!(configure_calibre(&p).unwrap());
        let v: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        assert_eq!(v["font_size"], 22);
        assert_eq!(v["net_search_url"], "pop-translate://explain?q={q}");
        assert_eq!(
            fs::read_to_string(d.path().join("viewer-webengine.json.bak-pop-translate")).unwrap(),
            original
        );
    }
    #[test]
    fn invalid_calibre_is_never_overwritten() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.json");
        fs::write(&p, "invalid").unwrap();
        assert!(configure_calibre(&p).is_err());
        assert_eq!(fs::read_to_string(p).unwrap(), "invalid");
    }
}
