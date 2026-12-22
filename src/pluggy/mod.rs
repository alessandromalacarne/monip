use async_trait::async_trait;
use serde::{Deserialize, Serialize};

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

mod client;

pub use client::HttpPluggyClient;

#[cfg(test)]
mod tests;
