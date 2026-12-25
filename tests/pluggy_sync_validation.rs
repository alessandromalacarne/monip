#![cfg(feature = "pluggy")]

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::pluggy::{Api, MP_ACCOUNT, credentials_json, fake_pluggy, party, payment, tx};
use monip::account::AccountStore;
use monip::pluggy::{PaymentData, PluggyAccount, PluggyTransaction};
use monip::sqlite::SqliteStore;
use monip::transaction::{NewLeg, NewTransaction, TransactionStore};
use serde_json::{Value, json};

fn payer_payment() -> PaymentData {
    PaymentData {
        payer: Some(party("Ana Souza")),
        receiver: None,
        payment_method: None,
    }
}

fn receiver_payment() -> PaymentData {
    PaymentData {
        payer: None,
        receiver: Some(party("Padaria")),
        payment_method: None,
    }
}

fn unsupported_amount_transactions() -> Vec<PluggyTransaction> {
    // Zero amount.
    let zero = tx(
        "tx-zero",
        Some("prov-zero"),
        0.0,
        "Zero",
        Some(payer_payment()),
    );
    // Fractional cents.
    let fractional = tx(
        "tx-frac",
        Some("prov-frac"),
        10.005,
        "Fractional",
        Some(payer_payment()),
    );
    vec![zero, fractional]
}

fn unsupported_currency_and_status_transactions() -> Vec<PluggyTransaction> {
    // Non-BRL transaction currency.
    let mut non_brl = tx(
        "tx-usd",
        Some("prov-usd"),
        -10.0,
        "USD purchase",
        Some(receiver_payment()),
    );
    non_brl.currency_code = Some("USD".to_string());
    // Malformed Pluggy date.
    let mut bad_date = tx(
        "tx-baddate",
        Some("prov-baddate"),
        -10.0,
        "Bad date",
        Some(receiver_payment()),
    );
    bad_date.date = "not-a-date".to_string();
    // Missing transaction currency: must not be assumed BRL.
    let mut no_currency = tx(
        "tx-nocurr",
        Some("prov-nocurr"),
        10.0,
        "No currency",
        Some(payer_payment()),
    );
    no_currency.currency_code = None;
    // Missing status: not the same thing as pending.
    let mut no_status = tx(
        "tx-nostatus",
        Some("prov-nostatus"),
        -10.0,
        "No status",
        Some(receiver_payment()),
    );
    no_status.status = None;
    // Unknown status.
    let mut unknown_status = tx(
        "tx-unknown",
        Some("prov-unknown"),
        -10.0,
        "Unknown status",
        Some(receiver_payment()),
    );
    unknown_status.status = Some("SCHEDULED".to_string());
    vec![non_brl, bad_date, no_currency, no_status, unknown_status]
}

