#![cfg(feature = "embed-web")]

mod common;

use axum::http::{StatusCode, header};
use common::Api;

#[tokio::test]
async fn embedded_ui_serves_index_with_html_content_type() {
    let api = Api::new().await;

    let (status, headers, body) = api.get_parts("/").await;

    assert_eq!(status, StatusCode::OK);
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    assert!(content_type.contains("text/html"), "{content_type}");
    assert!(body.to_ascii_lowercase().contains("<html"), "{body}");
}

#[tokio::test]
async fn embedded_ui_falls_back_to_index_for_spa_routes() {
    let api = Api::new().await;

    let (status, body) = api.get_raw("/login").await;

    assert_eq!(status, StatusCode::OK);
    assert!(body.to_ascii_lowercase().contains("<html"), "{body}");
}

#[tokio::test]
async fn embedded_ui_unknown_api_route_still_returns_json_404() {
    let api = Api::new().await;

    let (status, body) = api.get("/api/unknown").await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.unwrap()["error"].is_string());
}
