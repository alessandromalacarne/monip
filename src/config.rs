use std::env;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind: String,
    pub database_url: String,
    pub token: String,
    pub web_dir: String,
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
        Ok(Self {
            bind,
            database_url,
            token,
            web_dir,
        })
    }
}
