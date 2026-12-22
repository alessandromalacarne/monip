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

#[tokio::test]
async fn missing_web_dir_means_api_only_root_404() {
    let web_dir = web_dir_fixture("absent");
    let _ = std::fs::remove_dir_all(&web_dir);

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, _) = api.get_raw("/").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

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
