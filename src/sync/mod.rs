use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::account::{Account, AccountKind};
use crate::error::StoreError;
use crate::pluggy::{PluggyAccount, PluggyApi, PluggyCredentials, PluggyError, PluggyTransaction};
use crate::transaction::{NewLeg, NewTransaction, Transaction};

mod http;
mod mapping;
mod rules;

pub use http::router;

use mapping::{
    amount_to_cents, clean_text, description_for, external_id, pluggy_date, supported_amount_cents,
};
use rules::{ImportTarget, import_target, target_name};

const SOURCE: &str = "pluggy";
const OPENING_SOURCE: &str = "pluggy-opening";
const OPENING_EQUITY_NAME: &str = "Opening balance";
const OPENING_DESCRIPTION: &str = "Pluggy opening balance";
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
    /// Every skipped transaction, in fetch order, with the reason it was
    /// skipped. The `skipped_*` counters above are the per-reason totals
    /// of this list (`unsupported_*` reasons all roll up into
    /// `skipped_unsupported`).
    pub skipped: Vec<SkippedTransaction>,
    /// Pluggy's reported account balance at sync start, in cents.
    /// `None` when the provider did not report a usable balance.
    pub pluggy_balance_cents: Option<i64>,
    /// The wallet's Monip balance (sum of its legs) after this import.
    pub wallet_balance_cents: i64,
    /// `pluggy_balance_cents - wallet_balance_cents`: the opening
    /// balance the imported history implies. Reported for the user to
    /// confirm via `post_opening_balance`; sync never posts it, and a
    /// non-zero value after posting signals drift (missing or skipped
    /// transactions), not a number to plug automatically.
    pub implied_opening_cents: Option<i64>,
}

/// Outcome of a confirmed opening-balance posting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningBalanceReport {
    /// True when the opening was already posted earlier (idempotent
    /// replay of the same confirmation).
    pub already_posted: bool,
    pub transaction: Transaction,
}

/// Why a Pluggy transaction was not imported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkippedReason {
    Pending,
    UnknownStatus,
    UnsupportedAmount,
    InvalidDate,
    NoCounterparty,
    NameCollision,
    SignMismatch,
}

/// One Pluggy transaction that sync did not import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedTransaction {
    /// Pluggy's transaction id (`PluggyTransaction::id`).
    pub pluggy_id: String,
    pub provider_id: Option<String>,
    /// The date exactly as Pluggy returned it (not converted).
    pub date: String,
    pub description: String,
    /// Pluggy amount in cents when it converts exactly, regardless of
    /// currency or zero; `None` for fractional/non-finite amounts.
    pub amount_cents: Option<i64>,
    pub currency_code: Option<String>,
    pub status: Option<String>,
    pub reason: SkippedReason,
    /// Counterparty name when one could be derived from the transaction.
    pub counterparty: Option<String>,
}

/// A target name that is already used by an account that is not the
/// import target (a non-external account for external targets, or a
/// savings bucket of another wallet). Such rows are skipped (and
/// counted in `skipped_name_collision`) so the sync can report
/// exactly which existing account blocked them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameCollision {
    pub name: String,
    pub account_id: i64,
    pub kind: String,
}

#[derive(Clone)]
enum ExternalLookup {
    External(i64),
    Collision(NameCollision),
}

/// Store that can run one whole Pluggy import in a single transaction:
/// `begin_import` opens the transaction, and dropping the session without
/// committing rolls everything it did back. Implementations must run every
/// session operation on that one transaction's connection.
#[async_trait]
pub trait ImportStore: Send + Sync {
    async fn begin_import(&self) -> Result<Box<dyn ImportSession>, StoreError>;
}

/// One in-flight import transaction. See [`ImportStore`].
#[async_trait]
pub trait ImportSession: Send {
    async fn list_accounts(&mut self) -> Result<Vec<Account>, StoreError>;
    async fn get_account(&mut self, id: i64) -> Result<Option<Account>, StoreError>;
    async fn create_account(
        &mut self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError>;
    async fn create_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError>;
    async fn account_balance(&mut self, account_id: i64) -> Result<i64, StoreError>;
    async fn earliest_transaction_date(
        &mut self,
        account_id: i64,
    ) -> Result<Option<String>, StoreError>;
    async fn get_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
    ) -> Result<Option<Transaction>, StoreError>;
    async fn commit(self: Box<Self>) -> Result<(), StoreError>;
}

