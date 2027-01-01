use std::path::Path;

/// With the `embed-web` feature, `rust-embed` bakes `web/dist` into the
/// binary at compile time and fails the whole build when the folder is
/// missing — which breaks plain `cargo test --all-features` on a fresh
/// checkout that has not built the web UI yet. When the feature is on
/// and no real build output exists, drop a placeholder shell so the
/// crate compiles; desktop/CI builds always run the web build first,
/// so the placeholder is only ever embedded by developers who skipped
/// it (the desktop smoke test asserts the real UI marker to catch that).
fn main() {
    let embed_web = std::env::var_os("CARGO_FEATURE_EMBED_WEB").is_some();
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_EMBED_WEB");
    if !embed_web {
        return;
    }
    let dist = Path::new(env!("CARGO_MANIFEST_DIR")).join("web/dist");
    let index = dist.join("index.html");
    if index.exists() {
        return;
    }
    if std::fs::create_dir_all(&dist).is_ok() {
        let _ = std::fs::write(
            &index,
            "<!doctype html><html><head><title>Monip</title></head><body>Monip web UI placeholder: run `npm --prefix web run build` to embed the real UI.</body></html>",
        );
    }
}
