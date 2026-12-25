use std::env;

#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub bind: String,
    pub database_url: String,
    pub token: String,
    pub web_dir: String,
    /// Pluggy API base URL. Server-side only: clients supply credentials,
    /// never the base URL (the server must not post secrets to arbitrary URLs).
    pub pluggy_base_url: String,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("bind", &self.bind)
            .field("database_url", &self.database_url)
            .field("token", &"[redacted]")
            .field("web_dir", &self.web_dir)
            .field("pluggy_base_url", &self.pluggy_base_url)
            .finish()
    }
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let token = env::var("MONIP_TOKEN")
            .map_err(|_| "MONIP_TOKEN environment variable is required".to_string())?;
        if token.trim().is_empty() {
            return Err("MONIP_TOKEN must not be empty".to_string());
        }
        let bind = env::var("MONIP_BIND").unwrap_or_else(|_| "127.0.0.1:3000".to_string());
        let database_url =
            env::var("MONIP_DATABASE_URL").unwrap_or_else(|_| "sqlite://monip.db".to_string());
        let web_dir = env::var("MONIP_WEB_DIR").unwrap_or_else(|_| "web/dist".to_string());
        let pluggy_base_url = non_empty_var("MONIP_PLUGGY_BASE_URL")
            .unwrap_or_else(|| "https://api.pluggy.ai".to_string())
            .trim_end_matches('/')
            .to_string();
        Ok(Self {
            bind,
            database_url,
            token,
            web_dir,
            pluggy_base_url,
        })
    }
}

fn non_empty_var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_does_not_print_token() {
        let config = Config {
            bind: "127.0.0.1:3000".to_string(),
            database_url: "sqlite://monip.db".to_string(),
            token: "dummy-token".to_string(),
            web_dir: "web/dist".to_string(),
            pluggy_base_url: "https://api.pluggy.ai".to_string(),
        };
        let rendered = format!("{config:?}");
        assert!(!rendered.contains("dummy-token"), "{rendered}");
        assert!(rendered.contains("127.0.0.1:3000"), "{rendered}");
    }
}
