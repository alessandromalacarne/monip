use std::sync::Arc;

use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::config::Config;
use monip::sqlite::SqliteStore;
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
    let transactions: Arc<dyn TransactionStore> = store;
    let state = AppState::new(accounts, categories, transactions, config.token.clone())
        .with_web_dir(config.web_dir.clone());
    let listener = tokio::net::TcpListener::bind(&config.bind).await?;
    println!("listening on {}", listener.local_addr()?);
    axum::serve(listener, router(state))
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}
