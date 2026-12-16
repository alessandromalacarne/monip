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
        let key = self.api_key().await?;
        let url = format!("{}{}", self.base_url, path);
        let response = self
            .http
            .get(&url)
            .header("X-API-KEY", key)
            .send()
            .await
            .map_err(|err| PluggyError::Upstream(format!("GET {path} failed: {err}")))?;
        decode(response, &format!("GET {path}")).await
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
            let path = format!("/accounts?itemId={item_id}&page={page}&pageSize=500");
            let current: AccountsPage = self.get_json(&path).await?;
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
        let mut path = format!(
            "/v2/transactions?accountId={account_id}&dateFrom={date_from}&dateTo={date_to}"
        );
        for _ in 0..MAX_TRANSACTION_PAGES {
            let current: TransactionsPage = self.get_json(&path).await?;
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

