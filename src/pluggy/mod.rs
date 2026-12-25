use async_trait::async_trait;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
pub enum PluggyError {
    #[error("pluggy upstream error: {0}")]
    Upstream(String),
    #[error("pluggy rejected the credentials")]
    CredentialsRejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PluggyAccount {
    pub id: String,
    #[serde(rename = "type")]
    pub account_type: String,
    pub subtype: Option<String>,
    pub name: String,
    #[serde(rename = "currencyCode", default)]
    pub currency_code: Option<String>,
    /// Current balance as reported by the provider (BRL major units).
    /// Only meaningful for `BANK` accounts; sync uses it solely to
    /// report the implied opening balance, never to post on its own.
    #[serde(rename = "balance", default)]
    pub balance: Option<f64>,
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

/// Pluggy credentials supplied by the client per request.
///
/// The server never stores these: they arrive in the request body, are used
/// for the upstream calls of that request only, and must never be logged or
/// echoed back.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluggyCredentials {
    pub client_id: String,
    pub client_secret: String,
    pub item_id: String,
}

impl std::fmt::Debug for PluggyCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluggyCredentials")
            .field("client_id", &self.client_id)
            .field("client_secret", &"[redacted]")
            .field("item_id", &self.item_id)
            .finish()
    }
}

impl PluggyCredentials {
    /// Trims every field and rejects empty ones.
    pub fn validated(&self) -> Result<Self, String> {
        let trimmed = |name: &str, value: &str| -> Result<String, String> {
            let value = value.trim();
            if value.is_empty() {
                Err(format!("pluggy {name} must not be empty"))
            } else {
                Ok(value.to_string())
            }
        };
        Ok(Self {
            client_id: trimmed("client_id", &self.client_id)?,
            client_secret: trimmed("client_secret", &self.client_secret)?,
            item_id: trimmed("item_id", &self.item_id)?,
        })
    }
}

/// Read-only view of a Pluggy item: accounts and transactions.
///
/// `HttpPluggyClient` is the production implementation; tests substitute a
/// fake. Implementations must not expose the configured credentials.
#[async_trait]
pub trait PluggyApi: Send + Sync {
    async fn accounts(
        &self,
        credentials: &PluggyCredentials,
    ) -> Result<Vec<PluggyAccount>, PluggyError>;
    async fn transactions(
        &self,
        credentials: &PluggyCredentials,
        account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<Vec<PluggyTransaction>, PluggyError>;
}

mod client;

pub use client::HttpPluggyClient;

#[cfg(test)]
mod tests;
