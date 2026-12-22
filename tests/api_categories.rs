mod common;

use axum::http::StatusCode;
use common::{Api, categorized_transaction_body};
use serde_json::{Value, json};

#[tokio::test]
async fn category_crud_and_conflicts() {
    let api = Api::new().await;
    let (status, created) = api.post("/api/categories", json!({ "name": "Food" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let category_id = created.unwrap()["id"].as_i64().unwrap();

    let (status, _) = api.post("/api/categories", json!({ "name": "Food" })).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = api
        .put(
            &format!("/api/categories/{category_id}"),
            json!({ "name": "Groceries" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Groceries");

    api.category("Other").await;
    let (status, _) = api
        .put(
            &format!("/api/categories/{category_id}"),
            json!({ "name": "Other" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn categorized_transaction_create_and_legacy_leg_endpoint_is_gone() {
    let api = Api::new().await;
    let category_id = api.category("Food").await;

    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let legs = vec![
        json!({ "account_id": wallet, "amount_cents": -500 }),
        json!({ "account_id": payee, "amount_cents": 500 }),
    ];
    let (status, tx) = api
        .post(
            "/api/transactions",
            categorized_transaction_body("2026-01-10", "Bread", legs.clone(), Some(category_id)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let tx = tx.unwrap();
    assert_eq!(tx["category_id"], category_id);
    assert!(tx["legs"][0].get("category_id").is_none());

    // The old per-leg tagging endpoint no longer exists.
    let leg_id = tx["legs"][0]["id"].as_i64().unwrap();
    let (status, _) = api
        .put(
            &format!("/api/legs/{leg_id}/category"),
            json!({ "category_id": category_id }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{status}");
}

async fn create_categorized_bread(
    api: &Api,
    wallet: i64,
    payee: i64,
    category_id: i64,
) -> (i64, Vec<Value>) {
    let legs = vec![
        json!({ "account_id": wallet, "amount_cents": -500 }),
        json!({ "account_id": payee, "amount_cents": 500 }),
    ];
    let (status, tx) = api
        .post(
            "/api/transactions",
            categorized_transaction_body("2026-01-10", "Bread", legs.clone(), Some(category_id)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    (tx.unwrap()["id"].as_i64().unwrap(), legs)
}

#[tokio::test]
async fn transaction_category_clear_retag_and_delete_clears_tag() {
    let api = Api::new().await;
    let category_id = api.category("Food").await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let (tx_id, legs) = create_categorized_bread(&api, wallet, payee, category_id).await;

    // Unknown category on update is rejected; null clears the tag.
    let (status, _) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body("2026-01-10", "Bread", legs.clone(), Some(9999)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body("2026-01-10", "Bread", legs, None),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.unwrap()["category_id"].is_null());

    // Re-tag, then delete the category: the tag must be cleared, not block.
    let (status, _) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body(
                "2026-01-10",
                "Bread",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
                Some(category_id),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = api.delete(&format!("/api/categories/{category_id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.unwrap()["category_id"].is_null());
}
