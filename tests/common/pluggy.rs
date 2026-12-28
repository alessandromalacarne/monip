#![allow(dead_code, unused_imports)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::payment_method::PaymentMethodStore;
use monip::pluggy::{
    Party, PaymentData, PluggyAccount, PluggyApi, PluggyCredentials, PluggyError, PluggyTransaction,
};
use monip::sqlite::SqliteStore;
use monip::sync::{ImportStore, PluggySync};
use monip::transaction::{NewLeg, NewTransaction, TransactionStore};
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";

pub fn credentials_json() -> Value {
    json!({
        "client_id": "cid",
        "client_secret": "s3cr3t",
        "item_id": "item-1",
    })
}
pub const MP_ACCOUNT: &str = "mp-account-1";
pub const CARD_ACCOUNT: &str = "card-account-1";

#[derive(Clone, Default)]
pub struct FakePluggy {
    pub accounts: Vec<PluggyAccount>,
    pub transactions: Vec<PluggyTransaction>,
    pub accounts_error: bool,
    pub credentials_rejected: bool,
    pub transactions_error: bool,
    pub seen_windows: Arc<Mutex<Vec<(String, String, String)>>>,
}

#[async_trait]
impl PluggyApi for FakePluggy {
    async fn accounts(
        &self,
        _credentials: &PluggyCredentials,
    ) -> Result<Vec<PluggyAccount>, PluggyError> {
        if self.credentials_rejected {
            return Err(PluggyError::CredentialsRejected);
        }
        if self.accounts_error {
            return Err(PluggyError::Upstream(
                "GET /accounts failed with status 500 (boom)".to_string(),
            ));
        }
        Ok(self.accounts.clone())
    }

    async fn transactions(
        &self,
        _credentials: &PluggyCredentials,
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

pub fn party(name: &str) -> Party {
    Party {
        name: Some(name.to_string()),
    }
}

pub fn tx(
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

pub fn fake_pluggy() -> FakePluggy {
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
        accounts: sample_accounts(),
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

pub struct Api {
    app: Router,
}

impl Api {
    pub async fn new(fake: Option<FakePluggy>) -> Self {
        let store = Arc::new(
            SqliteStore::connect("sqlite::memory:")
                .await
                .expect("connect in-memory db"),
        );
        let accounts: Arc<dyn AccountStore> = store.clone();
        let categories: Arc<dyn CategoryStore> = store.clone();
        let import_store: Arc<dyn ImportStore> = store.clone();
        let payment_methods: Arc<dyn PaymentMethodStore> = store.clone();
        let transactions: Arc<dyn TransactionStore> = store;
        let mut state = AppState::new(
            accounts.clone(),
            categories,
            transactions.clone(),
            payment_methods,
            TOKEN.to_string(),
        );
        if let Some(fake) = fake {
            state = state.with_pluggy_sync(Some(Arc::new(PluggySync::new(
                Arc::new(fake),
                import_store,
            ))));
        }
        Self { app: router(state) }
    }

    pub async fn send(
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

    pub async fn wallet(&self) -> i64 {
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

    pub async fn opening_balance(
        &self,
        wallet_id: i64,
        pluggy_account: &str,
        amount_cents: i64,
    ) -> (StatusCode, Option<Value>) {
        self.send(
            Method::POST,
            "/api/pluggy/opening-balance",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": pluggy_account,
                "amount_cents": amount_cents,
            })),
        )
        .await
    }

    pub async fn sync(&self, wallet_id: i64, pluggy_account: &str) -> (StatusCode, Option<Value>) {
        self.send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "credentials": credentials_json(),
                "wallet_account_id": wallet_id,
                "pluggy_account_id": pluggy_account,
                "date_from": "2026-01-01",
                "date_to": "2026-01-31",
            })),
        )
        .await
    }
}

fn sample_accounts() -> Vec<PluggyAccount> {
    vec![
        PluggyAccount {
            id: MP_ACCOUNT.to_string(),
            account_type: "BANK".to_string(),
            subtype: Some("CHECKING_ACCOUNT".to_string()),
            name: "Conta Mercado Pago".to_string(),
            currency_code: Some("BRL".to_string()),
            balance: None,
        },
        PluggyAccount {
            id: CARD_ACCOUNT.to_string(),
            account_type: "CREDIT".to_string(),
            subtype: Some("CREDIT_CARD".to_string()),
            name: "MP Card".to_string(),
            currency_code: Some("BRL".to_string()),
            balance: None,
        },
    ]
}

pub fn payment(payer: Option<&str>, receiver: Option<&str>, method: Option<&str>) -> PaymentData {
    PaymentData {
        payer: payer.map(party),
        receiver: receiver.map(party),
        payment_method: method.map(str::to_string),
    }
}
