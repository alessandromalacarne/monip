use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::pluggy::{
    Merchant, Party, PaymentData, PluggyAccount, PluggyApi, PluggyError, PluggyTransaction,
};
use monip::sqlite::SqliteStore;
use monip::sync::PluggySync;
use monip::transaction::{NewLeg, NewTransaction, TransactionStore};
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";
const ITEM_ID: &str = "item-1";
const MP_ACCOUNT: &str = "mp-account-1";
const CARD_ACCOUNT: &str = "card-account-1";

#[derive(Clone, Default)]
struct FakePluggy {
    accounts: Vec<PluggyAccount>,
    transactions: Vec<PluggyTransaction>,
    accounts_error: bool,
    transactions_error: bool,
    seen_windows: Arc<Mutex<Vec<(String, String, String)>>>,
}

#[async_trait]
impl PluggyApi for FakePluggy {
    async fn accounts(&self, _item_id: &str) -> Result<Vec<PluggyAccount>, PluggyError> {
        if self.accounts_error {
            return Err(PluggyError::Upstream(
                "GET /accounts failed with status 500 (boom)".to_string(),
            ));
        }
        Ok(self.accounts.clone())
    }

    async fn transactions(
        &self,
        account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<Vec<PluggyTransaction>, PluggyError> {
        if self.transactions_error {
            return Err(PluggyError::Upstream(
                "GET /v2/transactions failed with status 500 (boom)".to_string(),
            ));
        }
        self.seen_windows.lock().unwrap().push((
            account_id.to_string(),
            date_from.to_string(),
            date_to.to_string(),
        ));
        Ok(self
            .transactions
            .iter()
            .filter(|tx| tx.account_id == account_id)
            .cloned()
            .collect())
    }
}

fn party(name: &str) -> Party {
    Party {
        name: Some(name.to_string()),
    }
}

fn tx(
    id: &str,
    provider_id: Option<&str>,
    amount: f64,
    description: &str,
    payment_data: Option<PaymentData>,
) -> PluggyTransaction {
    PluggyTransaction {
        id: id.to_string(),
        provider_id: provider_id.map(str::to_string),
        description: description.to_string(),
        amount,
        date: "2026-01-10T15:00:00.000Z".to_string(),
        currency_code: Some("BRL".to_string()),
        status: Some("POSTED".to_string()),
        account_id: MP_ACCOUNT.to_string(),
        operation_type: None,
        payment_data,
        merchant: None,
    }
}

fn fake_pluggy() -> FakePluggy {
    let mut pending = tx(
        "tx-pending",
        Some("prov-pending"),
        -10.0,
        "Scheduled payment",
        Some(PaymentData {
            payer: None,
            receiver: Some(party("Landlord")),
            payment_method: Some("PIX".to_string()),
        }),
    );
    pending.status = Some("PENDING".to_string());

    FakePluggy {
        accounts: vec![
            PluggyAccount {
                id: MP_ACCOUNT.to_string(),
                account_type: "BANK".to_string(),
                subtype: Some("CHECKING_ACCOUNT".to_string()),
                name: "Conta Mercado Pago".to_string(),
                currency_code: Some("BRL".to_string()),
            },
            PluggyAccount {
                id: CARD_ACCOUNT.to_string(),
                account_type: "CREDIT".to_string(),
                subtype: Some("CREDIT_CARD".to_string()),
                name: "MP Card".to_string(),
                currency_code: Some("BRL".to_string()),
            },
        ],
        transactions: vec![
            tx(
                "tx-1",
                Some("prov-1"),
                100.00,
                "Pix recebido",
                Some(PaymentData {
                    payer: Some(party("  João   Silva ")),
                    receiver: None,
                    payment_method: Some("PIX".to_string()),
                }),
            ),
            tx(
                "tx-2",
                Some("prov-2"),
                -25.90,
                "Compra no débito",
                Some(PaymentData {
                    payer: None,
                    receiver: Some(party("Padaria Pão Dourado")),
                    payment_method: None,
                }),
            ),
            pending,
            tx("tx-4", Some("prov-4"), -5.00, "Sem contraparte", None),
        ],
        ..Default::default()
    }
}

struct Api {
    app: Router,
}

impl Api {
    async fn new(fake: Option<FakePluggy>) -> Self {
        let store = Arc::new(
            SqliteStore::connect("sqlite::memory:")
                .await
                .expect("connect in-memory db"),
        );
        let accounts: Arc<dyn AccountStore> = store.clone();
        let categories: Arc<dyn CategoryStore> = store.clone();
        let transactions: Arc<dyn TransactionStore> = store;
        let mut state = AppState::new(
            accounts.clone(),
            categories,
            transactions.clone(),
            TOKEN.to_string(),
        );
        if let Some(fake) = fake {
            state = state.with_pluggy_sync(Some(Arc::new(PluggySync::new(
                Arc::new(fake),
                ITEM_ID.to_string(),
                accounts,
                transactions,
            ))));
        }
        Self { app: router(state) }
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Option<Value>) {
        let mut builder = Request::builder()
            .method(method)
            .uri(uri)
            .header("authorization", format!("Bearer {TOKEN}"));
        let body = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .app
            .clone()
            .oneshot(builder.body(body).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        let value = if bytes.is_empty() {
            None
        } else {
            Some(serde_json::from_slice(&bytes).expect("json body"))
        };
        (status, value)
    }

    async fn wallet(&self) -> i64 {
        let (status, body) = self
            .send(
                Method::POST,
                "/api/accounts",
                Some(json!({ "name": "Mercado Pago", "kind": "wallet" })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        body.unwrap()["id"].as_i64().unwrap()
    }

    async fn sync(&self, wallet_id: i64, pluggy_account: &str) -> (StatusCode, Option<Value>) {
        self.send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": pluggy_account,
                "date_from": "2026-01-01",
                "date_to": "2026-01-31",
            })),
        )
        .await
    }
}

