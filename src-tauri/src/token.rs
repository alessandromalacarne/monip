//! Per-install bearer token for the embedded desktop server.
//!
//! The desktop app generates a random token on first launch and reuses it
//! on later launches, so the user never types a token into their own local
//! app. The token lives in a file in the platform app-data directory:
//! owner-only (`0600`) on Unix, the per-user directory ACL on Windows.
use std::io;
use std::path::Path;

pub fn load_or_create(dir: &Path) -> io::Result<String> {
    let path = dir.join("token");
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let existing = existing.trim();
        if !existing.is_empty() {
            // Re-tighten on reuse: a token file left world-readable
            // (manual edit, restored backup) must not stay that way.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
            }
            return Ok(existing.to_string());
        }
    }
    let token = generate_token()?;
    std::fs::create_dir_all(dir)?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    {
        use std::io::Write;
        let mut file = options.open(&path)?;
        file.write_all(token.as_bytes())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    Ok(token)
}

fn generate_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|err| io::Error::other(format!("getrandom failed: {err}")))?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        token.push_str(&format!("{byte:02x}"));
    }
    Ok(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "monip-desktop-token-test-{}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn creates_token_file_and_reuses_it() {
        let dir = test_dir("reuse");
        let first = load_or_create(&dir).expect("create token");
        assert_eq!(first.len(), 64, "32 random bytes hex-encoded");
        assert!(first.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(std::fs::read_to_string(dir.join("token")).unwrap(), first);
        let second = load_or_create(&dir).expect("reuse token");
        assert_eq!(second, first);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn regenerates_when_existing_file_is_blank() {
        let dir = test_dir("blank");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("token"), "  \n").unwrap();
        let token = load_or_create(&dir).expect("regenerate token");
        assert_eq!(token.len(), 64);
        assert_eq!(std::fs::read_to_string(dir.join("token")).unwrap(), token);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn token_file_is_owner_only_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir("mode");
        load_or_create(&dir).expect("create token");
        let mode = std::fs::metadata(dir.join("token"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn tightens_permissions_when_reusing_existing_token_on_unix() {
        use std::os::unix::fs::PermissionsExt;
        let dir = test_dir("reuse-tighten");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("token"), "dummy-token").unwrap();
        std::fs::set_permissions(dir.join("token"), std::fs::Permissions::from_mode(0o644))
            .unwrap();
        let reused = load_or_create(&dir).expect("reuse existing token");
        assert_eq!(reused, "dummy-token");
        let mode = std::fs::metadata(dir.join("token"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "reused token must be owner-only");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
