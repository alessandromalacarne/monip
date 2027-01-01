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
        let database_url = match env::var("MONIP_DATABASE_URL") {
            Ok(url) => url,
            Err(_) => default_database_url_from(
                env::var("XDG_CONFIG_HOME").ok().as_deref(),
                env::var("HOME").ok().as_deref(),
            )
            .ok_or_else(|| {
                "MONIP_DATABASE_URL is not set and neither XDG_CONFIG_HOME nor HOME \
                 is set to an absolute path, so the default database path under \
                 ~/.config/monip cannot be determined"
                    .to_string()
            })?,
        };
        let web_dir = env::var("MONIP_WEB_DIR").unwrap_or_else(|_| "web/dist".to_string());
        let pluggy_base_url = pluggy_base_url_from_env();
        Ok(Self {
            bind,
            database_url,
            token,
            web_dir,
            pluggy_base_url,
        })
    }
}

/// Default database URL when `MONIP_DATABASE_URL` is unset: `monip.db`
/// inside the `monip` config directory — `$XDG_CONFIG_HOME/monip` when
/// `XDG_CONFIG_HOME` is an absolute path, otherwise
/// `$HOME/.config/monip`. Returns `None` when neither is an absolute
/// path (the caller then refuses to start) — there is deliberately no
/// `./monip.db` fallback, so the ledger never silently lands in the
/// working directory. The parent directory and file are created on
/// connect (see `SqliteStore::connect`).
fn default_database_url_from(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<String> {
    let config_dir = match xdg_config_home {
        Some(value) if std::path::Path::new(value).is_absolute() => std::path::PathBuf::from(value),
        _ => match home {
            Some(value) if std::path::Path::new(value).is_absolute() => {
                std::path::PathBuf::from(value).join(".config")
            }
            _ => return None,
        },
    };
    let path = config_dir.join("monip").join("monip.db");
    Some(format!("sqlite://{}", path.display()))
}

/// Pluggy API base URL from `MONIP_PLUGGY_BASE_URL`: trimmed, empty or
/// unset falls back to the hosted default, trailing slashes removed.
/// The one place this is read (Hard Rule: server-side env only, never
/// a client body) — embedders such as the desktop shell call this
/// instead of re-deriving it.
pub fn pluggy_base_url_from_env() -> String {
    non_empty_var("MONIP_PLUGGY_BASE_URL")
        .unwrap_or_else(|| "https://api.pluggy.ai".to_string())
        .trim_end_matches('/')
        .to_string()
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
    fn default_database_url_is_under_home_config_dir() {
        assert_eq!(
            default_database_url_from(None, Some("/home/dummy")),
            Some("sqlite:///home/dummy/.config/monip/monip.db".to_string())
        );
    }

    #[test]
    fn default_database_url_prefers_xdg_config_home() {
        assert_eq!(
            default_database_url_from(Some("/tmp/dummy-config"), Some("/home/dummy")),
            Some("sqlite:///tmp/dummy-config/monip/monip.db".to_string())
        );
        // A relative XDG_CONFIG_HOME is ignored, per the XDG spec.
        assert_eq!(
            default_database_url_from(Some("relative-config"), Some("/home/dummy")),
            Some("sqlite:///home/dummy/.config/monip/monip.db".to_string())
        );
    }

    #[test]
    fn default_database_url_is_none_without_an_absolute_home() {
        assert_eq!(default_database_url_from(None, None), None);
        assert_eq!(default_database_url_from(Some(""), Some("")), None);
        assert_eq!(
            default_database_url_from(Some("relative-config"), Some("relative-home")),
            None
        );
    }

    #[test]
    fn pluggy_base_url_from_env_defaults_trims_and_strips_slashes() {
        // SAFETY: this is the only lib test touching MONIP_PLUGGY_BASE_URL
        // and no other test in this binary reads the process environment.
        unsafe {
            std::env::remove_var("MONIP_PLUGGY_BASE_URL");
        }
        assert_eq!(pluggy_base_url_from_env(), "https://api.pluggy.ai");

        // SAFETY: see above.
        unsafe {
            std::env::set_var("MONIP_PLUGGY_BASE_URL", "  http://127.0.0.1:9//  ");
        }
        assert_eq!(pluggy_base_url_from_env(), "http://127.0.0.1:9");

        // SAFETY: see above.
        unsafe {
            std::env::set_var("MONIP_PLUGGY_BASE_URL", "   ");
        }
        assert_eq!(pluggy_base_url_from_env(), "https://api.pluggy.ai");

        // SAFETY: see above.
        unsafe {
            std::env::remove_var("MONIP_PLUGGY_BASE_URL");
        }
    }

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
