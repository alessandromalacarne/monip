use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

#[derive(Debug, thiserror::Error)]
pub enum PluggyError {
    #[error("pluggy upstream error: {0}")]
    Upstream(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PluggyAccount {
    pub id: String,
    #[serde(rename = "type")]
    pub account_type: String,
    pub subtype: Option<String>,
    pub name: String,
    #[serde(rename = "currencyCode", default)]
    pub currency_code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Party {
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PaymentData {
    #[serde(default)]
    pub payer: Option<Party>,
    #[serde(default)]
    pub receiver: Option<Party>,
    #[serde(rename = "paymentMethod", default)]
    pub payment_method: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Merchant {
    pub name: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PluggyTransaction {
    pub id: String,
    #[serde(rename = "providerId", default)]
    pub provider_id: Option<String>,
    #[serde(default)]
    pub description: String,
    pub amount: f64,
    pub date: String,
    #[serde(rename = "currencyCode", default)]
    pub currency_code: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(rename = "accountId", default)]
    pub account_id: String,
    #[serde(rename = "operationType", default)]
    pub operation_type: Option<String>,
    #[serde(rename = "paymentData", default)]
    pub payment_data: Option<PaymentData>,
    #[serde(default)]
    pub merchant: Option<Merchant>,
}

/// Read-only view of a Pluggy item: accounts and transactions.
///
/// `HttpPluggyClient` is the production implementation; tests substitute a
/// fake. Implementations must not expose the configured credentials.
#[async_trait]
pub trait PluggyApi: Send + Sync {
    async fn accounts(&self, item_id: &str) -> Result<Vec<PluggyAccount>, PluggyError>;
    async fn transactions(
        &self,
        account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<Vec<PluggyTransaction>, PluggyError>;
}

#[derive(Deserialize)]
struct AuthResponse {
    #[serde(rename = "apiKey")]
    api_key: String,
}

#[derive(Deserialize)]
struct AccountsPage {
    #[serde(rename = "totalPages", default)]
    total_pages: f64,
    #[serde(default)]
    results: Vec<PluggyAccount>,
}

#[derive(Deserialize)]
struct TransactionsPage {
    #[serde(default)]
    results: Vec<PluggyTransaction>,
    #[serde(default)]
    next: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    #[serde(rename = "codeDescription", default)]
    code_description: Option<String>,
}

const API_KEY_TTL: Duration = Duration::from_secs(110 * 60);
const MAX_TRANSACTION_PAGES: usize = 1000;
const MAX_ACCOUNT_PAGES: usize = 100;

pub struct HttpPluggyClient {
    base_url: String,
    client_id: String,
    client_secret: String,
    http: reqwest::Client,
    api_key: Arc<Mutex<Option<(String, Instant)>>>,
}

impl HttpPluggyClient {
    pub fn new(
        base_url: String,
        client_id: String,
        client_secret: String,
    ) -> Result<Self, PluggyError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| PluggyError::Upstream(format!("building http client: {err}")))?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            client_id,
            client_secret,
            http,
            api_key: Arc::new(Mutex::new(None)),
        })
    }

    async fn api_key(&self) -> Result<String, PluggyError> {
        let mut cached = self.api_key.lock().await;
        if let Some((key, expires_at)) = cached.as_ref()
            && Instant::now() < *expires_at
        {
            return Ok(key.clone());
        }
        let response = self
            .http
            .post(format!("{}/auth", self.base_url))
            .json(&serde_json::json!({
                "clientId": self.client_id,
                "clientSecret": self.client_secret,
            }))
            .send()
            .await
            .map_err(|err| PluggyError::Upstream(format!("POST /auth failed: {err}")))?;
        let parsed: AuthResponse = decode(response, "POST /auth").await?;
        let expires_at = Instant::now() + API_KEY_TTL;
        *cached = Some((parsed.api_key.clone(), expires_at));
        Ok(parsed.api_key)
    }

    async fn get_json<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, PluggyError> {
        let url = reqwest::Url::parse(&format!("{}{}", self.base_url, path))
            .map_err(|err| PluggyError::Upstream(format!("invalid pluggy url: {err}")))?;
        self.get_json_url(url, &format!("GET {path}")).await
    }

    async fn get_json_query<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, PluggyError> {
        let mut url = reqwest::Url::parse(&format!("{}{}", self.base_url, path))
            .map_err(|err| PluggyError::Upstream(format!("invalid pluggy url: {err}")))?;
        url.query_pairs_mut().extend_pairs(query.iter().copied());
        self.get_json_url(url, &format!("GET {path}")).await
    }

    async fn get_json_url<T: serde::de::DeserializeOwned>(
        &self,
        url: reqwest::Url,
        operation: &str,
    ) -> Result<T, PluggyError> {
        let key = self.api_key().await?;
        let response = self.send_get(&url, operation, &key).await?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            // The cached key was rejected (revoked or expired ahead of its
            // local TTL): drop it, fetch a fresh one, and retry once. A
            // second 401 falls through to decode as a normal error.
            self.invalidate_api_key(&key).await;
            let key = self.api_key().await?;
            let response = self.send_get(&url, operation, &key).await?;
            return decode(response, operation).await;
        }
        decode(response, operation).await
    }

    async fn send_get(
        &self,
        url: &reqwest::Url,
        operation: &str,
        key: &str,
    ) -> Result<reqwest::Response, PluggyError> {
        self.http
            .get(url.clone())
            .header("X-API-KEY", key)
            .send()
            .await
            .map_err(|err| PluggyError::Upstream(format!("{operation} failed: {err}")))
    }

    async fn invalidate_api_key(&self, used_key: &str) {
        let mut cached = self.api_key.lock().await;
        // Only clear the entry if it is still the key that was rejected;
        // a concurrent request may already have refreshed it.
        if matches!(cached.as_ref(), Some((key, _)) if key == used_key) {
            *cached = None;
        }
    }
}

async fn decode<T: serde::de::DeserializeOwned>(
    response: reqwest::Response,
    operation: &str,
) -> Result<T, PluggyError> {
    let status = response.status();
    if !status.is_success() {
        let body = response.text().await.unwrap_or_default();
        let detail = serde_json::from_str::<ErrorBody>(&body)
            .ok()
            .and_then(|err| err.code_description)
            .map(|code| format!(" ({code})"))
            .unwrap_or_default();
        return Err(PluggyError::Upstream(format!(
            "{operation} failed with status {status}{detail}"
        )));
    }
    response
        .json::<T>()
        .await
        .map_err(|err| PluggyError::Upstream(format!("{operation} returned invalid JSON: {err}")))
}

#[async_trait]
impl PluggyApi for HttpPluggyClient {
    async fn accounts(&self, item_id: &str) -> Result<Vec<PluggyAccount>, PluggyError> {
        let mut accounts = Vec::new();
        let mut page = 1_usize;
        loop {
            let page_value = page.to_string();
            let current: AccountsPage = self
                .get_json_query(
                    "/accounts",
                    &[
                        ("itemId", item_id),
                        ("page", page_value.as_str()),
                        ("pageSize", "500"),
                    ],
                )
                .await?;
            let total_pages = current.total_pages.max(1.0) as usize;
            let is_empty = current.results.is_empty();
            accounts.extend(current.results);
            if is_empty || page >= total_pages {
                return Ok(accounts);
            }
            page += 1;
            if page > MAX_ACCOUNT_PAGES {
                return Err(PluggyError::Upstream(
                    "accounts pagination exceeded safety limit".to_string(),
                ));
            }
        }
    }

