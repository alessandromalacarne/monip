mod token;

use std::sync::Arc;

use monip::api::router;
use monip::app::build_app_state_with_store;
use monip::config::Config;
use monip::sqlite::SqliteStore;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

/// Run the desktop app: a Tauri window onto the Monip server embedded in
/// this process (loopback only, random port). The ledger database and the
/// per-install bearer token live in the platform app-data directory; the
/// token is injected into the page's localStorage before first paint, so
/// the usual login gate passes without user input.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            let auth_token = token::load_or_create(&dir)?;
            let config = desktop_config(&auth_token);
            let db_path = dir.join("monip.db");

            let (state, listener) = tauri::async_runtime::block_on(async move {
                let store = Arc::new(SqliteStore::connect_path(&db_path).await?);
                let state = build_app_state_with_store(&config, store)?;
                let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
                Ok::<_, Box<dyn std::error::Error>>((state, listener))
            })?;
            let addr = listener.local_addr()?;
            tauri::async_runtime::spawn(async move {
                if let Err(err) = axum::serve(listener, router(state)).await {
                    eprintln!("monip desktop server error: {err}");
                }
            });

            let url = format!("http://{addr}/");
            let script = format!(
                "try {{ localStorage.setItem('monip:token', {}); }} catch (e) {{}}",
                serde_json::to_string(&auth_token)?
            );
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?))
                .title("Monip")
                .inner_size(1100.0, 750.0)
                .initialization_script(&script)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running monip desktop");
}

/// Config for the embedded server. `database_url`, `bind` and `web_dir`
/// are placeholders: the desktop shell picks the database path itself
/// (see `build_app_state_with_store`), binds port 0, and serves the
/// UI embedded in the binary (`embed-web` feature).
fn desktop_config(auth_token: &str) -> Config {
    let pluggy_base_url = std::env::var("MONIP_PLUGGY_BASE_URL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.pluggy.ai".to_string())
        .trim_end_matches('/')
        .to_string();
    Config {
        bind: "127.0.0.1:0".to_string(),
        database_url: String::new(),
        token: auth_token.to_string(),
        web_dir: String::new(),
        pluggy_base_url,
    }
}
