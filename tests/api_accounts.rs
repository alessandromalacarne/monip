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
async fn savings_account_requires_a_wallet_parent() {
    let api = Api::new().await;
    let wallet = api.account("Mercado Pago", "wallet").await;
    let external = api.account("Padaria", "external").await;

    let (status, body) = api
        .post(
            "/api/accounts",
            json!({
                "name": "Cofrinho de exemplo",
                "kind": "savings",
                "parent_account_id": wallet,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["kind"], "savings");
    assert_eq!(body["parent_account_id"], wallet);

    // Savings without a parent, with a non-wallet parent, or with a
    // missing parent are all validation errors.
    for payload in [
        json!({ "name": "No parent", "kind": "savings" }),
        json!({ "name": "Null parent", "kind": "savings", "parent_account_id": null }),
        json!({ "name": "External parent", "kind": "savings", "parent_account_id": external }),
        json!({ "name": "Missing parent", "kind": "savings", "parent_account_id": 9999 }),
    ] {
        let (status, body) = api.post("/api/accounts", payload.clone()).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{payload} -> {body:?}"
        );
    }

    // Non-savings accounts must not carry a parent.
    let (status, body) = api
        .post(
            "/api/accounts",
            json!({
                "name": "Second wallet",
                "kind": "wallet",
                "parent_account_id": wallet,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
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