/// Per-sync snapshot of account-name → external/collision lookup, loaded
/// with a single `list_accounts` call so importing N transactions does not
/// re-list (and re-scan) the accounts for each one. Accounts created
/// during the sync are inserted into the snapshot.
struct ExternalAccounts {
    by_name: HashMap<String, Account>,
}

impl ExternalAccounts {
    async fn load(session: &mut dyn ImportSession) -> Result<Self, SyncError> {
        let all = session.list_accounts().await?;
        Ok(Self {
            by_name: all
                .into_iter()
                .map(|account| (account.name.clone(), account))
                .collect(),
        })
    }

    async fn find_or_create(
        &mut self,
        session: &mut dyn ImportSession,
        target: &ImportTarget,
        wallet_account_id: i64,
    ) -> Result<ExternalLookup, SyncError> {
        let name = target.name();
        if let Some(account) = self.by_name.get(name) {
            return Ok(match target {
                ImportTarget::External(_) => lookup_for(account.clone()),
                ImportTarget::Savings(_) => savings_lookup_for(account.clone(), wallet_account_id),
            });
        }
        let (kind, parent_account_id) = match target {
            ImportTarget::External(_) => (AccountKind::External, None),
            ImportTarget::Savings(_) => (AccountKind::Savings, Some(wallet_account_id)),
        };
        let account = session
            .create_account(name, kind, parent_account_id)
            .await?;
        let lookup = ExternalLookup::External(account.id);
        self.by_name.insert(name.to_string(), account);
        Ok(lookup)
    }
}

/// Synchronizes transactions from one Pluggy item into the ledger.
///
/// Credentials and the Pluggy account are chosen per call: the item comes
/// from the caller's `PluggyCredentials`, and the account is mapped to a
/// Monip wallet by the caller (`wallet_account_id`); there is no persisted
/// account mapping yet.
pub struct PluggySync {
    client: Arc<dyn PluggyApi>,
    store: Arc<dyn ImportStore>,
}

impl PluggySync {
    pub fn new(client: Arc<dyn PluggyApi>, store: Arc<dyn ImportStore>) -> Self {
        Self { client, store }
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
        let pluggy_account = self
            .pluggy_bank_account(credentials, pluggy_account_id)
            .await?;
        // Fetched before the transactions on purpose: the report's
        // implied opening compares this balance with the wallet after
        // import, and the UI states the balance is as of sync start.
        let pluggy_balance_cents = pluggy_account.balance.and_then(amount_to_cents);

        let fetched = self
            .client
            .transactions(credentials, pluggy_account_id, date_from, date_to)
            .await?;

        // One transaction for the whole import: the snapshot is loaded
        // inside it and every account/transaction write runs on it, so a
        // failure anywhere drops the session and imports nothing. The
        // Pluggy fetch stays outside so the write lock is held only for
        // the import loop.
        let mut session = self.store.begin_import().await?;
        self.wallet_account(&mut *session, wallet_account_id)
            .await?;

        let mut externals = ExternalAccounts::load(&mut *session).await?;

        let mut report = SyncReport::default();
        for tx in &fetched {
            self.import_one(
                &mut report,
                &mut *session,
                &mut externals,
                wallet_account_id,
                tx,
            )
            .await?;
        }
        report.pluggy_balance_cents = pluggy_balance_cents;
        report.wallet_balance_cents = session.account_balance(wallet_account_id).await?;
        report.implied_opening_cents = pluggy_balance_cents
            .and_then(|balance| balance.checked_sub(report.wallet_balance_cents));
        session.commit().await?;
        Ok(report)
    }

