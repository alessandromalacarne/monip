use std::env;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluggyConfig {
    pub client_id: String,
    pub client_secret: String,
    pub item_id: String,
    pub base_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub bind: String,
    pub database_url: String,
    pub token: String,
    pub web_dir: String,
    pub pluggy: Option<PluggyConfig>,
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
            pluggy: pluggy_from_env()?,
        })
    }
}

fn non_empty_var(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn pluggy_from_env() -> Result<Option<PluggyConfig>, String> {
    pluggy_from_vars(
        non_empty_var("MONIP_PLUGGY_CLIENT_ID"),
        non_empty_var("MONIP_PLUGGY_CLIENT_SECRET"),
        non_empty_var("MONIP_PLUGGY_ITEM_ID"),
        non_empty_var("MONIP_PLUGGY_BASE_URL"),
    )
}

fn pluggy_from_vars(
    client_id: Option<String>,
    client_secret: Option<String>,
    item_id: Option<String>,
    base_url: Option<String>,
) -> Result<Option<PluggyConfig>, String> {
    if client_id.is_none() && client_secret.is_none() && item_id.is_none() {
        return Ok(None);
    }
    let (Some(client_id), Some(client_secret), Some(item_id)) = (client_id, client_secret, item_id)
    else {
        return Err(
            "MONIP_PLUGGY_CLIENT_ID, MONIP_PLUGGY_CLIENT_SECRET and MONIP_PLUGGY_ITEM_ID must be set together"
                .to_string(),
        );
    };
    let base_url = base_url
        .unwrap_or_else(|| "https://api.pluggy.ai".to_string())
        .trim_end_matches('/')
        .to_string();
    Ok(Some(PluggyConfig {
        client_id,
        client_secret,
        item_id,
        base_url,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pluggy_env_vars_must_be_set_together() {
        assert_eq!(pluggy_from_vars(None, None, None, None).unwrap(), None);
        assert!(pluggy_from_vars(None, None, Some("item-1".to_string()), None).is_err());

        let config = pluggy_from_vars(
            Some("cid".to_string()),
            Some("secret".to_string()),
            Some("item-1".to_string()),
            Some("https://example.invalid/".to_string()),
        )
        .unwrap()
        .unwrap();
        assert_eq!(config.base_url, "https://example.invalid");
    }
}
