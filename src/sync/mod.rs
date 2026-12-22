use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::account::{Account, AccountKind, AccountStore};
use crate::error::StoreError;
use crate::pluggy::{PluggyAccount, PluggyApi, PluggyCredentials, PluggyError, PluggyTransaction};
use crate::transaction::{NewLeg, NewTransaction, TransactionStore};

mod http;
mod mapping;

pub use http::router;

use mapping::{
    counterparty_name, description_for, external_id, pluggy_date, supported_amount_cents,
};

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
        match &value {
            // The caller's own credentials were rejected: their fix, not a 500.
            PluggyError::CredentialsRejected => Self::Invalid(value.to_string()),
            PluggyError::Upstream(_) => Self::Upstream(value.to_string()),
        }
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

/// Synchronizes transactions from a Pluggy item into the ledger.
///
/// Credentials and the Pluggy account are chosen per call: the item comes
/// from the caller's `PluggyCredentials`, and the account is mapped to a
/// Monip wallet by the caller (`wallet_account_id`); there is no persisted
/// account mapping yet.
pub struct PluggySync {
    client: Arc<dyn PluggyApi>,
    accounts: Arc<dyn AccountStore>,
    transactions: Arc<dyn TransactionStore>,
}

impl PluggySync {
    pub fn new(
        client: Arc<dyn PluggyApi>,
        accounts: Arc<dyn AccountStore>,
        transactions: Arc<dyn TransactionStore>,
    ) -> Self {
        Self {
            client,
            accounts,
            transactions,
        }
    }

    pub async fn list_accounts(
        &self,
        credentials: &PluggyCredentials,
    ) -> Result<Vec<PluggyAccount>, SyncError> {
        Ok(self.client.accounts(credentials).await?)
    }

    pub async fn sync(
        &self,
        credentials: &PluggyCredentials,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        date_from: &str,
        date_to: &str,
    ) -> Result<SyncReport, SyncError> {
        self.wallet_account(wallet_account_id).await?;
        self.pluggy_bank_account(credentials, pluggy_account_id)
            .await?;

        let fetched = self
            .client
            .transactions(credentials, pluggy_account_id, date_from, date_to)
            .await?;

        let mut report = SyncReport::default();
        for tx in &fetched {
            self.import_one(&mut report, wallet_account_id, tx).await?;
        }
        Ok(report)
    }

    async fn wallet_account(&self, wallet_account_id: i64) -> Result<Account, SyncError> {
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
        Ok(wallet)
    }

    async fn pluggy_bank_account(
        &self,
        credentials: &PluggyCredentials,
        pluggy_account_id: &str,
    ) -> Result<PluggyAccount, SyncError> {
        let pluggy_account = self
            .client
            .accounts(credentials)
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
                pluggy_account
                    .currency_code
                    .as_deref()
                    .unwrap_or("<missing>")
            )));
        }
        Ok(pluggy_account)
    }

    async fn import_one(
        &self,
        report: &mut SyncReport,
        wallet_account_id: i64,
        tx: &PluggyTransaction,
    ) -> Result<(), SyncError> {
        match tx.status.as_deref() {
            Some("POSTED") => {}
            Some("PENDING") => {
                report.skipped_pending += 1;
                return Ok(());
            }
            // Missing or unknown statuses cannot be classified as
            // pending: they will not necessarily post later.
            _ => {
                report.skipped_unsupported += 1;
                return Ok(());
            }
        }
        let Some(amount_cents) = supported_amount_cents(tx) else {
            report.skipped_unsupported += 1;
            return Ok(());
        };
        let Some(date) = pluggy_date(&tx.date) else {
            report.skipped_unsupported += 1;
            return Ok(());
        };
        let Some(counterparty) = counterparty_name(tx) else {
            report.skipped_no_counterparty += 1;
            return Ok(());
        };

        let external_account_id = match self.find_or_create_external(&counterparty).await? {
            ExternalLookup::External(id) => id,
            ExternalLookup::Collision(collision) => {
                record_collision(report, collision);
                return Ok(());
            }
        };
        let new = new_imported_transaction(
            wallet_account_id,
            external_account_id,
            date,
            amount_cents,
            tx,
            &counterparty,
        );
        match self
            .transactions
            .create_imported_transaction(SOURCE, &external_id(tx), new)
            .await?
        {
            Some(_) => report.created += 1,
            None => report.duplicates += 1,
        }
        Ok(())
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
                None => {
                    Err(StoreError::Conflict(format!("account name {name} already exists")).into())
                }
            },
            Err(err) => Err(err.into()),
        }
    }

    async fn find_by_name(&self, name: &str) -> Result<Option<Account>, SyncError> {
        let accounts = self.accounts.list_accounts().await?;
        Ok(accounts.into_iter().find(|account| account.name == name))
    }
}

fn record_collision(report: &mut SyncReport, collision: NameCollision) {
    report.skipped_name_collision += 1;
    if !report
        .name_collisions
        .iter()
        .any(|existing| existing.account_id == collision.account_id)
    {
        report.name_collisions.push(collision);
    }
}

fn new_imported_transaction(
    wallet_account_id: i64,
    external_account_id: i64,
    date: String,
    amount_cents: i64,
    tx: &PluggyTransaction,
    counterparty: &str,
) -> NewTransaction {
    NewTransaction {
        date,
        description: description_for(tx, counterparty),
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