    async fn transactions(
        &self,
        account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<Vec<PluggyTransaction>, PluggyError> {
        let mut transactions = Vec::new();
        let mut path = String::new();
        let mut first = true;
        for _ in 0..MAX_TRANSACTION_PAGES {
            // First page: structured query (values encoded). Later pages:
            // Pluggy's opaque cursor appended verbatim.
            let current: TransactionsPage = if first {
                first = false;
                self.get_json_query(
                    "/v2/transactions",
                    &[
                        ("accountId", account_id),
                        ("dateFrom", date_from),
                        ("dateTo", date_to),
                    ],
                )
                .await?
            } else {
                self.get_json(&path).await?
            };
            transactions.extend(current.results);
            match current.next {
                None => return Ok(transactions),
                Some(next) => {
                    if !next.starts_with('?') {
                        return Err(PluggyError::Upstream(format!(
                            "unexpected pagination cursor from GET /v2/transactions: {next}"
                        )));
                    }
                    path = format!("/v2/transactions{next}");
                }
            }
        }
        Err(PluggyError::Upstream(
            "transactions pagination exceeded safety limit".to_string(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use axum::extract::{Query, State};
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::{get, post};
    use axum::{Json, Router};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct MockState {
        auth_calls: AtomicUsize,
    }

    async fn auth(
        State(state): State<Arc<MockState>>,
        Json(body): Json<serde_json::Value>,
    ) -> Json<serde_json::Value> {
        state.auth_calls.fetch_add(1, Ordering::SeqCst);
        assert_eq!(body["clientId"], "cid");
        assert_eq!(body["clientSecret"], "s3cr3t");
        Json(serde_json::json!({ "apiKey": "test-api-key" }))
    }

    fn require_key(headers: &HeaderMap) {
        assert_eq!(
            headers.get("x-api-key").and_then(|v| v.to_str().ok()),
            Some("test-api-key")
        );
    }

    async fn accounts(
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_key(&headers);
        assert_eq!(query["itemId"], "item-1");
        Json(serde_json::json!({
            "page": 1,
            "total": 1,
            "totalPages": 1,
            "results": [{
                "id": "acc-1",
                "type": "BANK",
                "subtype": "CHECKING_ACCOUNT",
                "name": "Conta Mercado Pago",
                "currencyCode": "BRL"
            }]
        }))
    }

    async fn transactions(
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_key(&headers);
        assert_eq!(query["accountId"], "acc-1");
        if query.contains_key("after") {
            Json(serde_json::json!({
                "results": [{
                    "id": "tx-2",
                    "providerId": "prov-2",
                    "description": "second page",
                    "amount": -5.0,
                    "date": "2026-01-11T15:00:00.000Z",
                    "currencyCode": "BRL",
                    "status": "POSTED",
                    "accountId": "acc-1",
                    "paymentData": { "payer": null, "receiver": { "name": "Padaria" }, "paymentMethod": "PIX" }
                }],
                "next": null
            }))
        } else {
            assert_eq!(query["dateFrom"], "2026-01-01");
            assert_eq!(query["dateTo"], "2026-01-31");
            Json(serde_json::json!({
                "results": [{
                    "id": "tx-1",
                    "providerId": "prov-1",
                    "description": "first page",
                    "amount": 100.0,
                    "date": "2026-01-10T15:00:00.000Z",
                    "currencyCode": "BRL",
                    "status": "POSTED",
                    "accountId": "acc-1",
                    "paymentData": { "payer": { "name": "João Silva" }, "receiver": null, "paymentMethod": "PIX" }
                }],
                "next": "?accountId=acc-1&after=cursor-1"
            }))
        }
    }

    #[tokio::test]
    async fn client_authenticates_caches_key_and_follows_cursor() {
        let state = Arc::new(MockState {
            auth_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth))
            .route("/accounts", get(accounts))
            .route("/v2/transactions", get(transactions))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let accounts = client.accounts("item-1").await.unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].account_type, "BANK");
        assert_eq!(accounts[0].currency_code.as_deref(), Some("BRL"));

        let txs = client
            .transactions("acc-1", "2026-01-01", "2026-01-31")
            .await
            .unwrap();
        assert_eq!(txs.len(), 2);
        assert_eq!(txs[0].provider_id.as_deref(), Some("prov-1"));
        assert_eq!(
            txs[1]
                .payment_data
                .as_ref()
                .unwrap()
                .receiver
                .as_ref()
                .unwrap()
                .name
                .as_deref(),
            Some("Padaria")
        );
        // One /auth call served both requests (2h key cached with margin).
        assert_eq!(state.auth_calls.load(Ordering::SeqCst), 1);
    }

    async fn transactions_error(
        headers: HeaderMap,
    ) -> (StatusCode, Json<serde_json::Value>) {
        require_key(&headers);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({
                "codeDescription": "connector unavailable",
                "detail": "do-not-leak"
            })),
        )
    }

    #[tokio::test]
    async fn client_surfaces_status_and_code_description_without_body() {
        let state = Arc::new(MockState {
            auth_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth))
            .route("/v2/transactions", get(transactions_error))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let err = client
            .transactions("acc-1", "2026-01-01", "2026-01-31")
            .await
            .expect_err("500 from Pluggy must surface as an error");
        let message = err.to_string();
        assert!(message.contains("500"), "{message}");
        assert!(message.contains("connector unavailable"), "{message}");
        assert!(!message.contains("do-not-leak"), "{message}");
    }

    struct RotatingState {
        auth_calls: AtomicUsize,
    }

    async fn auth_rotating(
        State(state): State<Arc<RotatingState>>,
        Json(body): Json<serde_json::Value>,
    ) -> Json<serde_json::Value> {
        assert_eq!(body["clientId"], "cid");
        assert_eq!(body["clientSecret"], "s3cr3t");
        let n = state.auth_calls.fetch_add(1, Ordering::SeqCst) + 1;
        Json(serde_json::json!({ "apiKey": format!("key-{n}") }))
    }

    async fn transactions_reject_first_key(
        headers: HeaderMap,
    ) -> (StatusCode, Json<serde_json::Value>) {
        let key = headers.get("x-api-key").and_then(|v| v.to_str().ok());
        match key {
            Some("key-1") => (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "codeDescription": "api key expired" })),
            ),
            Some("key-2") => (
                StatusCode::OK,
                Json(serde_json::json!({
                    "results": [{
                        "id": "tx-1",
                        "amount": -5.0,
                        "date": "2026-01-10T15:00:00.000Z",
                        "status": "POSTED",
                        "accountId": "acc-1"
                    }],
                    "next": null
                })),
            ),
            other => panic!("unexpected api key: {other:?}"),
        }
    }

    #[tokio::test]
    async fn expired_key_is_refreshed_and_request_retried_once() {
        let state = Arc::new(RotatingState {
            auth_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth_rotating))
            .route("/v2/transactions", get(transactions_reject_first_key))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let txs = client
            .transactions("acc-1", "2026-01-01", "2026-01-31")
            .await
            .expect("401 with the cached key must refresh and retry");
        assert_eq!(txs.len(), 1);
        assert_eq!(state.auth_calls.load(Ordering::SeqCst), 2);
    }

    async fn transactions_always_401() -> (StatusCode, Json<serde_json::Value>) {
        (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "codeDescription": "api key expired" })),
        )
    }

    #[tokio::test]
    async fn persistent_401_is_not_retried_forever() {
        let state = Arc::new(RotatingState {
            auth_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth_rotating))
            .route("/accounts", get(transactions_always_401))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let err = client
            .accounts("item-1")
            .await
            .expect_err("persistent 401 must surface as an error");
        let message = err.to_string();
        assert!(message.contains("401"), "{message}");
        // Initial key plus exactly one refresh: the retry is bounded.
        assert_eq!(state.auth_calls.load(Ordering::SeqCst), 2);
    }

    async fn transactions_query_encoding(
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_key(&headers);
        assert_eq!(query["accountId"], "acc&1");
        assert_eq!(query["dateFrom"], "2026-01-01");
        Json(serde_json::json!({ "results": [], "next": null }))
    }

    #[tokio::test]
    async fn transactions_query_values_are_url_encoded() {
        let state = Arc::new(MockState {
            auth_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth))
            .route("/v2/transactions", get(transactions_query_encoding))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let txs = client
            .transactions("acc&1", "2026-01-01", "2026-01-31")
            .await
            .expect("query values must be encoded, not interpolated");
        assert!(txs.is_empty());
    }

    struct PagedState {
        account_calls: AtomicUsize,
    }

    async fn auth_paged(
        _state: State<Arc<PagedState>>,
        Json(body): Json<serde_json::Value>,
    ) -> Json<serde_json::Value> {
        assert_eq!(body["clientId"], "cid");
        assert_eq!(body["clientSecret"], "s3cr3t");
        Json(serde_json::json!({ "apiKey": "test-api-key" }))
    }

    fn account_json(id: &str) -> serde_json::Value {
        serde_json::json!({
            "id": id,
            "type": "BANK",
            "subtype": "CHECKING_ACCOUNT",
            "name": format!("Conta {id}"),
            "currencyCode": "BRL"
        })
    }

    fn require_paged(
        headers: &HeaderMap,
        query: &HashMap<String, String>,
    ) {
        require_key(headers);
        assert_eq!(query["itemId"], "item-1");
        assert_eq!(query["pageSize"], "500");
    }

    async fn accounts_paged(
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_paged(&headers, &query);
        let (id, page) = match query["page"].as_str() {
            "1" => ("acc-1", 1),
            "2" => ("acc-2", 2),
            "3" => ("acc-3", 3),
            other => panic!("unexpected page {other}"),
        };
        Json(serde_json::json!({
            "page": page,
            "total": 3,
            "totalPages": 3,
            "results": [account_json(id)]
        }))
    }

    async fn accounts_empty_midpage(
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_paged(&headers, &query);
        match query["page"].as_str() {
            "1" => Json(serde_json::json!({
                "page": 1, "total": 3, "totalPages": 3,
                "results": [account_json("acc-1")]
            })),
            "2" => Json(serde_json::json!({
                "page": 2, "total": 3, "totalPages": 3, "results": []
            })),
            other => panic!("unexpected page {other}"),
        }
    }

    async fn accounts_never_ending(
        State(state): State<Arc<PagedState>>,
        headers: HeaderMap,
        Query(query): Query<HashMap<String, String>>,
    ) -> Json<serde_json::Value> {
        require_paged(&headers, &query);
        state.account_calls.fetch_add(1, Ordering::SeqCst);
        Json(serde_json::json!({
            "page": 1, "total": 1000, "totalPages": 1000,
            "results": [account_json("acc-1")]
        }))
    }

    #[tokio::test]
    async fn accounts_paginates_until_last_page() {
        let state = Arc::new(PagedState {
            account_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth_paged))
            .route("/accounts", get(accounts_paged))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let accounts = client.accounts("item-1").await.unwrap();
        let ids: Vec<&str> = accounts.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["acc-1", "acc-2", "acc-3"]);
    }

    #[tokio::test]
    async fn accounts_stops_on_empty_page() {
        let state = Arc::new(PagedState {
            account_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth_paged))
            .route("/accounts", get(accounts_empty_midpage))
            .with_state(state);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let accounts = client.accounts("item-1").await.unwrap();
        assert_eq!(accounts.len(), 1);
        assert_eq!(accounts[0].id, "acc-1");
    }

    #[tokio::test]
    async fn accounts_pagination_limit_errors() {
        let state = Arc::new(PagedState {
            account_calls: AtomicUsize::new(0),
        });
        let app = Router::new()
            .route("/auth", post(auth_paged))
            .route("/accounts", get(accounts_never_ending))
            .with_state(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = HttpPluggyClient::new(
            format!("http://{addr}"),
            "cid".to_string(),
            "s3cr3t".to_string(),
        )
        .unwrap();

        let err = client
            .accounts("item-1")
            .await
            .expect_err("never-ending pagination must hit the safety limit");
        assert!(
            err.to_string().contains("pagination exceeded safety limit"),
            "{err}"
        );
        assert_eq!(state.account_calls.load(Ordering::SeqCst), 100);
    }
}