#[tokio::test]
async fn sync_imports_posted_transactions_and_skips_the_rest() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 1 + 1);
    assert_eq!(body["duplicates"], 0);
    assert_eq!(body["skipped_pending"], 1);
    assert_eq!(body["skipped_no_counterparty"], 1);
    assert_eq!(body["skipped_unsupported"], 0);

    // Re-syncing the same window dedups on providerId.
    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    assert_eq!(body["duplicates"], 2);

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
    assert_eq!(txs.as_array().unwrap().len(), 2);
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
    let (status, body) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body.as_array().unwrap().len(), 2);
    assert_eq!(body[0]["id"], MP_ACCOUNT);
    assert_eq!(body[0]["type"], "BANK");
}

#[tokio::test]
async fn pluggy_endpoints_require_configuration() {
    let api = Api::new(None).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, _) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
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
        .create_account("Mercado Pago", monip::account::AccountKind::Wallet)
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
async fn sync_counts_unsupported_transactions() {
    let payer = || {
        Some(PaymentData {
            payer: Some(party("Ana Souza")),
            receiver: None,
            payment_method: None,
        })
    };
    let receiver = || {
        Some(PaymentData {
            payer: None,
            receiver: Some(party("Padaria")),
            payment_method: None,
        })
    };

    // Zero amount.
    let zero = tx("tx-zero", Some("prov-zero"), 0.0, "Zero", payer());
    // Fractional cents.
    let fractional = tx("tx-frac", Some("prov-frac"), 10.005, "Fractional", payer());
    // Non-BRL transaction currency.
    let mut non_brl = tx("tx-usd", Some("prov-usd"), -10.0, "USD purchase", receiver());
    non_brl.currency_code = Some("USD".to_string());
    // Malformed Pluggy date.
    let mut bad_date = tx("tx-baddate", Some("prov-baddate"), -10.0, "Bad date", receiver());
    bad_date.date = "not-a-date".to_string();
    // Missing transaction currency: must not be assumed BRL.
    let mut no_currency = tx("tx-nocurr", Some("prov-nocurr"), 10.0, "No currency", payer());
    no_currency.currency_code = None;
    // Missing status: not the same thing as pending.
    let mut no_status = tx("tx-nostatus", Some("prov-nostatus"), -10.0, "No status", receiver());
    no_status.status = None;
    // Unknown status.
    let mut unknown_status =
        tx("tx-unknown", Some("prov-unknown"), -10.0, "Unknown status", receiver());
    unknown_status.status = Some("SCHEDULED".to_string());

    let mut fake = fake_pluggy();
    fake.transactions = vec![
        zero,
        fractional,
        non_brl,
        bad_date,
        no_currency,
        no_status,
        unknown_status,
    ];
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
    });
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.sync(wallet_id, "no-currency-account-1").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn sync_rejects_invalid_dates_and_empty_account_and_defaults_single_bounds() {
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

    let (status, _) = post(json!({
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_from": "2026-13-01",
        "date_to": "2026-01-31",
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = post(json!({
        "wallet_account_id": wallet_id,
        "pluggy_account_id": MP_ACCOUNT,
        "date_from": "2026-01-01",
        "date_to": "31-01-2026",
    }))
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(wallet_id, "   ").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Only date_to given: date_from defaults to the start of the inclusive
    // 90-day window ending at date_to.
    let (status, body) = post(json!({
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
    let today = chrono::Utc::now()
        .with_timezone(
            &chrono::FixedOffset::east_opt(-3 * 60 * 60).expect("fixed -03:00 offset"),
        )
        .date_naive()
        .format("%Y-%m-%d")
        .to_string();
    let (status, body) = post(json!({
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
    let (status, _) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn concurrent_imports_of_same_external_id_count_duplicates_not_errors() {
    // A file database (pool of 5) so the racing transactions really overlap;
    // an in-memory database serializes on its single connection.
    let path =
        std::env::temp_dir().join(format!("monip-pluggy-race-test-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}", path.display());
    let store = Arc::new(
        SqliteStore::connect(&url)
            .await
            .expect("connect file db"),
    );
    let wallet = store
        .create_account("Mercado Pago", monip::account::AccountKind::Wallet)
        .await
        .expect("wallet");
    let external = store
        .create_account("Padaria", monip::account::AccountKind::External)
        .await
        .expect("external");

    let new_tx = NewTransaction {
        date: "2026-01-10".to_string(),
        description: "Concurrent import".to_string(),
        category_id: None,
        legs: vec![
            NewLeg {
                account_id: wallet.id,
                amount_cents: -2590,
            },
            NewLeg {
                account_id: external.id,
                amount_cents: 2590,
            },
        ],
    };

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

#[tokio::test]
async fn sync_skips_and_reports_counterparty_name_collisions() {
    let collide_wallet = tx(
        "tx-collide-wallet",
        Some("prov-collide-wallet"),
        100.0,
        "Pix recebido",
        Some(PaymentData {
            payer: Some(party("Mercado Pago")),
            receiver: None,
            payment_method: Some("PIX".to_string()),
        }),
    );
    let normal = tx(
        "tx-normal",
        Some("prov-normal"),
        -25.90,
        "Compra no débito",
        Some(PaymentData {
            payer: None,
            receiver: Some(party("Padaria Pão Dourado")),
            payment_method: None,
        }),
    );
    let collide_equity = tx(
        "tx-collide-equity",
        Some("prov-collide-equity"),
        -5.0,
        "Aporte",
        Some(PaymentData {
            payer: None,
            receiver: Some(party("Initial Capital")),
            payment_method: None,
        }),
    );
    let collide_wallet_again = tx(
        "tx-collide-wallet-2",
        Some("prov-collide-wallet-2"),
        -7.0,
        "Pix enviado",
        Some(PaymentData {
            payer: None,
            receiver: Some(party("Mercado Pago")),
            payment_method: Some("PIX".to_string()),
        }),
    );

    let mut fake = fake_pluggy();
    fake.transactions = vec![
        collide_wallet,
        normal,
        collide_equity,
        collide_wallet_again,
    ];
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

    let collisions = body["name_collisions"].as_array().expect("collisions array");
    assert_eq!(collisions.len(), 2, "{collisions:?}");
    assert_eq!(collisions[0]["name"], "Mercado Pago");
    assert_eq!(collisions[0]["account_id"], wallet_id);
    assert_eq!(collisions[0]["kind"], "wallet");
    assert_eq!(collisions[1]["name"], "Initial Capital");
    assert_eq!(collisions[1]["account_id"], equity_id);
    assert_eq!(collisions[1]["kind"], "equity");

    // The non-colliding row still imports; the sync does not abort.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 1);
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
