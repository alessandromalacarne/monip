//! Smoke test: launch the real desktop binary, wait for its embedded
//! server, and prove the token gate behaves (401 without the per-install
//! token, 200 with it) and that the token was injected into the
//! window's localStorage. Needs a display: uses $DISPLAY when set, else
//! spawns Xvfb when available, else uses $WAYLAND_DISPLAY; with none
//! available the test fails — it never skips. Unix only — the Windows and
//! macOS CI legs compile-check the crate without running it.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn which(prog: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    std::env::split_paths(&path_var)
        .map(|dir| dir.join(prog))
        .find(|candidate| candidate.is_file())
}

struct Cleanup {
    child: Option<Child>,
    xvfb: Option<Child>,
    dbus_pid: Option<u32>,
    home: PathBuf,
}

/// Terminate with SIGTERM and give the process a moment to exit cleanly
/// (a hard SIGKILL would skip any exit-time cleanup); fall back to
/// SIGKILL after 5s.
fn terminate_gracefully(child: &mut Child) {
    let pid = child.id().to_string();
    let _ = Command::new("kill")
        .args(["-TERM", &pid])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(_) => return,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            terminate_gracefully(&mut child);
        }
        if let Some(mut xvfb) = self.xvfb.take() {
            let _ = xvfb.kill();
            let _ = xvfb.wait();
        }
        if let Some(pid) = self.dbus_pid {
            let _ = Command::new("kill")
                .args(["-9", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// Start a private session bus so the single-instance plugin and GTK
/// have somewhere to talk. Returns (address, pid); both optional.
fn start_session_bus() -> (Option<String>, Option<u32>) {
    let Some(dbus_daemon) = which("dbus-daemon") else {
        return (None, None);
    };
    let Ok(output) = Command::new(dbus_daemon)
        .args(["--session", "--fork", "--print-address=1", "--print-pid=1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
    else {
        return (None, None);
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    let address = lines.next().map(str::to_string);
    let pid = lines.next().and_then(|line| line.trim().parse().ok());
    (address, pid)
}

fn spawn_xvfb(cleanup: &mut Cleanup) -> Option<Vec<(String, String)>> {
    let xvfb = which("Xvfb")?;
    for n in (90..100).rev() {
        let socket = Path::new("/tmp/.X11-unix").join(format!("X{n}"));
        if socket.exists() {
            continue;
        }
        let mut child = match Command::new(&xvfb)
            .args([&format!(":{n}"), "-screen", "0", "1280x800x24"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(_) => continue,
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut started = false;
        while Instant::now() < deadline {
            if socket.exists() {
                started = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        if started {
            cleanup.xvfb = Some(child);
            return Some(vec![
                ("DISPLAY".to_string(), format!(":{n}")),
                ("GDK_BACKEND".to_string(), "x11".to_string()),
            ]);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    None
}

/// Ensure a display exists for the child. Returns (env assignments for
/// the child, Xvfb child to clean up). None means no display could be
/// provided — the caller fails the test (this suite never skips).
fn ensure_display(cleanup: &mut Cleanup) -> Option<Vec<(String, String)>> {
    if std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty()) {
        return Some(Vec::new());
    }
    if let Some(env) = spawn_xvfb(cleanup) {
        return Some(env);
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()) {
        return Some(Vec::new());
    }
    None
}

fn listening_port(pid: u32) -> Option<u16> {
    let ss = which("ss")?;
    let output = Command::new(ss)
        .args(["-tlnp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let needle = format!("pid={pid},");
    for line in text.lines() {
        if !line.contains(&needle) {
            continue;
        }
        if let Some(local) = line.split_whitespace().nth(3) {
            if let Some((_, port)) = local.rsplit_once(':') {
                if let Ok(port) = port.parse() {
                    return Some(port);
                }
            }
        }
    }
    None
}

fn http_get(port: u16, path: &str, token: Option<&str>) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    request.push_str("\r\n");
    stream.write_all(request.as_bytes()).ok()?;
    let mut response = String::new();
    stream.read_to_string(&mut response).ok()?;
    Some(response)
}

fn spawn_desktop(
    home: &Path,
    display_env: Vec<(String, String)>,
    bus_address: Option<String>,
) -> (Child, PathBuf) {
    let log_path = home.join("desktop.log");
    let log = std::fs::File::create(&log_path).expect("create log file");
    let mut command = Command::new(env!("CARGO_BIN_EXE_monip-desktop"));
    command
        .env("HOME", home)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CONFIG_HOME")
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            bus_address.as_deref().unwrap_or("disabled:"),
        )
        .env("WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS", "1")
        .stdout(log.try_clone().unwrap())
        .stderr(log);
    for (key, value) in display_env {
        command.env(key, value);
    }
    let child = command.spawn().expect("spawn desktop binary");
    (child, log_path)
}

fn wait_for_port(cleanup: &mut Cleanup, log_path: &Path) -> u16 {
    let pid = cleanup.child.as_ref().expect("child spawned").id();
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if let Some(port) = listening_port(pid) {
            return port;
        }
        if let Some(child) = cleanup.child.as_mut() {
            if child.try_wait().expect("poll child").is_some() {
                let log = std::fs::read_to_string(log_path).unwrap_or_default();
                panic!("desktop binary exited early:\n{log}");
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    let log = std::fs::read_to_string(log_path).unwrap_or_default();
    panic!("embedded server never listened:\n{log}")
}

fn assert_token_gate(port: u16, data_dir: &Path) -> String {
    let health = http_get(port, "/health", None).expect("GET /health");
    assert!(
        health.starts_with("HTTP/1.1 200"),
        "health not ok: {health}"
    );
    assert!(
        health.contains("{\"status\":\"ok\"}"),
        "health body: {health}"
    );

    let unauthenticated = http_get(port, "/api/accounts", None).expect("GET without token");
    assert!(
        unauthenticated.starts_with("HTTP/1.1 401"),
        "expected 401 without token: {unauthenticated}"
    );

    let token = std::fs::read_to_string(data_dir.join("token"))
        .expect("token file in app data dir")
        .trim()
        .to_string();
    assert!(!token.is_empty());
    let authenticated = http_get(port, "/api/accounts", Some(&token)).expect("GET with token");
    assert!(
        authenticated.starts_with("HTTP/1.1 200"),
        "expected 200 with token: {authenticated}"
    );

    let root = http_get(port, "/", None).expect("GET /");
    assert!(root.starts_with("HTTP/1.1 200"), "root not ok: {root}");
    assert!(
        root.to_ascii_lowercase().contains("<html"),
        "root should serve the UI shell: {root}"
    );
    // The real Vite build references its immutable entry assets; the
    // compile-time placeholder (see build.rs) does not. Failing here
    // means the binary was built without building web/ first.
    assert!(
        root.contains("_app/immutable"),
        "root should serve the real built UI, not the placeholder: {root}"
    );
    token
}

/// Prove the token initialization script actually ran in the launched
/// window: the `monip:token` key/value pair must appear in the
/// WebView's persisted localStorage under the app-data dir. The token
/// *file* is not under a localStorage path, so a pass can only come
/// from the page's JS having written it. An external test process
/// cannot eval in the window
/// (no IPC handle; the WebKit inspector server does not answer
/// list/eval requests from outside), so this asserts on persisted
/// storage instead. WebKit encodings differ by version (UTF-16LE in
/// the sqlite backend, UTF-8 or UTF-16 in LevelDB backends), so raw
/// bytes are searched for both encodings, polling briefly for flush.
fn assert_token_present_in_webview_storage(data_dir: &Path, token: &str) {
    let utf8 = token.as_bytes();
    let utf16: Vec<u8> = token.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let key_utf8 = b"monip:token".as_slice();
    let key_utf16: Vec<u8> = "monip:token"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        if storage_contains_token_pair(data_dir, key_utf8, &key_utf16, utf8, &utf16) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "injected token never appeared under 'monip:token' in WebView localStorage under {}",
            data_dir.display()
        );
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Whether some localStorage backing file holds both the key and the
/// token value. Restricting to localStorage paths keeps the cached JS
/// bundle (which contains the key string as code) from satisfying the
/// key half, and requiring both halves in one file proves the pair was
/// actually stored — a wrong-key write leaves only the value behind.
fn storage_contains_token_pair(
    dir: &Path,
    key_utf8: &[u8],
    key_utf16: &[u8],
    value_utf8: &[u8],
    value_utf16: &[u8],
) -> bool {
    localstorage_files(dir)
        .iter()
        .any(|path| file_contains_pair(path, key_utf8, key_utf16, value_utf8, value_utf16))
}

fn localstorage_files(dir: &Path) -> Vec<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    let mut files = Vec::new();
    while let Some(current) = stack.pop() {
        let entries = match std::fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if is_localstorage_path(&path) && is_small_file(&entry) {
                files.push(path);
            }
        }
    }
    files
}

fn is_localstorage_path(path: &Path) -> bool {
    let path_text = path.to_string_lossy().to_lowercase();
    path_text.contains("localstorage") || path_text.contains("databases")
}

fn is_small_file(entry: &std::fs::DirEntry) -> bool {
    entry
        .metadata()
        .map(|metadata| metadata.is_file() && metadata.len() <= 8 * 1024 * 1024)
        .unwrap_or(false)
}

fn file_contains_pair(
    path: &Path,
    key_utf8: &[u8],
    key_utf16: &[u8],
    value_utf8: &[u8],
    value_utf16: &[u8],
) -> bool {
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    let has_key = contains_slice(&bytes, key_utf8) || contains_slice(&bytes, key_utf16);
    let has_value = contains_slice(&bytes, value_utf8) || contains_slice(&bytes, value_utf16);
    has_key && has_value
}

fn contains_slice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty()
        && haystack
            .windows(needle.len())
            .any(|window| window == needle)
}

#[test]
fn desktop_binary_serves_embedded_server_behind_token_gate() {
    let home = std::env::temp_dir().join(format!("monip-desktop-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("create smoke home");
    let mut cleanup = Cleanup {
        child: None,
        xvfb: None,
        dbus_pid: None,
        home: home.clone(),
    };
    let Some(display_env) = ensure_display(&mut cleanup) else {
        panic!("smoke test requires a display: set DISPLAY or WAYLAND_DISPLAY, or install Xvfb");
    };
    let (bus_address, dbus_pid) = start_session_bus();
    cleanup.dbus_pid = dbus_pid;
    let (child, log_path) = spawn_desktop(&home, display_env, bus_address);
    cleanup.child = Some(child);
    let port = wait_for_port(&mut cleanup, &log_path);
    let data_dir = home.join(".local/share/com.alessandromalacarne.monip");
    let token = assert_token_gate(port, &data_dir);
    assert_token_present_in_webview_storage(&data_dir, &token);
}
