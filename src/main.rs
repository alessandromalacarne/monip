use std::sync::Arc;

use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::config::Config;
use monip::pluggy::HttpPluggyClient;
use monip::sqlite::SqliteStore;
use monip::sync::{ImportStore, PluggySync};
use monip::transaction::TransactionStore;

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env().map_err(std::io::Error::other)?;
    let store = Arc::new(SqliteStore::connect(&config.database_url).await?);
    let accounts: Arc<dyn AccountStore> = store.clone();
    let categories: Arc<dyn CategoryStore> = store.clone();
    let import_store: Arc<dyn ImportStore> = store.clone();
    let transactions: Arc<dyn TransactionStore> = store;
    let state = AppState::new(
        accounts.clone(),
        categories,
        transactions.clone(),
        config.token.clone(),
    )
    .with_web_dir(config.web_dir.clone());
    let state = match &config.pluggy {
        Some(pluggy) => {
            let client = HttpPluggyClient::new(
                pluggy.base_url.clone(),
                pluggy.client_id.clone(),
                pluggy.client_secret.clone(),
            )?;
            let sync = Arc::new(PluggySync::new(
                Arc::new(client),
                pluggy.item_id.clone(),
                import_store,
            ));
            state.with_pluggy_sync(Some(sync))
        }
        None => state,
    };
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

    #[test]
    fn web_ui_mode_reports_ui_when_index_exists() {
        let dir = std::env::temp_dir().join(format!("monip-mode-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.html"), "shell").unwrap();
        let label = web_ui_mode(dir.to_str().unwrap());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(label.contains("web UI"), "{label}");
    }

    #[test]
    fn web_ui_mode_reports_api_only_when_index_missing() {
        let dir = std::env::temp_dir().join("monip-mode-test-absent");
        let _ = std::fs::remove_dir_all(&dir);
        let label = web_ui_mode(dir.to_str().unwrap());
        assert!(label.contains("API-only"), "{label}");
    }
}