    /// Posts the opening balance the user confirmed from a sync report:
    /// `amount_cents` onto the wallet, the opposite onto an equity
    /// account, dated the day before the wallet's earliest transaction
    /// (so every imported row stays after the opening).
    ///
    /// Deliberately separate from `sync`: the amount is the number the
    /// user saw and confirmed, re-deriving it here would let later
    /// Pluggy state silently change what gets posted. The deterministic
    /// (`pluggy-opening`, `pluggy-opening-<account>-<wallet>`) identity
    /// makes a replay return the original posting instead of doubling
    /// it, and a different amount on replay is refused.
    pub async fn post_opening_balance(
        &self,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        amount_cents: i64,
    ) -> Result<OpeningBalanceReport, SyncError> {
        if amount_cents == 0 {
            return Err(SyncError::Invalid(
                "opening balance amount must not be zero".to_string(),
            ));
        }
        if pluggy_account_id.trim().is_empty() {
            return Err(SyncError::Invalid(
                "pluggy_account_id must not be empty".to_string(),
            ));
        }
        let external_id = format!("pluggy-opening-{pluggy_account_id}-{wallet_account_id}");

        let mut session = self.store.begin_import().await?;
        self.wallet_account(&mut *session, wallet_account_id)
            .await?;

        if let Some(existing) = session
            .get_imported_transaction(OPENING_SOURCE, &external_id)
            .await?
        {
            let posted = existing
                .legs
                .iter()
                .find(|leg| leg.account_id == wallet_account_id)
                .map(|leg| leg.amount_cents);
            if posted != Some(amount_cents) {
                return Err(SyncError::Invalid(format!(
                    "opening balance already posted with a different amount; \
                     delete that transaction before posting a corrected one"
                )));
            }
            return Ok(OpeningBalanceReport {
                already_posted: true,
                transaction: existing,
            });
        }

        let equity_account_id = opening_equity_account_id(&mut *session).await?;
        let date = opening_date(&mut *session, wallet_account_id).await?;
        let new = NewTransaction {
            date,
            description: OPENING_DESCRIPTION.to_string(),
            category_id: None,
            legs: vec![
                NewLeg {
                    account_id: wallet_account_id,
                    amount_cents,
                },
                NewLeg {
                    account_id: equity_account_id,
                    amount_cents: checked_neg(amount_cents)?,
                },
            ],
        };
        let transaction = session
            .create_imported_transaction(OPENING_SOURCE, &external_id, new)
            .await?
            .ok_or_else(|| {
                SyncError::Invalid(
                    "opening balance was posted concurrently; re-run the sync".to_string(),
                )
            })?;
        session.commit().await?;
        Ok(OpeningBalanceReport {
            already_posted: false,
            transaction,
        })
    }

    async fn wallet_account(
        &self,
        session: &mut dyn ImportSession,
        wallet_account_id: i64,
    ) -> Result<Account, SyncError> {
        let wallet = session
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
        session: &mut dyn ImportSession,
        externals: &mut ExternalAccounts,
        wallet_account_id: i64,
        tx: &PluggyTransaction,
    ) -> Result<(), SyncError> {
        let Some((amount_cents, date, target)) = classify(report, tx) else {
            return Ok(());
        };
        let target_account_id = match externals
            .find_or_create(session, &target, wallet_account_id)
            .await?
        {
            ExternalLookup::External(id) => id,
            ExternalLookup::Collision(collision) => {
                record_skip(report, tx, SkippedReason::NameCollision);
                record_collision_name(report, collision);
                return Ok(());
            }
        };
        let new = new_imported_transaction(
            wallet_account_id,
            target_account_id,
            date,
            amount_cents,
            tx,
            target.name(),
        );
        match session
            .create_imported_transaction(SOURCE, &external_id(tx), new)
            .await?
        {
            Some(_) => report.created += 1,
            None => report.duplicates += 1,
        }
        Ok(())
    }
}

fn checked_neg(amount_cents: i64) -> Result<i64, SyncError> {
    amount_cents
        .checked_neg()
        .ok_or_else(|| SyncError::Invalid("opening balance amount overflows".to_string()))
}

