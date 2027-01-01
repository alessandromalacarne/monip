#![cfg(feature = "pluggy")]

mod common;

use axum::http::{Method, StatusCode};
use common::pluggy::{
    Api, CARD_ACCOUNT, FakePluggy, MP_ACCOUNT, credentials_json, fake_pluggy, tx,
};
use monip::account::AccountStore;
use monip::pluggy::Merchant;
use monip::sqlite::SqliteStore;
use serde_json::json;

#[tokio::test]
async fn sync_imports_posted_transactions_and_skips_the_rest() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    // The no-counterparty row imports against Pluggy suspense instead
    // of being dropped; only the pending row is skipped.
    assert_eq!(body["created"], 1 + 1 + 1);
    assert_eq!(body["duplicates"], 0);
    assert_eq!(body["skipped_pending"], 1);
    assert_eq!(body["skipped_no_counterparty"], 0);
    assert_eq!(body["skipped_unsupported"], 0);

    // Each skipped transaction is reported with its reason, not just counted.
    let skipped = body["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    let pending = skipped
        .iter()
        .find(|entry| entry["pluggy_id"] == "tx-pending")
        .expect("pending entry");
    assert_eq!(pending["reason"], "pending");
    assert_eq!(pending["description"], "Scheduled payment");
    assert_eq!(pending["amount_cents"], -1000);
    assert_eq!(pending["counterparty"], "Landlord");
}

#[tokio::test]
async fn sync_reports_unsupported_skips_with_specific_reasons() {
    let mut unknown_status = tx("tx-unknown", Some("prov-unknown"), -1.0, "Mystery", None);
    unknown_status.status = Some("SCHEDULED".to_string());
    let mut fractional = tx(
        "tx-fractional",
        Some("prov-fractional"),
        -10.005,
        "Fractional",
        None,
    );
    fractional.status = Some("POSTED".to_string());
    let mut bad_date = tx("tx-bad-date", Some("prov-bad-date"), -2.0, "Bad date", None);
    bad_date.date = "not-a-date".to_string();
    let mut dollar = tx("tx-dollar", Some("prov-dollar"), -3.0, "Dollar", None);
    dollar.currency_code = Some("USD".to_string());

    let mut fake = fake_pluggy();
    fake.transactions = vec![unknown_status, fractional, bad_date, dollar];
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    // All four roll up into the existing unsupported counter.
    assert_eq!(body["skipped_unsupported"], 4);

    let skipped = body["skipped"].as_array().expect("skipped array");
    assert_eq!(skipped.len(), 4, "{skipped:?}");
    let reason_of = |pluggy_id: &str| {
        skipped
            .iter()
            .find(|entry| entry["pluggy_id"] == pluggy_id)
            .unwrap_or_else(|| panic!("{pluggy_id} missing in {skipped:?}"))["reason"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert_eq!(reason_of("tx-unknown"), "unknown_status");
    assert_eq!(reason_of("tx-fractional"), "unsupported_amount");
    assert_eq!(reason_of("tx-bad-date"), "invalid_date");
    assert_eq!(reason_of("tx-dollar"), "unsupported_amount");
}

#[tokio::test]
async fn sync_resync_dedups_on_provider_id() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    // Re-syncing the same window dedups on providerId.
    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    assert_eq!(body["duplicates"], 2 + 1);
}

#[tokio::test]
async fn sync_creates_external_accounts_and_balanced_legs() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    // Ledger state: external accounts created per counterparty, legs sum to zero.
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let find = |name: &str| {
        accounts
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("account {name} missing in {accounts}"))
            .clone()
    };
    let joao = find("João Silva");
    let padaria = find("Padaria Pão Dourado");
    assert_eq!(joao["kind"], "external");
    assert_eq!(padaria["kind"], "external");

    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    let txs = txs.unwrap();
    assert_eq!(txs.as_array().unwrap().len(), 2 + 1);
    for tx in txs.as_array().unwrap() {
        let legs = tx["legs"].as_array().unwrap();
        let sum: i64 = legs
            .iter()
            .map(|l| l["amount_cents"].as_i64().unwrap())
            .sum();
        assert_eq!(sum, 0, "{tx}");
    }
    let credit = txs
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["description"] == "Pix recebido")
        .unwrap();
    assert_eq!(credit["date"], "2026-01-10");
    let wallet_leg = credit["legs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_id"] == wallet_id)
        .unwrap();
    assert_eq!(wallet_leg["amount_cents"], 10000);
    let external_leg = credit["legs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_id"] == joao["id"])
        .unwrap();
    assert_eq!(external_leg["amount_cents"], -10000);
}

