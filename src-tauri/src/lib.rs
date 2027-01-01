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
        .setup(setup)
        .run(tauri::generate_context!())
        .expect("error while running monip desktop");
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let dir = app.path().app_data_dir()?;
    let (addr, auth_token) = start_embedded_server(&dir)?;
    let url = server_url(addr);
    let script = token_init_script(&auth_token)?;
    WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?))
        .title("Monip")
        .inner_size(1100.0, 750.0)
        .initialization_script(&script)
        .build()?;
    Ok(())
}

/// Load-or-create the per-install token in `dir`, open the ledger
/// database there, bind the embedded server on a random loopback port
/// and spawn it on Tauri's async runtime. Returns the bound address
/// and the token to inject into the page.
fn start_embedded_server(
    dir: &std::path::Path,
) -> Result<(std::net::SocketAddr, String), Box<dyn std::error::Error>> {
    let auth_token = token::load_or_create(dir)?;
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
    Ok((addr, auth_token))
}

/// Loopback URL of the embedded server for a bound listener address.
fn server_url(addr: std::net::SocketAddr) -> String {
    format!("http://{addr}/")
}

/// JavaScript run before the page's own scripts: plants the per-install
/// token where the web UI's login gate looks for it (`monip:token` in
/// localStorage). The token is JSON-encoded so quotes or backslashes in
/// it can never break out of the string literal.
fn token_init_script(auth_token: &str) -> Result<String, serde_json::Error> {
    Ok(format!(
        "try {{ localStorage.setItem('monip:token', {}); }} catch (e) {{}}",
        serde_json::to_string(auth_token)?
    ))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_url_is_the_loopback_origin() {
        let addr: std::net::SocketAddr = "127.0.0.1:36373".parse().unwrap();
        assert_eq!(server_url(addr), "http://127.0.0.1:36373/");
    }

    #[test]
    fn token_init_script_sets_localstorage_key() {
        let script = token_init_script("dummy-token").unwrap();
        assert_eq!(
            script,
            "try { localStorage.setItem('monip:token', \"dummy-token\"); } catch (e) {}"
        );
    }

    #[test]
    fn token_init_script_escapes_quotes_in_token() {
        let script = token_init_script("a\"b\\c").unwrap();
        assert!(
            script.contains("\"a\\\"b\\\\c\""),
            "token must stay inside the JS string literal: {script}"
        );
    }

    /// The only test that touches MONIP_PLUGGY_BASE_URL, so the
    /// set/remove phases cannot race another test reading the env.
    #[test]
    fn desktop_config_pluggy_url_default_and_env_override() {
        std::env::remove_var("MONIP_PLUGGY_BASE_URL");
        let config = desktop_config("dummy-token");
        assert_eq!(config.token, "dummy-token");
        assert_eq!(config.pluggy_base_url, "https://api.pluggy.ai");
        assert_eq!(config.bind, "127.0.0.1:0");
        assert!(config.database_url.is_empty());
        assert!(config.web_dir.is_empty());

        std::env::set_var("MONIP_PLUGGY_BASE_URL", "http://127.0.0.1:9/");
        let config = desktop_config("dummy-token");
        assert_eq!(config.pluggy_base_url, "http://127.0.0.1:9");
        std::env::remove_var("MONIP_PLUGGY_BASE_URL");
    }
}
