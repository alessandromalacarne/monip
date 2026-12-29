use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::{PluggyAccount, PluggyApi, PluggyCredentials, PluggyError, PluggyTransaction};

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

struct CachedApiKey {
    credentials_hash: u64,
    api_key: String,
    expires_at: Instant,
}

pub struct HttpPluggyClient {
    base_url: String,
    http: reqwest::Client,
    // Single-entry cache: a different client's credentials evict the entry.
    // Only a hash of the client id and secret is kept, never the secret itself.
    api_key: Arc<Mutex<Option<CachedApiKey>>>,
}

impl HttpPluggyClient {
    pub fn new(base_url: String) -> Result<Self, PluggyError> {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|err| PluggyError::Upstream(format!("building http client: {err}")))?;
        Ok(Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            http,
            api_key: Arc::new(Mutex::new(None)),
        })
    }

    async fn api_key(&self, credentials: &PluggyCredentials) -> Result<String, PluggyError> {
        let credentials_hash = credentials_hash(credentials);
        let mut cached = self.api_key.lock().await;
        if let Some(entry) = cached.as_ref()
            && entry.credentials_hash == credentials_hash
            && Instant::now() < entry.expires_at
        {
            return Ok(entry.api_key.clone());
        }
        let response = self
            .http
            .post(format!("{}/auth", self.base_url))
            .json(&serde_json::json!({
                "clientId": credentials.client_id,
                "clientSecret": credentials.client_secret,
            }))
            .send()
            .await
            .map_err(|err| PluggyError::Upstream(format!("POST /auth failed: {err}")))?;
        if matches!(response.status().as_u16(), 401 | 403) {
            return Err(PluggyError::CredentialsRejected);
        }
        let parsed: AuthResponse = decode(response, "POST /auth").await?;
        let expires_at = Instant::now() + API_KEY_TTL;
        *cached = Some(CachedApiKey {
            credentials_hash,
            api_key: parsed.api_key.clone(),
            expires_at,
        });
        Ok(parsed.api_key)
    }

    fn page_url(&self, path: &str, query: &[(&str, &str)]) -> Result<reqwest::Url, PluggyError> {
        let mut url = reqwest::Url::parse(&format!("{}{}", self.base_url, path))
            .map_err(|err| PluggyError::Upstream(format!("invalid pluggy url: {err}")))?;
        url.query_pairs_mut().extend_pairs(query.iter().copied());
        Ok(url)
    }

    async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        credentials: &PluggyCredentials,
        path: &str,
    ) -> Result<T, PluggyError> {
        let url = self.page_url(path, &[])?;
        self.get_json_url(credentials, url, &format!("GET {path}"))
            .await
    }

    async fn get_json_query<T: serde::de::DeserializeOwned>(
        &self,
        credentials: &PluggyCredentials,
        path: &str,
        query: &[(&str, &str)],
    ) -> Result<T, PluggyError> {
        let url = self.page_url(path, query)?;
        self.get_json_url(credentials, url, &format!("GET {path}"))
            .await
    }

    async fn get_json_url<T: serde::de::DeserializeOwned>(
        &self,
        credentials: &PluggyCredentials,
        url: reqwest::Url,
        operation: &str,
    ) -> Result<T, PluggyError> {
        let key = self.api_key(credentials).await?;
        let response = self.send_get(&url, operation, &key).await?;
        if response.status() == reqwest::StatusCode::UNAUTHORIZED {
            // The cached key was rejected (revoked or expired ahead of its
            // local TTL): drop it, fetch a fresh one, and retry once. A
            // second 401 falls through to decode as a normal error.
            self.invalidate_api_key(&key).await;
            let key = self.api_key(credentials).await?;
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
        if matches!(cached.as_ref(), Some(entry) if entry.api_key == used_key) {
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

fn credentials_hash(credentials: &PluggyCredentials) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    credentials.client_id.hash(&mut hasher);
    credentials.client_secret.hash(&mut hasher);
    hasher.finish()
}

#[async_trait]
impl PluggyApi for HttpPluggyClient {
    async fn accounts(
        &self,
        credentials: &PluggyCredentials,
    ) -> Result<Vec<PluggyAccount>, PluggyError> {
        let mut accounts = Vec::new();
        let mut page = 1_usize;
        loop {
            let page_value = page.to_string();
            let current: AccountsPage = self
                .get_json_query(
                    credentials,
                    "/accounts",
                    &[
                        ("itemId", &credentials.item_id),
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
        credentials: &PluggyCredentials,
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
                    credentials,
                    "/v2/transactions",
                    &[
                        ("accountId", account_id),
                        ("dateFrom", date_from),
                        ("dateTo", date_to),
                    ],
                )
                .await?
            } else {
                self.get_json(credentials, &path).await?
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
