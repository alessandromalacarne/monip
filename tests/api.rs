mod common;

use axum::http::{Method, StatusCode};
use common::{Api, web_dir_fixture};
use serde_json::json;

#[tokio::test]
async fn health_is_public() {
    let api = Api::new().await;
    let (status, body) = api.send(Method::GET, "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Some(json!({ "status": "ok" })));
}

/// With the `pluggy` feature on, an empty `client_id` must reach
/// credential validation (`422 "pluggy client_id must not be empty"`)
/// before any upstream call — that proves the sync service was
/// attached by `build_app_state*`. With sync missing the same request
/// fails earlier with `422 "pluggy is not configured"`; without the
/// feature the route does not exist (`404`).
async fn assert_pluggy_sync_attached(app: axum::Router) {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt;

    let payload = json!({
        "credentials": {
            "client_id": "",
            "client_secret": "dummy-secret",
            "item_id": "item-dummy",
        },
    });
    let response = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/pluggy/accounts")
                .header("authorization", "Bearer dummy-token")
                .header("content-type", "application/json")
                .body(Body::from(payload.to_string()))
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("collect body");
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("json body");

    if cfg!(feature = "pluggy") {
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["error"], json!("pluggy client_id must not be empty"));
    } else {
        assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    }
}

#[tokio::test]
async fn build_app_state_wires_a_working_router() {
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let config = monip::config::Config {
        bind: "127.0.0.1:3000".to_string(),
        database_url: "sqlite::memory:".to_string(),
        token: "dummy-token".to_string(),
        web_dir: web_dir_fixture("absent-wiring")
            .to_str()
            .unwrap()
            .to_string(),
        pluggy_base_url: "https://api.pluggy.ai".to_string(),
    };
    let state = monip::app::build_app_state(&config)
        .await
        .expect("build app state");
    let app = monip::api::router(state);
    let pluggy_app = app.clone();

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header("authorization", "Bearer dummy-token")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    assert_pluggy_sync_attached(pluggy_app).await;
}

#[tokio::test]
async fn app_state_with_store_wires_a_working_router() {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    let store = Arc::new(
        monip::sqlite::SqliteStore::connect_path(std::path::Path::new(":memory:"))
            .await
            .expect("connect in-memory store by path"),
    );
    let config = monip::config::Config {
        bind: "127.0.0.1:0".to_string(),
        database_url: String::new(),
        token: "dummy-token".to_string(),
        web_dir: String::new(),
        pluggy_base_url: "https://api.pluggy.ai".to_string(),
    };
    let state =
        monip::app::build_app_state_with_store(&config, store).expect("build app state from store");
    let app = monip::api::router(state);
    let pluggy_app = app.clone();

    let response = app
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header("authorization", "Bearer dummy-token")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");

    assert_eq!(response.status(), StatusCode::OK);
    assert_pluggy_sync_attached(pluggy_app).await;
}

#[tokio::test]
async fn api_requires_valid_bearer_token() {
    let api = Api::new().await;

    let (status, _) = api.send(Method::GET, "/api/accounts", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = api
        .send(Method::GET, "/api/accounts", Some("wrong"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = api.get("/api/accounts").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Some(json!([])));
}

#[cfg(not(feature = "embed-web"))]
#[tokio::test]
async fn serves_web_ui_with_spa_fallback_without_shadowing_api() {
    let web_dir = web_dir_fixture("present");
    let _ = std::fs::remove_dir_all(&web_dir);
    std::fs::create_dir_all(&web_dir).expect("create web dir");
    std::fs::write(web_dir.join("index.html"), "monip-ui-shell").expect("write index.html");

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, body) = api.get_raw("/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let (status, body) = api.get_raw("/login").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let (status, _) = api.send(Method::GET, "/api/accounts", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let _ = std::fs::remove_dir_all(&web_dir);
}

#[cfg(not(feature = "embed-web"))]
#[tokio::test]
async fn missing_web_dir_means_api_only_root_404() {
    let web_dir = web_dir_fixture("absent");
    let _ = std::fs::remove_dir_all(&web_dir);

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, _) = api.get_raw("/").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[cfg(not(feature = "embed-web"))]
#[tokio::test]
async fn unknown_api_route_returns_json_404_not_spa_shell() {
    // With a web build present, unknown /api/* must not fall through to the
    // SPA shell (issue #8): they get a JSON 404 instead.
    let web_dir = web_dir_fixture("present-unknown-api");
    let _ = std::fs::remove_dir_all(&web_dir);
    std::fs::create_dir_all(&web_dir).expect("create web dir");
    std::fs::write(web_dir.join("index.html"), "monip-ui-shell").expect("write index.html");

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, body) = api.get("/api/unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.unwrap()["error"].is_string(),
        "expected JSON error body, got non-JSON or wrong shape"
    );

    // Unknown paths need no auth decision: there is no route to protect,
    // and the fallback is not wrapped by the auth layer.
    let (status, body) = api.send(Method::GET, "/api/unknown", None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.unwrap()["error"].is_string());

    // The SPA fallback still serves non-API paths.
    let (status, body) = api.get_raw("/login").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let _ = std::fs::remove_dir_all(&web_dir);

    // API-only mode answers unknown /api paths the same way.
    let api = Api::new().await;
    let (status, body) = api.get("/api/unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.unwrap()["error"].is_string());
}
