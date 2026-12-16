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
use monip::transaction::TransactionStore;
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
    seen_windows: Arc<Mutex<Vec<(String, String, String)>>>,
}

#[async_trait]
impl PluggyApi for FakePluggy {
    async fn accounts(&self, _item_id: &str) -> Result<Vec<PluggyAccount>, PluggyError> {
        Ok(self.accounts.clone())
    }

    async fn transactions(
        &self,
        account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<Vec<PluggyTransaction>, PluggyError> {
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
    assert_eq!(to.signed_duration_since(from).num_days(), 90);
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
