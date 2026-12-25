#![cfg(feature = "pluggy")]

mod common;

use axum::http::{Method, StatusCode};
use common::pluggy::{Api, FakePluggy, MP_ACCOUNT, fake_pluggy};

fn fake_with_balance(balance: f64) -> FakePluggy {
    let mut fake = fake_pluggy();
    fake.accounts[0].balance = Some(balance);
    fake
}

/// The sync report carries Pluggy's balance and the implied opening
/// (Pluggy balance minus the wallet's Monip balance after import), but
/// posting that opening is a separate, explicit step: sync must not
/// invent the number on its own.
#[tokio::test]
async fn sync_reports_implied_opening_without_posting_it() {
    // fake_pluggy imports +100.00 and -25.90 onto the wallet: 7410¢.
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["pluggy_balance_cents"], 20000);
    assert_eq!(body["wallet_balance_cents"], 7410);
    assert_eq!(body["implied_opening_cents"], 12590);

    // Nothing was posted: only the two imported transactions exist and
    // no equity account was created.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 2);
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let kinds: Vec<&str> = accounts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["kind"].as_str().unwrap())
        .collect();
    assert!(!kinds.contains(&"equity"), "{kinds:?}");
}

async fn synced_api() -> (Api, i64) {
    let api = Api::new(Some(fake_with_balance(200.00))).await;
    let wallet_id = api.wallet().await;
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

    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 12590).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["already_posted"], false);
    let tx = &body["transaction"];
    // Dated the day before the earliest wallet transaction (2026-01-10).
    assert_eq!(tx["date"], "2026-01-09");
    assert_eq!(tx["description"], "Pluggy opening balance");
    let legs = &tx["legs"];
    assert_eq!(leg_amount(legs, wallet_id), 12590);

    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let equity = accounts
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["kind"] == "equity")
        .expect("equity account");
    assert_eq!(leg_amount(legs, equity["id"].as_i64().unwrap()), -12590);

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
    let (status, _) = api.opening_balance(wallet_id, MP_ACCOUNT, 12590).await;
    assert_eq!(status, StatusCode::OK);

    // Posting again returns the original entry; a different amount is
    // refused: the opening is a confirmed historical fact, not a plug
    // that moves.
    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 12590).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["already_posted"], true);

    let (status, body) = api.opening_balance(wallet_id, MP_ACCOUNT, 999).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 3);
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
