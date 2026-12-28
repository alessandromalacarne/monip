#![cfg(feature = "pluggy")]

mod common;

use axum::http::{Method, StatusCode};
use common::pluggy::{Api, FakePluggy, MP_ACCOUNT, fake_pluggy, payment, tx};
use common::{legs_json, transaction_body};
use serde_json::json;

fn fake_with_balance(balance: f64) -> FakePluggy {
    let mut fake = fake_pluggy();
    fake.accounts[0].balance = Some(balance);
    // Importable wallet sum: +100.00 - 25.90 = 7410 cents.
    fake.transactions = vec![
        tx(
            "tx-in",
            Some("prov-in"),
            100.0,
            "Pix recebido",
            Some(payment(Some("Ana Souza"), None, Some("PIX"))),
        ),
        tx(
            "tx-out",
            Some("prov-out"),
            -25.90,
            "Compra no débito",
            Some(payment(None, Some("Padaria Exemplo"), None)),
        ),
    ];
    fake
}

async fn account_id_by_name(api: &Api, name: &str) -> i64 {
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK, "{accounts:?}");
    accounts
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("account {name} missing"))["id"]
        .as_i64()
        .unwrap()
}

async fn dashboard_balance(api: &Api, name: &str) -> i64 {
    let (status, dashboard) = api.send(Method::GET, "/api/dashboard", None).await;
    assert_eq!(status, StatusCode::OK, "{dashboard:?}");
    dashboard.unwrap()["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["name"] == name)
        .unwrap_or_else(|| panic!("{name} missing in dashboard"))["balance_cents"]
        .as_i64()
        .unwrap()
}

async fn create_account(api: &Api, name: &str, kind: &str, parent: Option<i64>) -> i64 {
    let mut payload = json!({ "name": name, "kind": kind });
    if let Some(parent_account_id) = parent {
        payload["parent_account_id"] = json!(parent_account_id);
    }
    let (status, body) = api.send(Method::POST, "/api/accounts", Some(payload)).await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    body.unwrap()["id"].as_i64().unwrap()
}

async fn create_savings_bucket(api: &Api, wallet_id: i64, name: &str) -> i64 {
    create_account(api, name, "savings", Some(wallet_id)).await
}

/// Seeds a bucket with a wallet-funded reservation of R$ 70.00.
async fn seed_reservation(api: &Api, wallet_id: i64, bucket_id: i64) {
    let (status, body) = api
        .send(
            Method::POST,
            "/api/transactions",
            Some(transaction_body(
                "2026-01-05",
                "Dinheiro reservado Cofrinho de exemplo",
                legs_json(&[(wallet_id, -7000), (bucket_id, 7000)]),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
}

async fn transaction_count(api: &Api) -> usize {
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    txs.unwrap().as_array().unwrap().len()
}

/// Option B anchoring: the first sync auto-posts the implied opening
/// (Pluggy balance − imported wallet sum) in the same import transaction,
/// and persists the Pluggy balance for later drift checks.
#[tokio::test]
async fn first_sync_auto_posts_opening_balance_and_persists_pluggy_balance() {
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 2);
    assert_eq!(body["pluggy_balance_cents"], 20000);
    // Opening posted inside the sync: wallet already ties to Pluggy.
    assert_eq!(body["wallet_balance_cents"], 20000);
    assert_eq!(body["implied_opening_cents"], 0);
    assert_eq!(transaction_count(&api).await, 3);
    assert_eq!(dashboard_balance(&api, "Mercado Pago").await, 20000);

    // The Pluggy balance is persisted, not just reported once.
    let (status, balances) = api.send(Method::GET, "/api/pluggy/balances", None).await;
    assert_eq!(status, StatusCode::OK, "{balances:?}");
    let balances = balances.unwrap();
    assert_eq!(balances.as_array().unwrap().len(), 1, "{balances}");
    assert_eq!(balances[0]["wallet_account_id"], wallet_id);
    assert_eq!(balances[0]["pluggy_account_id"], MP_ACCOUNT);
    assert_eq!(balances[0]["balance_cents"], 20000);
    assert!(
        balances[0]["updated_at"]
            .as_str()
            .is_some_and(|s| !s.is_empty()),
        "{balances}"
    );
}

#[tokio::test]
async fn second_sync_does_not_post_another_opening_balance() {
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;
    let (status, _) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK);

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    assert_eq!(body["duplicates"], 2);
    assert_eq!(body["wallet_balance_cents"], 20000);
    assert_eq!(body["implied_opening_cents"], 0);
    // Still exactly 2 imported rows + 1 opening.
    assert_eq!(transaction_count(&api).await, 3);
}

/// Rows with no derivable counterparty (and savings rows whose amount sign
/// contradicts the description) import against a suspense external account
/// instead of being dropped, so the wallet balance keeps every posted row.
#[tokio::test]
async fn unclassifiable_rows_import_against_pluggy_suspense_account() {
    let mut fake = fake_pluggy();
    fake.transactions = vec![
        tx(
            "tx-in",
            Some("prov-in"),
            100.0,
            "Pix recebido",
            Some(payment(Some("Ana Souza"), None, Some("PIX"))),
        ),
        tx("tx-nocp", Some("prov-nocp"), -5.0, "Sem contraparte", None),
        tx(
            "tx-sign",
            Some("prov-sign"),
            10.0,
            "Dinheiro reservado Cofrinho de exemplo",
            None,
        ),
    ];
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 3, "{body}");
    assert_eq!(body["skipped_no_counterparty"], 0);
    assert_eq!(body["skipped_unsupported"], 0);
    assert_eq!(body["skipped"].as_array().unwrap().len(), 0);

    let suspense_id = account_id_by_name(&api, "Pluggy suspense").await;
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let suspense = accounts
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == suspense_id)
        .unwrap()
        .clone();
    assert_eq!(suspense["kind"], "external");

    // Wallet keeps every posted row; suspense holds the two unclassified
    // opposite legs (+500 for the -5.00 debit, -1000 for the +10.00 credit).
    assert_eq!(dashboard_balance(&api, "Mercado Pago").await, 10500);
    assert_eq!(dashboard_balance(&api, "Pluggy suspense").await, -500);
}

