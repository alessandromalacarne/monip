#![cfg(feature = "pluggy")]

mod common;

use axum::http::{Method, StatusCode};
use common::pluggy::{Api, FakePluggy, MP_ACCOUNT, fake_pluggy};
use serde_json::json;

fn fake_with_balance(balance: f64) -> FakePluggy {
    let mut fake = fake_pluggy();
    fake.accounts[0].balance = Some(balance);
    fake
}

/// On the first sync of a wallet with no prior transactions, sync
/// derives the implied opening (Pluggy balance minus the wallet balance
/// the imported rows produce) and posts it in the same import
/// transaction, so the wallet ties to Pluggy immediately. Later syncs
/// never re-post it; the manual endpoint stays as the path for wallets
/// that already had activity before their first sync.
#[tokio::test]
async fn first_sync_auto_posts_implied_opening_balance() {
    // fake_pluggy imports +100.00, -25.90 and a -5.00 suspense row onto
    // the wallet: 6910¢. Opening bridges to the R$ 200.00 balance.
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["pluggy_balance_cents"], 20000);
    assert_eq!(body["wallet_balance_cents"], 20000);
    assert_eq!(body["implied_opening_cents"], 0);

    // The opening was posted: 3 imported transactions + 1 opening.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 3 + 1);
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let kinds: Vec<&str> = accounts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["kind"].as_str().unwrap())
        .collect();
    assert!(kinds.contains(&"equity"), "{kinds:?}");
}

/// Syncs a wallet that already had manual activity before its first
/// sync, so the first-sync auto-opening does not fire and the manual
/// opening endpoint remains the path under test. Wallet sum after sync:
/// seed -1000, imported +10000/-2590/-500 = 5910 cents, so the manual
/// opening that ties to the R$ 200.00 Pluggy balance is 14090.
async fn synced_api() -> (Api, i64) {
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;
    let (status, body) = api
        .send(
            Method::POST,
            "/api/accounts",
            Some(json!({ "name": "Seed counterparty", "kind": "external" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let external_id = body.unwrap()["id"].as_i64().unwrap();
    let (status, body) = api
        .send(
            Method::POST,
            "/api/transactions",
            Some(json!({
                "date": "2026-01-10",
                "description": "Seed entry",
                "category_id": null,
                "legs": [
                    { "account_id": wallet_id, "amount_cents": -1000 },
                    { "account_id": external_id, "amount_cents": 1000 },
                ],
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let (status, _) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK);
    (api, wallet_id)
}

fn leg_amount(legs: &serde_json::Value, account_id: i64) -> i64 {
    legs.as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_id"] == account_id)
        .expect("leg")["amount_cents"]
        .as_i64()
        .unwrap()
}

#[tokio::test]
async fn opening_balance_posts_once_against_equity_before_first_transaction() {
    let (api, wallet_id) = synced_api().await;

    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 14090).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["already_posted"], false);
    let tx = &body["transaction"];
    // Dated the day before the earliest wallet transaction (2026-01-10).
    assert_eq!(tx["date"], "2026-01-09");
    assert_eq!(tx["description"], "Pluggy opening balance");
    let legs = &tx["legs"];
    assert_eq!(leg_amount(legs, wallet_id), 14090);

    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let equity = accounts
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "equity")
        .expect("equity account");
    assert_eq!(leg_amount(legs, equity["id"].as_i64().unwrap()), -14090);

    // Wallet now reconciles with Pluggy's balance, and equity does not
    // count toward net worth.
    let (status, dashboard) = api.send(Method::GET, "/api/dashboard", None).await;
    assert_eq!(status, StatusCode::OK, "{dashboard:?}");
    let dashboard = dashboard.unwrap();
    let wallet_balance = dashboard["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == wallet_id)
        .unwrap()["balance_cents"]
        .as_i64()
        .unwrap();
    assert_eq!(wallet_balance, 20000);
    assert_eq!(dashboard["net_worth_cents"].as_i64().unwrap(), 20000);
}

#[tokio::test]
async fn opening_balance_replay_is_idempotent_and_changed_amount_is_refused() {
    let (api, wallet_id) = synced_api().await;
    let (status, _) = api.opening_balance(wallet_id, MP_ACCOUNT, 14090).await;
    assert_eq!(status, StatusCode::OK);

    // Posting again returns the original entry; a different amount is
    // refused: the opening is a confirmed historical fact, not a plug
    // that moves.
    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 14090).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["already_posted"], true);

    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 999).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 5);
}

#[tokio::test]
async fn opening_balance_rejects_zero_amount_and_unknown_wallet() {
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.opening_balance(wallet_id, MP_ACCOUNT, 0).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.opening_balance(9999, MP_ACCOUNT, 100).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
