mod common;

use axum::http::StatusCode;
use common::{Api, categorized_transaction_body, legs_json, transaction_body};
use serde_json::json;

#[tokio::test]
async fn transaction_create_list_and_get() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let valid = transaction_body(
        "2026-01-10",
        "Bread",
        vec![
            json!({ "account_id": wallet, "amount_cents": -500 }),
            json!({ "account_id": payee, "amount_cents": 500 }),
        ],
    );
    let (status, created) = api.post("/api/transactions", valid.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let created = created.unwrap();
    let tx_id = created["id"].as_i64().unwrap();
    assert_eq!(created["legs"].as_array().unwrap().len(), 2);
    assert_eq!(created["legs"][0]["transaction_id"], tx_id);

    let (status, list) = api.get("/api/transactions").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.unwrap().as_array().unwrap().len(), 1);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["description"], "Bread");
}

#[tokio::test]
async fn transaction_update_and_failed_update_keeps_original() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;

    let valid = transaction_body(
        "2026-01-10",
        "Bread",
        vec![
            json!({ "account_id": wallet, "amount_cents": -500 }),
            json!({ "account_id": payee, "amount_cents": 500 }),
        ],
    );
    let (status, created) = api.post("/api/transactions", valid).await;
    assert_eq!(status, StatusCode::CREATED);
    let tx_id = created.unwrap()["id"].as_i64().unwrap();

    let updated = transaction_body(
        "2026-01-11",
        "Bread and milk",
        vec![
            json!({ "account_id": wallet, "amount_cents": -700 }),
            json!({ "account_id": payee, "amount_cents": 700 }),
        ],
    );
    let (status, body) = api
        .put(&format!("/api/transactions/{tx_id}"), updated)
        .await;
    assert_eq!(status, StatusCode::OK);
    let body = body.unwrap();
    assert_eq!(body["date"], "2026-01-11");
    assert_eq!(body["legs"][0]["amount_cents"], -700);

    let bad_update = categorized_transaction_body(
        "2026-01-12",
        "Bad",
        vec![
            json!({ "account_id": wallet, "amount_cents": -700 }),
            json!({ "account_id": payee, "amount_cents": 700 }),
        ],
        Some(9999),
    );
    let (status, _) = api
        .put(&format!("/api/transactions/{tx_id}"), bad_update)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["legs"][0]["amount_cents"], -700);
}

async fn api_with_three_accounts() -> (Api, i64, i64, i64) {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let third = api.account("Bank2", "external").await;
    (api, wallet, payee, third)
}

#[tokio::test]
async fn transaction_validation_rejects_bad_legs() {
    let (api, wallet, payee, third) = api_with_three_accounts().await;

    let cases = [
        (
            "only one leg",
            transaction_body("2026-01-10", "X", legs_json(&[(wallet, -500)])),
        ),
        (
            "three legs",
            transaction_body(
                "2026-01-10",
                "X",
                legs_json(&[(wallet, -500), (payee, 300), (third, 200)]),
            ),
        ),
        (
            "same account twice",
            transaction_body(
                "2026-01-10",
                "X",
                legs_json(&[(wallet, -500), (wallet, 500)]),
            ),
        ),
        (
            "unbalanced",
            transaction_body(
                "2026-01-10",
                "X",
                legs_json(&[(wallet, -500), (payee, 400)]),
            ),
        ),
        (
            "zero leg",
            transaction_body("2026-01-10", "X", legs_json(&[(wallet, 0), (payee, 0)])),
        ),
    ];
    for (label, payload) in cases {
        let (status, body) = api.post("/api/transactions", payload).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{label}: {body:?}"
        );
    }
}

#[tokio::test]
async fn transaction_validation_rejects_bad_fields() {
    let (api, wallet, payee, _third) = api_with_three_accounts().await;

    let cases = [
        (
            "empty description",
            transaction_body(
                "2026-01-10",
                "  ",
                legs_json(&[(wallet, -500), (payee, 500)]),
            ),
        ),
        (
            "invalid date",
            transaction_body(
                "10/01/2026",
                "X",
                legs_json(&[(wallet, -500), (payee, 500)]),
            ),
        ),
        (
            "unknown account",
            transaction_body("2026-01-10", "X", legs_json(&[(9999, -500), (payee, 500)])),
        ),
        (
            "unknown category",
            categorized_transaction_body(
                "2026-01-10",
                "X",
                legs_json(&[(wallet, -500), (payee, 500)]),
                Some(9999),
            ),
        ),
    ];
    for (label, payload) in cases {
        let (status, body) = api.post("/api/transactions", payload).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{label}: {body:?}"
        );
    }
}

#[tokio::test]
async fn transaction_delete_then_get_and_second_delete_not_found() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;

    let valid = transaction_body(
        "2026-01-10",
        "Bread",
        vec![
            json!({ "account_id": wallet, "amount_cents": -500 }),
            json!({ "account_id": payee, "amount_cents": 500 }),
        ],
    );
    let (status, created) = api.post("/api/transactions", valid).await;
    assert_eq!(status, StatusCode::CREATED);
    let tx_id = created.unwrap()["id"].as_i64().unwrap();

    let (status, _) = api.delete(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api.delete(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn transaction_payload_rejects_unknown_fields() {
    let api = Api::new().await;
    let wallet = api.account("Wallet", "wallet").await;
    let payee = api.account("Padaria", "external").await;

    // Legacy per-leg category_id must be rejected, not silently dropped.
    let legacy_leg = json!({
        "date": "2026-01-10",
        "description": "Bread",
        "legs": [
            { "account_id": wallet, "amount_cents": -500, "category_id": 1 },
            { "account_id": payee, "amount_cents": 500 },
        ],
    });
    let (status, _) = api.post("/api/transactions", legacy_leg).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let extra_top_level = json!({
        "date": "2026-01-10",
        "description": "Bread",
        "memo": "unknown field",
        "legs": [
            { "account_id": wallet, "amount_cents": -500 },
            { "account_id": payee, "amount_cents": 500 },
        ],
    });
    let (status, _) = api.post("/api/transactions", extra_top_level).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