/// Per-bucket reconcile: posting the balance the bank app shows for a
/// savings bucket creates one equity-backed adjustment for the difference;
/// repeating the same report is a no-op because the delta recomputes to 0.
#[tokio::test]
async fn savings_adjustment_posts_delta_against_equity_and_is_idempotent() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;
    let bucket_id = create_savings_bucket(&api, wallet_id, "Cofrinho de exemplo").await;
    seed_reservation(&api, wallet_id, bucket_id).await;

    let payload = json!({
        "wallet_account_id": wallet_id,
        "date": "2026-01-31",
        "balances": [{ "account_id": bucket_id, "balance_cents": 10000 }],
    });
    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/savings-adjustments",
            Some(payload.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let adjustments = body.unwrap()["adjustments"].as_array().unwrap().clone();
    assert_eq!(adjustments.len(), 1, "{adjustments:?}");
    assert_eq!(adjustments[0]["account_id"], bucket_id);
    assert_eq!(adjustments[0]["computed_balance_cents"], 7000);
    assert_eq!(adjustments[0]["reported_balance_cents"], 10000);
    assert_eq!(adjustments[0]["adjustment_cents"], 3000);
    assert_eq!(adjustments[0]["posted"], true);
    assert_eq!(dashboard_balance(&api, "Cofrinho de exemplo").await, 10000);
    assert_eq!(dashboard_balance(&api, "Opening balance").await, -3000);
    let count_after_first = transaction_count(&api).await;

    // Repeating the same bank report posts nothing.
    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/savings-adjustments",
            Some(payload),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let adjustments = body.unwrap()["adjustments"].as_array().unwrap().clone();
    assert_eq!(adjustments[0]["adjustment_cents"], 0);
    assert_eq!(adjustments[0]["posted"], false);
    assert_eq!(transaction_count(&api).await, count_after_first);
}

/// Repeating the same report on the same date after the computed
/// balance moves away again must re-anchor: idempotency comes from the
/// delta recomputing to 0 while tied out, not from the posting's
/// external identity.
#[tokio::test]
async fn savings_adjustment_reanchors_when_computed_balance_moves_back() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;
    let bucket_id = create_savings_bucket(&api, wallet_id, "Cofrinho de exemplo").await;
    seed_reservation(&api, wallet_id, bucket_id).await;

    let payload = json!({
        "wallet_account_id": wallet_id,
        "date": "2026-01-31",
        "balances": [{ "account_id": bucket_id, "balance_cents": 10000 }],
    });
    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/savings-adjustments",
            Some(payload.clone()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["adjustments"][0]["posted"], true);

    // The computed balance drops back to the seeded 7000.
    let (status, body) = api
        .send(
            Method::POST,
            "/api/transactions",
            Some(transaction_body(
                "2026-01-31",
                "Retirada manual de exemplo",
                legs_json(&[(bucket_id, -3000), (wallet_id, 3000)]),
            )),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");

    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/savings-adjustments",
            Some(payload),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let adjustments = body.unwrap()["adjustments"].as_array().unwrap().clone();
    assert_eq!(adjustments[0]["computed_balance_cents"], 7000);
    assert_eq!(adjustments[0]["adjustment_cents"], 3000);
    assert_eq!(adjustments[0]["posted"], true);
    assert!(adjustments[0]["transaction_id"].is_i64(), "{adjustments:?}");
    assert_eq!(dashboard_balance(&api, "Cofrinho de exemplo").await, 10000);
}

#[tokio::test]
async fn savings_adjustment_rejects_non_buckets_and_unknown_accounts() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;
    let other_wallet_id = create_account(&api, "Other Wallet", "wallet", None).await;
    let foreign_bucket_id = create_savings_bucket(&api, other_wallet_id, "Foreign bucket").await;

    for balances in [
        json!([{ "account_id": foreign_bucket_id, "balance_cents": 100 }]),
        json!([{ "account_id": wallet_id, "balance_cents": 100 }]),
        json!([{ "account_id": 9999, "balance_cents": 100 }]),
        json!([]),
    ] {
        let (status, body) = api
            .send(
                Method::POST,
                "/api/pluggy/savings-adjustments",
                Some(json!({ "wallet_account_id": wallet_id, "balances": balances })),
            )
            .await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "balances must be rejected: {body:?}"
        );
    }
}

#[tokio::test]
async fn pluggy_balances_is_empty_before_any_sync() {
    let api = Api::new(Some(fake_pluggy())).await;
    let _wallet_id = api.wallet().await;
    let (status, balances) = api.send(Method::GET, "/api/pluggy/balances", None).await;
    assert_eq!(status, StatusCode::OK, "{balances:?}");
    assert_eq!(balances.unwrap().as_array().unwrap().len(), 0);
}