/// The equity account every confirmed opening posts against, created on
/// first use. A non-equity account already carrying the name blocks the
/// posting instead of being silently reused.
async fn opening_equity_account_id(session: &mut dyn ImportSession) -> Result<i64, SyncError> {
    if let Some(existing) = session
        .list_accounts()
        .await?
        .into_iter()
        .find(|account| account.name == OPENING_EQUITY_NAME)
    {
        return match existing.kind {
            AccountKind::Equity => Ok(existing.id),
            kind => Err(SyncError::Invalid(format!(
                "account '{OPENING_EQUITY_NAME}' already exists as a {} account",
                kind.as_str()
            ))),
        };
    }
    Ok(session
        .create_account(OPENING_EQUITY_NAME, AccountKind::Equity, None)
        .await?
        .id)
}

/// Day before the wallet's earliest transaction, so the opening sits
/// before every imported row; today when the wallet has no rows yet.
async fn opening_date(
    session: &mut dyn ImportSession,
    wallet_account_id: i64,
) -> Result<String, SyncError> {
    let Some(earliest) = session.earliest_transaction_date(wallet_account_id).await? else {
        return Ok(mapping::today_in_brazil());
    };
    let parsed = chrono::NaiveDate::parse_from_str(&earliest, "%Y-%m-%d").map_err(|_| {
        SyncError::Invalid(format!("stored transaction date '{earliest}' is invalid"))
    })?;
    Ok((parsed - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string())
}

/// Classifies one fetched transaction and returns its importable values.
fn classify(
    report: &mut SyncReport,
    tx: &PluggyTransaction,
) -> Option<(i64, String, ImportTarget)> {
    if !posted_or_record_skip(report, tx) {
        return None;
    }
    let Some(amount_cents) = supported_amount_cents(tx) else {
        record_skip(report, tx, SkippedReason::UnsupportedAmount);
        return None;
    };
    let Some(date) = pluggy_date(&tx.date) else {
        record_skip(report, tx, SkippedReason::InvalidDate);
        return None;
    };
    let target = match import_target(tx) {
        Ok(Some(target)) => target,
        Ok(None) => {
            record_skip(report, tx, SkippedReason::NoCounterparty);
            return None;
        }
        Err(()) => {
            record_skip(report, tx, SkippedReason::SignMismatch);
            return None;
        }
    };
    Some((amount_cents, date, target))
}

/// True when the row is `POSTED`; otherwise records why it is not
/// importable yet (pending) or never will be under this status.
fn posted_or_record_skip(report: &mut SyncReport, tx: &PluggyTransaction) -> bool {
    match tx.status.as_deref() {
        Some("POSTED") => true,
        Some("PENDING") => {
            record_skip(report, tx, SkippedReason::Pending);
            false
        }
        // Missing or unknown statuses cannot be classified as
        // pending: they will not necessarily post later.
        _ => {
            record_skip(report, tx, SkippedReason::UnknownStatus);
            false
        }
    }
}

/// Counts and records one skipped transaction. This is the single place
/// that touches the `skipped_*` counters, so they always match `skipped`.
fn record_skip(report: &mut SyncReport, tx: &PluggyTransaction, reason: SkippedReason) {
    match reason {
        SkippedReason::Pending => report.skipped_pending += 1,
        SkippedReason::UnknownStatus
        | SkippedReason::UnsupportedAmount
        | SkippedReason::InvalidDate
        | SkippedReason::SignMismatch => report.skipped_unsupported += 1,
        SkippedReason::NoCounterparty => report.skipped_no_counterparty += 1,
        SkippedReason::NameCollision => report.skipped_name_collision += 1,
    }
    report.skipped.push(SkippedTransaction {
        pluggy_id: tx.id.clone(),
        provider_id: tx.provider_id.clone(),
        date: tx.date.clone(),
        description: clean_text(&tx.description),
        amount_cents: amount_to_cents(tx.amount),
        currency_code: tx.currency_code.clone(),
        status: tx.status.clone(),
        reason,
        counterparty: target_name(tx),
    });
}

fn record_collision_name(report: &mut SyncReport, collision: NameCollision) {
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

fn savings_lookup_for(account: Account, wallet_account_id: i64) -> ExternalLookup {
    if account.kind == AccountKind::Savings && account.parent_account_id == Some(wallet_account_id)
    {
        ExternalLookup::External(account.id)
    } else {
        ExternalLookup::Collision(NameCollision {
            name: account.name.clone(),
            account_id: account.id,
            kind: account.kind.as_str().to_string(),
        })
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
