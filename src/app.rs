use std::sync::Arc;

use crate::account::AccountStore;
use crate::api::AppState;
use crate::category::CategoryStore;
use crate::config::Config;
use crate::payment_method::PaymentMethodStore;
#[cfg(feature = "pluggy")]
use crate::pluggy::HttpPluggyClient;
use crate::sqlite::SqliteStore;
#[cfg(feature = "pluggy")]
use crate::sync::{ImportStore, PluggySync};
use crate::transaction::TransactionStore;

/// Build the application state from a config: connect the SQLite store,
/// wire it as every store trait, and attach Pluggy sync when the
/// `pluggy` feature is on. Composition root shared by the server binary
/// (`src/main.rs`) and any other embedder (e.g. a desktop shell) so the
/// wiring exists in exactly one place.
pub async fn build_app_state(config: &Config) -> Result<AppState, Box<dyn std::error::Error>> {
    let store = Arc::new(SqliteStore::connect(&config.database_url).await?);
    build_app_state_with_store(config, store)
}

/// Like [`build_app_state`] but with an already-connected store. Embedders
/// that pick the database location themselves (e.g. a desktop shell using
/// its platform data directory) connect via `SqliteStore::connect_path`
/// and pass the store in; `config.database_url` is then unused.
pub fn build_app_state_with_store(
    config: &Config,
    store: Arc<SqliteStore>,
) -> Result<AppState, Box<dyn std::error::Error>> {
    let accounts: Arc<dyn AccountStore> = store.clone();
    let categories: Arc<dyn CategoryStore> = store.clone();
    let transactions: Arc<dyn TransactionStore> = store.clone();
    let payment_methods: Arc<dyn PaymentMethodStore> = store.clone();
    let state = AppState::new(
        accounts.clone(),
        categories,
        transactions.clone(),
        payment_methods,
        config.token.clone(),
    )
    .with_web_dir(config.web_dir.clone());
    #[cfg(feature = "pluggy")]
    let state = {
        let import_store: Arc<dyn ImportStore> = store;
        let client = HttpPluggyClient::new(config.pluggy_base_url.clone())?;
        let sync = Arc::new(PluggySync::new(Arc::new(client), import_store));
        state.with_pluggy_sync(Some(sync))
    };
    Ok(state)
}
