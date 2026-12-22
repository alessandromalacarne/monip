use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::account::{Account, AccountKind, AccountStore};
use crate::api::ApiJson;
use crate::error::{AppError, StoreError};
use crate::pluggy::{PluggyAccount, PluggyApi, PluggyError, PluggyTransaction};
use crate::transaction::{NewLeg, NewTransaction, TransactionStore};
use crate::validation::validate_date;

const SOURCE: &str = "pluggy";
const DEFAULT_WINDOW_DAYS: i64 = 90;

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("{0}")]
    Invalid(String),
    #[error("{0}")]
    Upstream(String),
    #[error("{0}")]
    Store(#[from] StoreError),
}

impl From<PluggyError> for SyncError {
    fn from(value: PluggyError) -> Self {
        Self::Upstream(value.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub created: usize,
    pub duplicates: usize,
    pub skipped_pending: usize,
    pub skipped_no_counterparty: usize,
    pub skipped_unsupported: usize,
    pub skipped_name_collision: usize,
    pub name_collisions: Vec<NameCollision>,
}

/// A counterparty name that is already used by a non-external account.
/// Such rows are skipped (and counted in `skipped_name_collision`) so
/// the sync can report exactly which existing account blocked them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameCollision {
    pub name: String,
    pub account_id: i64,
    pub kind: String,
}

enum ExternalLookup {
    External(i64),
    Collision(NameCollision),
}

/// Synchronizes transactions from one Pluggy item into the ledger.
///
/// The Pluggy account is chosen per call and mapped to a Monip wallet by the
/// caller (`wallet_account_id`); there is no persisted account mapping yet.
pub struct PluggySync {
    client: Arc<dyn PluggyApi>,
    item_id: String,
    accounts: Arc<dyn AccountStore>,
    transactions: Arc<dyn TransactionStore>,
}

impl PluggySync {
    pub fn new(
        client: Arc<dyn PluggyApi>,
        item_id: String,
        accounts: Arc<dyn AccountStore>,
        transactions: Arc<dyn TransactionStore>,
    ) -> Self {
        Self {
            client,
            item_id,
            accounts,
            transactions,
        }
    }

    pub async fn list_accounts(&self) -> Result<Vec<PluggyAccount>, SyncError> {
        Ok(self.client.accounts(&self.item_id).await?)
    }