fn mercado_pago_fake() -> FakePluggy {
    let rows: &[(&str, &str, f64, &str)] = &[
        (
            "mp-reservado",
            "mp-prov-reservado",
            -100.00,
            "Dinheiro reservado Cofrinho de exemplo",
        ),
        (
            "mp-retirado",
            "mp-prov-retirado",
            30.00,
            "Dinheiro retirado Cofrinho de exemplo",
        ),
        (
            "mp-pix-enviado",
            "mp-prov-pix-enviado",
            -25.90,
            "Pix enviado Ana Souza",
        ),
        (
            "mp-pagamento",
            "mp-prov-pagamento",
            -6.00,
            "Pagamento Padaria Exemplo",
        ),
        ("mp-rendimentos", "mp-prov-rend", 0.01, "Rendimentos"),
        ("mp-deposito", "mp-prov-dep", 90.00, "Depósito de dinheiro"),
        ("mp-bitcoin", "mp-prov-btc", -200.00, "Compra de Bitcoin"),
        ("mp-desconhecido", "mp-prov-desc", -5.00, "Sem contraparte"),
    ];
    let mut fake = fake_pluggy();
    fake.transactions = rows
        .iter()
        .map(|(id, provider_id, amount, description)| {
            tx(id, Some(provider_id), *amount, description, None)
        })
        .collect();
    fake
}

async fn sync_mercado_pago_rows() -> (Api, i64, serde_json::Value) {
    let api = Api::new(Some(mercado_pago_fake())).await;
    let wallet_id = api.wallet().await;
    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    (api, wallet_id, body.unwrap())
}

/// Mercado Pago rows carry no structured counterparty: the name only
/// exists inside `description`. Cofrinho moves must land on a savings
/// account linked to the synced wallet; pix/pagamento rows on external
/// accounts; unmatched descriptions import against Pluggy suspense.
#[tokio::test]
async fn sync_imports_mercado_pago_description_rows() {
    let (api, wallet_id, body) = sync_mercado_pago_rows().await;
    assert_eq!(body["created"], 8, "{body:?}");
    assert_eq!(body["skipped_no_counterparty"], 0, "{body:?}");
    assert_eq!(body["skipped_unsupported"], 0, "{body:?}");

    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let find = |name: &str| {
        accounts
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("account {name} missing in {accounts}"))
            .clone()
    };
    let cofrinho = find("Cofrinho de exemplo");
    assert_eq!(cofrinho["kind"], "savings");
    assert_eq!(cofrinho["parent_account_id"], wallet_id);
    for name in [
        "Ana Souza",
        "Padaria Exemplo",
        "Rendimentos",
        "Depósito de dinheiro",
        "Bitcoin",
    ] {
        let account = find(name);
        assert_eq!(account["kind"], "external", "{account}");
        assert_eq!(account["parent_account_id"], serde_json::Value::Null);
    }
}