#[tokio::test]
async fn sync_counts_unsupported_transactions() {
    let mut fake = fake_pluggy();
    let mut transactions = unsupported_amount_transactions();
    transactions.extend(unsupported_currency_and_status_transactions());
    fake.transactions = transactions;

    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    assert_eq!(body["duplicates"], 0);
    assert_eq!(body["skipped_pending"], 0);
    assert_eq!(body["skipped_no_counterparty"], 0);
    assert_eq!(body["skipped_unsupported"], 7);

    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn sync_rejects_existing_non_wallet_account() {
    let api = Api::new(Some(fake_pluggy())).await;
    let _wallet_id = api.wallet().await;

    let (status, body) = api
        .send(
            Method::POST,
            "/api/accounts",
            Some(json!({ "name": "Some Counterparty", "kind": "external" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let external_id = body.unwrap()["id"].as_i64().unwrap();

    let (status, _) = api.sync(external_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sync_rejects_non_brl_pluggy_account() {
    let mut fake = fake_pluggy();
    fake.accounts.push(PluggyAccount {
        id: "usd-account-1".to_string(),
        account_type: "BANK".to_string(),
        subtype: Some("CHECKING_ACCOUNT".to_string()),
        name: "USD Account".to_string(),
        currency_code: Some("USD".to_string()),
        balance: None,
    });
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.sync(wallet_id, "usd-account-1").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sync_rejects_pluggy_account_without_currency() {
    let mut fake = fake_pluggy();
    fake.accounts.push(PluggyAccount {
        id: "no-currency-account-1".to_string(),
        account_type: "BANK".to_string(),
        subtype: Some("CHECKING_ACCOUNT".to_string()),
        name: "Sem Moeda".to_string(),
        currency_code: None,
        balance: None,
    });
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.sync(wallet_id, "no-currency-account-1").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sync_rejects_invalid_dates_and_empty_account() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let post = |payload: Value| {
        let api = &api;
        async move {
            api.send(Method::POST, "/api/pluggy/sync", Some(payload))
                .await
        }
    };

    let (status, _) = post(json!({
        "credentials": credentials_json(),
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_from": "2026-13-01",
        "date_to": "2026-01-31",
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = post(json!({
        "credentials": credentials_json(),
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_from": "2026-01-01",
        "date_to": "31-01-2026",
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(wallet_id, "   ").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sync_defaults_single_bound_windows() {
    let fake = fake_pluggy();
    let seen = fake.seen_windows.clone();
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let post = |payload: Value| {
        let api = &api;
        async move {
            api.send(Method::POST, "/api/pluggy/sync", Some(payload))
                .await
        }
    };

    // Only date_to given: date_from defaults to the start of the inclusive
    // 90-day window ending at date_to.
    let (status, body) = post(json!({
        "credentials": credentials_json(),
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_to": "2026-03-31",
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    {
        let seen = seen.lock().unwrap();
        let (_, from, to) = seen.last().expect("one fetch window");
        assert_eq!(to, "2026-03-31");
        let from = chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").unwrap();
        let to = chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d").unwrap();
        assert_eq!(to.signed_duration_since(from).num_days() + 1, 90);
    }

    // Only date_from given: date_to defaults to today at fixed -03:00.
    let today = today_at_minus_three();
    let (status, body) = post(json!({
        "credentials": credentials_json(),
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_from": "2026-01-01",
    }))
    .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    {
        let seen = seen.lock().unwrap();
        let (_, from, to) = seen.last().expect("one fetch window");
        assert_eq!(from, "2026-01-01");
        assert_eq!(to, &today);
    }
}

fn today_at_minus_three() -> String {
    chrono::Utc::now()
        .with_timezone(&chrono::FixedOffset::east_opt(-3 * 60 * 60).expect("fixed -03:00 offset"))
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

fn race_transaction(wallet_id: i64, external_id: i64) -> NewTransaction {
    NewTransaction {
        date: "2026-01-10".to_string(),
        description: "Concurrent import".to_string(),
        category_id: None,
        legs: vec![
            NewLeg {
                account_id: wallet_id,
                amount_cents: -2590,
            },
            NewLeg {
                account_id: external_id,
                amount_cents: 2590,
            },
        ],
    }
}

#[tokio::test]
async fn concurrent_imports_of_same_external_id_count_duplicates_not_errors() {
    // A file database (pool of 5) so the racing transactions really overlap;
    // an in-memory database serializes on its single connection.
    let path =
        std::env::temp_dir().join(format!("monip-pluggy-race-test-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}", path.display());
    let store = Arc::new(SqliteStore::connect(&url).await.expect("connect file db"));
    let wallet = store
        .create_account("Mercado Pago", monip::account::AccountKind::Wallet, None)
        .await
        .expect("wallet");
    let external = store
        .create_account("Padaria", monip::account::AccountKind::External, None)
        .await
        .expect("external");

    let new_tx = race_transaction(wallet.id, external.id);

    let mut handles = Vec::new();
    for _ in 0..16 {
        let store = store.clone();
        let new_tx = new_tx.clone();
        handles.push(tokio::spawn(async move {
            store
                .create_imported_transaction("pluggy", "prov-race", new_tx)
                .await
        }));
    }
    let mut created = 0;
    let mut duplicates = 0;
    for handle in handles {
        let result = handle.await.expect("task panicked");
        let result = result.expect("concurrent duplicate must not error");
        if result.is_some() {
            created += 1;
        } else {
            duplicates += 1;
        }
    }
    assert_eq!(created, 1);
    assert_eq!(duplicates, 15);
    let _ = std::fs::remove_file(&path);
}

fn colliding_transactions() -> Vec<PluggyTransaction> {
    vec![
        tx(
            "tx-collide-wallet",
            Some("prov-collide-wallet"),
            100.0,
            "Pix recebido",
            Some(payment(Some("Mercado Pago"), None, Some("PIX"))),
        ),
        tx(
            "tx-normal",
            Some("prov-normal"),
            -25.90,
            "Compra no débito",
            Some(payment(None, Some("Padaria Pão Dourado"), None)),
        ),
        tx(
            "tx-collide-equity",
            Some("prov-collide-equity"),
            -5.0,
            "Aporte",
            Some(payment(None, Some("Initial Capital"), None)),
        ),
        tx(
            "tx-collide-wallet-2",
            Some("prov-collide-wallet-2"),
            -7.0,
            "Pix enviado",
            Some(payment(None, Some("Mercado Pago"), Some("PIX"))),
        ),
    ]
}

#[tokio::test]
async fn sync_skips_and_reports_counterparty_name_collisions() {
    let mut fake = fake_pluggy();
    fake.transactions = colliding_transactions();

    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;
    let (status, body) = api
        .send(
            Method::POST,
            "/api/accounts",
            Some(json!({ "name": "Initial Capital", "kind": "equity" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body:?}");
    let equity_id = body.unwrap()["id"].as_i64().unwrap();

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 1);
    assert_eq!(body["skipped_name_collision"], 3);

    let collisions = body["name_collisions"]
        .as_array()
        .expect("collisions array");
    assert_eq!(collisions.len(), 2, "{collisions:?}");
    assert_eq!(collisions[0]["name"], "Mercado Pago");
    assert_eq!(collisions[0]["account_id"], wallet_id);
    assert_eq!(collisions[0]["kind"], "wallet");
    assert_eq!(collisions[1]["name"], "Initial Capital");
    assert_eq!(collisions[1]["account_id"], equity_id);
    assert_eq!(collisions[1]["kind"], "equity");

    // Each colliding transaction also appears in `skipped` with its reason.
    let skipped = body["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 3, "{skipped:?}");
    assert!(
        skipped
            .iter()
            .all(|entry| entry["reason"] == "name_collision")
    );
    let collide = skipped
        .iter()
        .find(|entry| entry["pluggy_id"] == "tx-collide-equity")
        .expect("collision entry");
    assert_eq!(collide["counterparty"], "Initial Capital");

    // The non-colliding row still imports; the sync does not abort.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 1);
}
