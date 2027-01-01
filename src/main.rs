use monip::api::router;
use monip::app::build_app_state;
use monip::config::Config;

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env().map_err(std::io::Error::other)?;
    let state = build_app_state(&config).await?;
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    println!(
        "listening on {} ({})",
        listener.local_addr()?,
        web_ui_mode(&config.web_dir)
    );
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

#[cfg(feature = "embed-web")]
fn web_ui_mode(_web_dir: &str) -> String {
    "web UI embedded in binary".to_string()
}

#[cfg(not(feature = "embed-web"))]
fn web_ui_mode(web_dir: &str) -> String {
    if std::path::Path::new(web_dir).join("index.html").is_file() {
        format!("web UI from {web_dir}")
    } else {
        format!("API-only mode (no index.html in {web_dir})")
    }
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::web_ui_mode;

    #[cfg(not(feature = "embed-web"))]
    #[test]
    fn web_ui_mode_reports_ui_when_index_exists() {
        let dir = std::env::temp_dir().join(format!("monip-mode-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), "shell").unwrap();
        let label = web_ui_mode(dir.to_str().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(label.contains("web UI"), "{label}");
    }

    #[cfg(not(feature = "embed-web"))]
    #[test]
    fn web_ui_mode_reports_api_only_when_index_missing() {
        let dir = std::env::temp_dir().join("monip-mode-test-absent");
        let _ = std::fs::remove_dir_all(&dir);
        let label = web_ui_mode(dir.to_str().unwrap());
        assert!(label.contains("API-only"), "{label}");
    }

    #[cfg(feature = "embed-web")]
    #[test]
    fn web_ui_mode_reports_embedded_when_feature_on() {
        // Exact label, independent of web_dir: embed-web ignores the
        // filesystem path entirely (unlike the non-embed branch, whose
        // label varies with what is on disk at web_dir).
        for web_dir in ["web/dist", "/does/not/matter", ""] {
            assert_eq!(web_ui_mode(web_dir), "web UI embedded in binary");
        }
    }
}
