mod common;

use axum::http::StatusCode;
use common::Api;
use serde_json::json;

#[tokio::test]
async fn pix_payment_method_is_created_with_masked_identifier() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;

    let (status, created) = api
        .post(
            "/api/payment-methods",
            json!({
                "account_id": wallet,
                "kind": "pix",
                "identifier": "chave-fake-1234",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let created = created.unwrap();
    assert_eq!(created["account_id"], wallet);
    assert_eq!(created["kind"], "pix");
    assert_eq!(created["identifier"], "•••1234");
    assert_eq!(created["is_virtual"], false);
    let id = created["id"].as_i64().unwrap();

    let (status, fetched) = api.get(&format!("/api/payment-methods/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched.unwrap()["identifier"], "•••1234");

    let (status, list) = api.get("/api/payment-methods").await;
    assert_eq!(status, StatusCode::OK);
    let list = list.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["id"], id);
}

#[tokio::test]
async fn payment_method_requires_an_existing_wallet_account() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let external = api.account("Padaria", "external").await;
    let (status, savings) = api
        .post(
            "/api/accounts",
            json!({ "name": "Cofrinho", "kind": "savings", "parent_account_id": wallet }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{savings:?}");
    let savings = savings.unwrap()["id"].as_i64().unwrap();

    for account_id in [external, savings, 9999] {
        let (status, body) = api
            .post(
                "/api/payment-methods",
                json!({ "account_id": account_id, "kind": "cash" }),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{account_id}: {body:?}"
        );
    }
}

#[tokio::test]
async fn card_payment_methods_store_only_last_four_and_gate_virtual() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;

    let (status, created) = api
        .post(
            "/api/payment-methods",
            json!({
                "account_id": wallet,
                "kind": "credit_card",
                "identifier": "1234",
                "is_virtual": true,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let created = created.unwrap();
    assert_eq!(created["identifier"], "1234");
    assert_eq!(created["is_virtual"], true);

    for payload in [
        json!({ "account_id": wallet, "kind": "debit_card", "identifier": "9999888877776666" }),
        json!({ "account_id": wallet, "kind": "credit_card", "identifier": "12a4" }),
        json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-1234", "is_virtual": true }),
    ] {
        let (status, body) = api.post("/api/payment-methods", payload).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    }
}

#[tokio::test]
async fn cash_is_single_per_wallet_but_pix_keys_are_multiple() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;

    let (status, cash) = api
        .post(
            "/api/payment-methods",
            json!({ "account_id": wallet, "kind": "cash" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{cash:?}");
    assert_eq!(cash.unwrap()["identifier"], serde_json::Value::Null);

    let (status, _) = api
        .post(
            "/api/payment-methods",
            json!({ "account_id": wallet, "kind": "cash", "identifier": "1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api
        .post(
            "/api/payment-methods",
            json!({ "account_id": wallet, "kind": "cash" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    for chave in ["chave-fake-1234", "chave-fake-5678"] {
        let (status, created) = api
            .post(
                "/api/payment-methods",
                json!({ "account_id": wallet, "kind": "pix", "identifier": chave }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{chave}: {created:?}");
    }
}

#[tokio::test]
async fn payment_method_update_delete_and_not_found() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;

    let (status, created) = api
        .post(
            "/api/payment-methods",
            json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let id = created.unwrap()["id"].as_i64().unwrap();

    let (status, updated) = api
        .put(
            &format!("/api/payment-methods/{id}"),
            json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-9999" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated:?}");
    assert_eq!(updated.unwrap()["identifier"], "•••9999");

    let (status, _) = api
        .put(
            &format!("/api/payment-methods/{id}"),
            json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-9999", "label": "x" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.get("/api/payment-methods/9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = api.delete(&format!("/api/payment-methods/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.get(&format!("/api/payment-methods/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api.delete(&format!("/api/payment-methods/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

async fn pix_method(api: &Api, wallet: i64) -> i64 {
    let (status, created) = api
        .post(
            "/api/payment-methods",
            json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    created.unwrap()["id"].as_i64().unwrap()
}

async fn savings_account(api: &Api, wallet: i64) -> i64 {
    let (status, created) = api
        .post(
            "/api/accounts",
            json!({ "name": "Cofrinho", "kind": "savings", "parent_account_id": wallet }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    created.unwrap()["id"].as_i64().unwrap()
}

fn leg_body(wallet_leg: serde_json::Value, other_leg: serde_json::Value) -> serde_json::Value {
    json!({
        "date": "2026-01-10",
        "description": "Bread",
        "legs": [wallet_leg, other_leg],
    })
}

#[tokio::test]
async fn transaction_leg_references_wallet_payment_method() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let pix = pix_method(&api, wallet).await;

    let payload = leg_body(
        json!({ "account_id": wallet, "amount_cents": -1000, "payment_method_id": pix }),
        json!({ "account_id": payee, "amount_cents": 1000 }),
    );
    let (status, created) = api.post("/api/transactions", payload).await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let created = created.unwrap();
    assert_eq!(created["legs"][0]["payment_method_id"], pix);
    assert_eq!(
        created["legs"][1]["payment_method_id"],
        serde_json::Value::Null
    );

    let tx_id = created["id"].as_i64().unwrap();
    let (status, fetched) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched.unwrap()["legs"][0]["payment_method_id"], pix);
}

#[tokio::test]
async fn leg_payment_method_must_belong_to_leg_account_or_its_parent_wallet() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let other_wallet = api.account("Bank2", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let pix = pix_method(&api, wallet).await;

    let rejected = [
        leg_body(
            json!({ "account_id": other_wallet, "amount_cents": -1000, "payment_method_id": pix }),
            json!({ "account_id": payee, "amount_cents": 1000 }),
        ),
        leg_body(
            json!({ "account_id": wallet, "amount_cents": -1000 }),
            json!({ "account_id": payee, "amount_cents": 1000, "payment_method_id": pix }),
        ),
        leg_body(
            json!({ "account_id": wallet, "amount_cents": -1000, "payment_method_id": 9999 }),
            json!({ "account_id": payee, "amount_cents": 1000 }),
        ),
    ];
    for payload in rejected {
        let (status, body) = api.post("/api/transactions", payload).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    }

    // Savings buckets inherit their parent wallet's payment methods.
    let savings = savings_account(&api, wallet).await;
    let payload = leg_body(
        json!({ "account_id": savings, "amount_cents": -500, "payment_method_id": pix }),
        json!({ "account_id": payee, "amount_cents": 500 }),
    );
    let (status, created) = api.post("/api/transactions", payload).await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    assert_eq!(created.unwrap()["legs"][0]["payment_method_id"], pix);
}

#[tokio::test]
async fn deleting_used_payment_method_clears_leg_reference() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let pix = pix_method(&api, wallet).await;

    let payload = leg_body(
        json!({ "account_id": wallet, "amount_cents": -1000, "payment_method_id": pix }),
        json!({ "account_id": payee, "amount_cents": 1000 }),
    );
    let (status, created) = api.post("/api/transactions", payload).await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let tx_id = created.unwrap()["id"].as_i64().unwrap();

    let (status, _) = api.delete(&format!("/api/payment-methods/{pix}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, fetched) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        fetched.unwrap()["legs"][0]["payment_method_id"],
        serde_json::Value::Null
    );
}

#[tokio::test]
async fn changing_kind_moves_the_virtual_flag_with_card_rows() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;

    let (status, created) = api
        .post(
            "/api/payment-methods",
            json!({
                "account_id": wallet,
                "kind": "credit_card",
                "identifier": "1234",
                "is_virtual": true,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let id = created.unwrap()["id"].as_i64().unwrap();

    // Card -> Pix: the card row (and its virtual flag) goes away.
    let (status, updated) = api
        .put(
            &format!("/api/payment-methods/{id}"),
            json!({ "account_id": wallet, "kind": "pix", "identifier": "chave-fake-9999" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated:?}");
    let updated = updated.unwrap();
    assert_eq!(updated["kind"], "pix");
    assert_eq!(updated["is_virtual"], false);

    // Pix -> debit card: a card row is created and carries the flag.
    let (status, updated) = api
        .put(
            &format!("/api/payment-methods/{id}"),
            json!({
                "account_id": wallet,
                "kind": "debit_card",
                "identifier": "5678",
                "is_virtual": true,
            }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{updated:?}");
    assert_eq!(updated.unwrap()["is_virtual"], true);

    let (status, fetched) = api.get(&format!("/api/payment-methods/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(fetched.unwrap()["is_virtual"], true);
}

#[tokio::test]
async fn used_payment_method_cannot_move_to_another_wallet() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let other_wallet = api.account("Bank2", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let pix = pix_method(&api, wallet).await;

    let payload = leg_body(
        json!({ "account_id": wallet, "amount_cents": -1000, "payment_method_id": pix }),
        json!({ "account_id": payee, "amount_cents": 1000 }),
    );
    let (status, _) = api.post("/api/transactions", payload).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = api
        .put(
            &format!("/api/payment-methods/{pix}"),
            json!({ "account_id": other_wallet, "kind": "pix", "identifier": "chave-fake-1234" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
}