    pub async fn sync(
        &self,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<SyncReport, SyncError> {
        let wallet = self
            .accounts
            .get_account(wallet_account_id)
            .await?
            .ok_or_else(|| {
                SyncError::Invalid(format!("wallet account {wallet_account_id} not found"))
            })?;
        if wallet.kind != AccountKind::Wallet {
            return Err(SyncError::Invalid(format!(
                "account {wallet_account_id} is not a wallet account"
            )));
        }

        let pluggy_account = self
            .client
            .accounts(&self.item_id)
            .await?
            .into_iter()
            .find(|account| account.id == pluggy_account_id)
            .ok_or_else(|| {
                SyncError::Invalid(format!("pluggy account {pluggy_account_id} not found"))
            })?;
        if pluggy_account.account_type != "BANK" {
            return Err(SyncError::Invalid(format!(
                "pluggy account {pluggy_account_id} is not a bank account; credit accounts are not imported"
            )));
        }
        if pluggy_account.currency_code.as_deref() != Some("BRL") {
            return Err(SyncError::Invalid(format!(
                "pluggy account {pluggy_account_id} currency {} is not supported",
                pluggy_account.currency_code.as_deref().unwrap_or("<missing>")
            )));
        }

        let fetched = self
            .client
            .transactions(pluggy_account_id, date_from, date_to)
            .await?;

        let mut report = SyncReport::default();
        for tx in &fetched {
            match tx.status.as_deref() {
                Some("POSTED") => {}
                Some("PENDING") => {
                    report.skipped_pending += 1;
                    continue;
                }
                // Missing or unknown statuses cannot be classified as
                // pending: they will not necessarily post later.
                _ => {
                    report.skipped_unsupported += 1;
                    continue;
                }
            }
            let Some(amount_cents) = supported_amount_cents(tx) else {
                report.skipped_unsupported += 1;
                continue;
            };
            let Some(date) = pluggy_date(&tx.date) else {
                report.skipped_unsupported += 1;
                continue;
            };
            let Some(counterparty) = counterparty_name(tx) else {
                report.skipped_no_counterparty += 1;
                continue;
            };

            let external_account_id = match self.find_or_create_external(&counterparty).await? {
                ExternalLookup::External(id) => id,
                ExternalLookup::Collision(collision) => {
                    report.skipped_name_collision += 1;
                    if !report
                        .name_collisions
                        .iter()
                        .any(|existing| existing.account_id == collision.account_id)
                    {
                        report.name_collisions.push(collision);
                    }
                    continue;
                }
            };
            let external_id = external_id(tx);
            let new = NewTransaction {
                date,
                description: description_for(tx, &counterparty),
                category_id: None,
                legs: vec![
                    NewLeg {
                        account_id: wallet_account_id,
                        amount_cents,
                    },
                    NewLeg {
                        account_id: external_account_id,
                        amount_cents: -amount_cents,
                    },
                ],
            };
            match self
                .transactions
                .create_imported_transaction(SOURCE, &external_id, new)
                .await?
            {
                Some(_) => report.created += 1,
                None => report.duplicates += 1,
            }
        }
        Ok(report)
    }

    async fn find_or_create_external(&self, name: &str) -> Result<ExternalLookup, SyncError> {
        if let Some(account) = self.find_by_name(name).await? {
            return Ok(lookup_for(account));
        }
        match self
            .accounts
            .create_account(name, AccountKind::External)
            .await
        {
            Ok(account) => Ok(ExternalLookup::External(account.id)),
            // Lost a race with a concurrent writer creating the same name:
            // reuse it if it is external, otherwise report the collision.
            Err(StoreError::Conflict(_)) => match self.find_by_name(name).await? {
                Some(account) => Ok(lookup_for(account)),
                None => Err(StoreError::Conflict(format!(
                    "account name {name} already exists"
                ))
                .into()),
            },
            Err(err) => Err(err.into()),
        }
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Account>, SyncError> {
        let accounts = self.accounts.list_accounts().await?;
        Ok(accounts.into_iter().find(|account| account.name == name))
    }
}

fn lookup_for(account: Account) -> ExternalLookup {
    if account.kind == AccountKind::External {
        ExternalLookup::External(account.id)
    } else {
        ExternalLookup::Collision(NameCollision {
            name: account.name.clone(),
            account_id: account.id,
            kind: account.kind.as_str().to_string(),
        })
    }
}

pub fn router(sync: Option<Arc<PluggySync>>) -> Router {
    Router::new()
        .route("/pluggy/accounts", get(list_accounts))
        .route("/pluggy/sync", post(sync_transactions))
        .with_state(sync)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncPayload {
    wallet_account_id: i64,
    pluggy_account_id: String,
    #[serde(default)]
    date_from: Option<String>,
    #[serde(default)]
    date_to: Option<String>,
}

async fn list_accounts(
    State(sync): State<Option<Arc<PluggySync>>>,
) -> Result<Json<Vec<PluggyAccount>>, AppError> {
    let sync = configured(sync)?;
    Ok(Json(sync.list_accounts().await.map_err(map_sync_error)?))
}

async fn sync_transactions(
    State(sync): State<Option<Arc<PluggySync>>>,
    ApiJson(payload): ApiJson<SyncPayload>,
) -> Result<Json<SyncReport>, AppError> {
    let sync = configured(sync)?;
    let pluggy_account_id = payload.pluggy_account_id.trim().to_string();
    if pluggy_account_id.is_empty() {
        return Err(AppError::validation("pluggy_account_id must not be empty"));
    }

    let date_to = match &payload.date_to {
        Some(value) => validate_date(value).map_err(AppError::validation)?,
        None => today_in_brazil(),
    };
    let date_from = match &payload.date_from {
        Some(value) => validate_date(value).map_err(AppError::validation)?,
        None => {
            let to = NaiveDate::parse_from_str(&date_to, "%Y-%m-%d")
                .map_err(|_| AppError::validation("invalid date_to"))?;
            // Inclusive window [date_from, date_to] spans exactly
            // DEFAULT_WINDOW_DAYS calendar days.
            (to - Duration::days(DEFAULT_WINDOW_DAYS - 1))
                .format("%Y-%m-%d")
                .to_string()
        }
    };
    if date_from > date_to {
        return Err(AppError::validation(
            "date_from must be on or before date_to",
        ));
    }

    let report = sync
        .sync(
            payload.wallet_account_id,
            &pluggy_account_id,
            &date_from,
            &date_to,
        )
        .await
        .map_err(map_sync_error)?;
    Ok(Json(report))
}

fn configured(sync: Option<Arc<PluggySync>>) -> Result<Arc<PluggySync>, AppError> {
    sync.ok_or_else(|| AppError::validation("pluggy is not configured"))
}

fn map_sync_error(err: SyncError) -> AppError {
    match err {
        SyncError::Invalid(message) => AppError::validation(message),
        SyncError::Upstream(message) => {
            AppError::internal(format!("pluggy sync failed: {message}"))
        }
        SyncError::Store(err) => AppError::from(err),
    }
}

fn clean_text(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn amount_to_cents(amount: f64) -> Option<i64> {
    if !amount.is_finite() {
        return None;
    }
    let scaled = amount * 100.0;
    let rounded = scaled.round();
    if (scaled - rounded).abs() > 0.01 {
        return None;
    }
    i64::try_from(rounded as i128).ok()
}

fn supported_amount_cents(tx: &PluggyTransaction) -> Option<i64> {
    if tx.currency_code.as_deref() != Some("BRL") {
        return None;
    }
    amount_to_cents(tx.amount).filter(|cents| *cents != 0)
}

/// Pluggy dates are ISO-8601 UTC; the ledger date is the Brazilian (GMT-3)
/// calendar date, per Pluggy's own guidance. Brazil has no DST since 2019,
/// so a fixed -03:00 offset is the calendar rule this ledger already uses.
fn brazil_offset() -> Option<FixedOffset> {
    FixedOffset::east_opt(-3 * 60 * 60)
}

fn today_in_brazil() -> String {
    let now = chrono::Utc::now();
    match brazil_offset() {
        Some(offset) => now.with_timezone(&offset).date_naive(),
        None => now.date_naive(),
    }
    .format("%Y-%m-%d")
    .to_string()
}

fn pluggy_date(value: &str) -> Option<String> {
    if let Ok(parsed) = DateTime::parse_from_rfc3339(value) {
        let offset = brazil_offset()?;
        return Some(parsed.with_timezone(&offset).format("%Y-%m-%d").to_string());
    }
    let prefix = value.get(..10)?;
    validate_date(prefix).ok()
}

fn counterparty_name(tx: &PluggyTransaction) -> Option<String> {
    let raw = if tx.amount >= 0.0 {
        tx.payment_data
            .as_ref()
            .and_then(|data| data.payer.as_ref())
            .and_then(|payer| payer.name.as_deref())
    } else {
        tx.merchant
            .as_ref()
            .and_then(|merchant| merchant.name.as_deref())
            .or_else(|| {
                tx.payment_data
                    .as_ref()
                    .and_then(|data| data.receiver.as_ref())
                    .and_then(|receiver| receiver.name.as_deref())
            })
    }?;
    let cleaned = clean_text(raw);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn description_for(tx: &PluggyTransaction, counterparty: &str) -> String {
    let description = clean_text(&tx.description);
    if !description.is_empty() {
        return description;
    }
    let method = tx
        .payment_data
        .as_ref()
        .and_then(|data| data.payment_method.as_deref())
        .or(tx.operation_type.as_deref())
        .map(clean_text)
        .filter(|method| !method.is_empty());
    match method {
        Some(method) => format!("{method} - {counterparty}"),
        None => counterparty.to_string(),
    }
}

/// Open Finance exposes the institution's own id (`providerId`), which stays
/// stable across reconnects; direct connections fall back to Pluggy's id.
fn external_id(tx: &PluggyTransaction) -> String {
    tx.provider_id
        .as_deref()
        .map(clean_text)
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| tx.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pluggy::PaymentData;

    fn sample(amount: f64) -> PluggyTransaction {
        PluggyTransaction {
            id: "tx-1".to_string(),
            amount,
            ..Default::default()
        }
    }

    #[test]
    fn amount_to_cents_converts_exact_brl_amounts() {
        assert_eq!(amount_to_cents(100.00), Some(10000));
        assert_eq!(amount_to_cents(-25.90), Some(-2590));
        assert_eq!(amount_to_cents(212.45), Some(21245));
        assert_eq!(amount_to_cents(0.01), Some(1));
        assert_eq!(amount_to_cents(10.005), None);
        assert_eq!(amount_to_cents(f64::NAN), None);
    }

    #[test]
    fn pluggy_date_uses_brazilian_calendar_date() {
        assert_eq!(
            pluggy_date("2026-01-10T15:00:00.000Z"),
            Some("2026-01-10".to_string())
        );
        assert_eq!(
            pluggy_date("2026-01-10T01:00:00.000Z"),
            Some("2026-01-09".to_string())
        );
        assert_eq!(pluggy_date("2026-01-10"), Some("2026-01-10".to_string()));
        assert_eq!(pluggy_date("not-a-date"), None);
    }

    #[test]
    fn counterparty_comes_from_payer_for_credits_and_receiver_for_debits() {
        let mut credit = sample(50.0);
        credit.payment_data = Some(PaymentData {
            payer: Some(crate::pluggy::Party {
                name: Some("  Ana   Souza ".to_string()),
            }),
            receiver: Some(crate::pluggy::Party {
                name: Some("Wrong Side".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(counterparty_name(&credit), Some("Ana Souza".to_string()));

        let mut debit = sample(-20.0);
        debit.payment_data = Some(PaymentData {
            payer: Some(crate::pluggy::Party {
                name: Some("Wrong Side".to_string()),
            }),
            receiver: Some(crate::pluggy::Party {
                name: Some("Padaria".to_string()),
            }),
            payment_method: None,
        });
        assert_eq!(counterparty_name(&debit), Some("Padaria".to_string()));
        assert_eq!(counterparty_name(&sample(-20.0)), None);
    }

    #[test]
    fn description_falls_back_to_method_and_counterparty() {
        let mut tx = sample(-20.0);
        tx.payment_data = Some(PaymentData {
            payer: None,
            receiver: None,
            payment_method: Some("PIX".to_string()),
        });
        assert_eq!(description_for(&tx, "Padaria"), "PIX - Padaria");

        tx.description = "  Compra   mercado  ".to_string();
        assert_eq!(description_for(&tx, "Padaria"), "Compra mercado");
    }

    #[test]
    fn external_id_prefers_provider_id() {
        let mut tx = sample(10.0);
        assert_eq!(external_id(&tx), "tx-1");
        tx.provider_id = Some("prov-9".to_string());
        assert_eq!(external_id(&tx), "prov-9");
    }
}
