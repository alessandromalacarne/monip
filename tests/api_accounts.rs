mod common;

use axum::http::StatusCode;
use common::{Api, transaction_body};
use serde_json::json;

#[tokio::test]
async fn account_create_trims_name_and_rejects_bad_kind_and_duplicate() {
    let api = Api::new().await;

    let (status, created) = api
        .post(
            "/api/accounts",
            json!({ "name": "  Checking  ", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let created = created.unwrap();
    assert_eq!(created["name"], "Checking");
    assert_eq!(created["kind"], "wallet");

    let (status, body) = api
        .post(
            "/api/accounts",
            json!({ "name": "Checking", "kind": "cash" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, _) = api
        .post(
            "/api/accounts",
            json!({ "name": "Savings", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = api
        .post(
            "/api/accounts",
            json!({ "name": "Checking", "kind": "external" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn account_update_conflict_get_and_not_found() {
    let api = Api::new().await;
    let id = api.account("Checking", "wallet").await;
    api.account("Savings", "wallet").await;

    let (status, _) = api
        .put(
            &format!("/api/accounts/{id}"),
            json!({ "name": "Savings", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = api.get(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Checking");

    let (status, body) = api
        .put(
            &format!("/api/accounts/{id}"),
            json!({ "name": "Main checking", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Main checking");

    let (status, _) = api.get("/api/accounts/9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn account_delete_then_second_delete_not_found() {
    let api = Api::new().await;
    let id = api.account("Checking", "wallet").await;

    let (status, _) = api.delete(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.delete(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn account_in_use_cannot_be_deleted() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let (status, _) = api
        .post(
            "/api/transactions",
            transaction_body(
                "2026-01-10",
                "Bread",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = api.delete(&format!("/api/accounts/{wallet}")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
}
