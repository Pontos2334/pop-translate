use clap::Parser;
use pop_translate::{
    cli::{Args, Tab},
    config::Config,
    desktop, service,
};

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_env("POP_TRANSLATE_LOG_LEVEL")
                .unwrap_or_else(|_| "warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    let directory = args.config_dir.clone().unwrap_or_else(Config::directory);
    let config = Config::load(&directory);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    if args.register {
        let home = std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("HOME is not set"))?;
        runtime.block_on(pop_translate::integrations::register(
            &std::env::current_exe()?,
            &home,
        ))?;
        return Ok(());
    }
    let mut tab = args.tab;
    let mut source = String::new();
    let mut screenshot = None;
    if let Some(url) = args.url {
        let (t, s) = pop_translate::cli::parse_url(&url)?;
        tab = t;
        source = s;
        if source.is_empty() {
            return Ok(());
        }
    } else if let Some(s) = args.text {
        source = s.trim().into();
        if source.is_empty() {
            return Ok(());
        }
    } else if config.has_api_key() && args.vision {
        screenshot = runtime.block_on(desktop::capture_screenshot())?;
        if screenshot.is_none() {
            return Ok(());
        }
    } else if config.has_api_key() && !args.empty {
        let selection = runtime.block_on(async {
            desktop::simulate_copy().await;
            desktop::get_selection().await
        })?;
        match selection {
            Some(desktop::Selection::Text(text)) => {
                let _ = runtime.block_on(desktop::copy_text(&text));
                source = text;
            }
            Some(desktop::Selection::Image(image)) => screenshot = Some(image),
            None => return Ok(()),
        }
    }
    if screenshot.is_some() || args.vision {
        tab = Tab::Vision;
    } else {
        tab = service::resolve_tab(&source, tab);
    }
    #[cfg(feature = "gui")]
    let result = pop_translate::ui::run(
        config,
        directory,
        runtime.handle().clone(),
        source,
        tab,
        screenshot,
    );
    #[cfg(not(feature = "gui"))]
    let result = {
        let _ = (config, directory, source, tab, screenshot);
        Err(anyhow::anyhow!(
            "此构建未启用 GPUI；请使用 cargo run -- --empty"
        ))
    };
    runtime.shutdown_timeout(std::time::Duration::from_secs(2));
    result
}