/// The reservation drops the wallet balance and the withdrawal
/// restores it; the savings bucket holds the difference. Net worth
/// (wallet + savings) only moves for real external flows.
#[tokio::test]
async fn sync_mercado_pago_cofrinho_moves_keep_net_worth() {
    let (api, _, _) = sync_mercado_pago_rows().await;
    let (status, dashboard) = api.send(Method::GET, "/api/dashboard", None).await;
    assert_eq!(status, StatusCode::OK, "{dashboard:?}");
    let dashboard = dashboard.unwrap();
    let balance_of = |name: &str| {
        dashboard["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("{name} missing in {dashboard}"))["balance_cents"]
            .as_i64()
            .unwrap()
    };
    // The unmatched -5.00 row now lands on the wallet too (against
    // Pluggy suspense), so it counts toward wallet and net worth.
    assert_eq!(
        balance_of("Mercado Pago"),
        -10000 + 3000 - 2590 - 600 + 1 + 9000 - 20000 - 500
    );
    assert_eq!(balance_of("Cofrinho de exemplo"), 10000 - 3000);
    assert_eq!(
        dashboard["net_worth_cents"].as_i64().unwrap(),
        -2590 - 600 + 1 + 9000 - 20000 - 500
    );
}

#[tokio::test]
async fn sync_defaults_to_a_90_day_window() {
    let fake = fake_pluggy();
    let seen = fake.seen_windows.clone();
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "credentials": credentials_json(),
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (_, from, to) = &seen[0];
    let from = chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").unwrap();
    let to = chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d").unwrap();
    // Inclusive span [from, to] is exactly 90 calendar days.
    assert_eq!(to.signed_duration_since(from).num_days() + 1, 90);
}

#[tokio::test]
async fn sync_rejects_credit_accounts_unknown_wallets_and_bad_windows() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.sync(wallet_id, CARD_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(9999, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(wallet_id, "no-such-account").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "credentials": credentials_json(),
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
                "date_from": "2026-02-01",
                "date_to": "2026-01-01",
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn pluggy_accounts_endpoint_lists_item_accounts() {
    let api = Api::new(Some(fake_pluggy())).await;
    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/accounts",
            Some(json!({ "credentials": credentials_json() })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body.as_array().unwrap().len(), 2);
    assert_eq!(body[0]["id"], MP_ACCOUNT);
    assert_eq!(body[0]["type"], "BANK");
}

#[tokio::test]
async fn features_endpoint_reports_pluggy_compiled_in() {
    let api = Api::new(Some(fake_pluggy())).await;
    let (status, body) = api.send(Method::GET, "/api/features", None).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["pluggy"], true);
}

#[tokio::test]
async fn pluggy_endpoints_require_client_credentials() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    // Sync without credentials in the body is rejected before any import.
    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    // Accounts without credentials is rejected too.
    let (status, _) = api
        .send(Method::POST, "/api/pluggy/accounts", Some(json!({})))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Empty credential fields are rejected, not forwarded upstream.
    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/accounts",
            Some(json!({
                "credentials": { "client_id": " ", "client_secret": "s", "item_id": "i" }
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn pluggy_endpoints_require_configuration() {
    let api = Api::new(None).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/accounts",
            Some(json!({ "credentials": credentials_json() })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn merchant_name_wins_for_debits_without_receiver() {
    let mut fake = fake_pluggy();
    let mut merchant_tx = tx("tx-5", Some("prov-5"), -42.50, "Compra", None);
    merchant_tx.merchant = Some(Merchant {
        name: Some("Livraria Cultura".to_string()),
    });
    fake.transactions = vec![merchant_tx];
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["created"], 1);

    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let names: Vec<&str> = accounts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Livraria Cultura"), "{names:?}");
}

#[tokio::test]
async fn sqlite_migrations_are_idempotent_on_reopen() {
    let path = std::env::temp_dir().join(format!("monip-pluggy-test-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}", path.display());

    let store = SqliteStore::connect(&url).await.expect("first connect");
    store
        .create_account("Mercado Pago", monip::account::AccountKind::Wallet, None)
        .await
        .expect("create account");
    drop(store);

    let store = SqliteStore::connect(&url).await.expect("second connect");
    let accounts = store.list_accounts().await.expect("list accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].name, "Mercado Pago");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn pluggy_upstream_errors_return_500_without_leaking_details() {
    let mut fake = fake_pluggy();
    fake.transactions_error = true;
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body:?}");
    assert_eq!(body.unwrap()["error"], "internal server error");

    let mut fake = fake_pluggy();
    fake.accounts_error = true;
    let api = Api::new(Some(fake)).await;
    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/accounts",
            Some(json!({ "credentials": credentials_json() })),
        )
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn pluggy_rejected_credentials_return_422_with_reason() {
    let mut fake = fake_pluggy();
    fake.credentials_rejected = true;
    let api = Api::new(Some(fake)).await;

    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/accounts",
            Some(json!({ "credentials": credentials_json() })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");
    let message = body.unwrap()["error"].as_str().unwrap().to_string();
    assert!(message.contains("rejected the credentials"), "{message}");
}

#[tokio::test]
async fn sync_rejects_unknown_payload_fields() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "credentials": credentials_json(),
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
                "date_from": "2026-01-01",
                "date_to": "2026-01-31",
                "dateFrom": "2026-01-01",
                "dry_run": true
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Rejected before the handler ran: nothing was imported.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 0);
}
