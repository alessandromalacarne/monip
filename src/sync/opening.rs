use serde::{Deserialize, Serialize};

use super::{ImportSession, PluggySync, SyncError};
use crate::account::AccountKind;
use crate::transaction::{NewLeg, NewTransaction, Transaction};

pub(super) const OPENING_SOURCE: &str = "pluggy-opening";
const OPENING_EQUITY_NAME: &str = "Opening balance";
const OPENING_DESCRIPTION: &str = "Pluggy opening balance";
const SAVINGS_ADJUSTMENT_SOURCE: &str = "pluggy-adjustment";
const SAVINGS_ADJUSTMENT_DESCRIPTION: &str = "Pluggy savings adjustment";

/// Deterministic identity of a wallet's opening-balance posting, shared
/// by the manual endpoint and the first-sync auto-post so the two paths
/// dedup against each other instead of doubling the opening.
pub(super) fn opening_external_id(pluggy_account_id: &str, wallet_account_id: i64) -> String {
    format!("pluggy-opening-{pluggy_account_id}-{wallet_account_id}")
}

/// Outcome of a confirmed opening-balance posting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningBalanceReport {
    /// True when the opening was already posted earlier (idempotent
    /// replay of the same confirmation).
    pub already_posted: bool,
    pub transaction: Transaction,
}

/// Per-bucket outcome of a savings reconcile adjustment: the bucket's
/// computed balance, the balance the bank app reported, and the
/// equity-backed delta posted to bridge them (0 when already tied out).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavingsAdjustment {
    pub account_id: i64,
    pub account_name: String,
    pub computed_balance_cents: i64,
    pub reported_balance_cents: i64,
    pub adjustment_cents: i64,
    pub posted: bool,
    pub transaction_id: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavingsAdjustmentReport {
    pub adjustments: Vec<SavingsAdjustment>,
}

impl PluggySync {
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
        let external_id = opening_external_id(pluggy_account_id, wallet_account_id);

        let mut session = self.store.begin_import().await?;
        self.wallet_account(&mut *session, wallet_account_id)
            .await?;

        if let Some(report) =
            existing_opening(&mut *session, wallet_account_id, &external_id, amount_cents).await?
        {
            return Ok(report);
        }

        let new = build_opening_transaction(&mut *session, wallet_account_id, amount_cents).await?;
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

    /// Anchors each listed savings bucket of `wallet_account_id` to the
    /// balance the bank app currently shows for it, posting one
    /// equity-backed adjustment per bucket whose computed balance differs.
    /// Pluggy reports no per-bucket balance, so the reported numbers are
    /// the user's own reading of the bank app — this never fetches
    /// upstream. Repeating a report is a no-op: after posting, the delta
    /// recomputes to zero. `date` defaults to today (Brazil calendar).
    pub async fn post_savings_adjustments(
        &self,
        wallet_account_id: i64,
        date: Option<String>,
        balances: &[(i64, i64)],
    ) -> Result<SavingsAdjustmentReport, SyncError> {
        if balances.is_empty() {
            return Err(SyncError::Invalid("balances must not be empty".to_string()));
        }
        let date = match date {
            Some(value) => crate::validation::validate_date(&value).map_err(SyncError::Invalid)?,
            None => super::mapping::today_in_brazil(),
        };

        let mut session = self.store.begin_import().await?;
        self.wallet_account(&mut *session, wallet_account_id)
            .await?;

        let mut adjustments = Vec::with_capacity(balances.len());
        for &(account_id, reported_balance_cents) in balances {
            adjustments.push(
                savings_adjustment_for(
                    &mut *session,
                    wallet_account_id,
                    &date,
                    account_id,
                    reported_balance_cents,
                )
                .await?,
            );
        }
        session.commit().await?;
        Ok(SavingsAdjustmentReport { adjustments })
    }

    /// Persists the balance Pluggy reported for this sync and, on a
    /// first sync, posts the opening it implies. Runs inside the import
    /// transaction, so a failure rolls the whole sync back.
    pub(super) async fn anchor_after_import(
        &self,
        session: &mut dyn ImportSession,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        pluggy_balance_cents: Option<i64>,
        first_sync: bool,
    ) -> Result<(), SyncError> {
        let Some(balance_cents) = pluggy_balance_cents else {
            return Ok(());
        };
        session
            .set_pluggy_balance(
                wallet_account_id,
                pluggy_account_id,
                balance_cents,
                &chrono::Utc::now().to_rfc3339(),
            )
            .await?;
        if first_sync {
            self.post_first_sync_opening(
                session,
                wallet_account_id,
                pluggy_account_id,
                balance_cents,
            )
            .await?;
        }
        Ok(())
    }

    /// Posts the wallet opening a first sync implies (Pluggy balance
    /// minus the wallet balance the imported rows produce), against the
    /// shared opening-balance equity account, inside the import
    /// transaction. The deterministic external id matches the manual
    /// `post_opening_balance` endpoint, so confirming afterwards is a
    /// no-op replay instead of a second posting. A zero implied opening
    /// posts nothing — the imported rows already tie to Pluggy.
    async fn post_first_sync_opening(
        &self,
        session: &mut dyn ImportSession,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        pluggy_balance_cents: i64,
    ) -> Result<(), SyncError> {
        let wallet_balance_cents = session.account_balance(wallet_account_id).await?;
        let Some(implied_opening_cents) = pluggy_balance_cents.checked_sub(wallet_balance_cents)
        else {
            return Ok(());
        };
        if implied_opening_cents == 0 {
            return Ok(());
        }
        let new =
            build_opening_transaction(session, wallet_account_id, implied_opening_cents).await?;
        session
            .create_imported_transaction(
                OPENING_SOURCE,
                &opening_external_id(pluggy_account_id, wallet_account_id),
                new,
            )
            .await?;
        Ok(())
    }
}

/// Validates one reported bucket balance against the wallet, then posts
/// the equity-backed delta (if any) on the session.
async fn savings_adjustment_for(
    session: &mut dyn ImportSession,
    wallet_account_id: i64,
    date: &str,
    account_id: i64,
    reported_balance_cents: i64,
) -> Result<SavingsAdjustment, SyncError> {
    let account = session
        .get_account(account_id)
        .await?
        .ok_or_else(|| SyncError::Invalid(format!("account {account_id} not found")))?;
    if account.kind != AccountKind::Savings || account.parent_account_id != Some(wallet_account_id)
    {
        return Err(SyncError::Invalid(format!(
            "account {account_id} is not a savings bucket of wallet {wallet_account_id}"
        )));
    }
    let computed_balance_cents = session.account_balance(account_id).await?;
    let adjustment_cents = reported_balance_cents
        .checked_sub(computed_balance_cents)
        .ok_or_else(|| SyncError::Invalid("savings adjustment overflows".to_string()))?;
    let (posted, transaction_id) = if adjustment_cents == 0 {
        (false, None)
    } else {
        post_savings_delta(
            session,
            wallet_account_id,
            date,
            account_id,
            reported_balance_cents,
            adjustment_cents,
        )
        .await?
    };
    Ok(SavingsAdjustment {
        account_id,
        account_name: account.name,
        computed_balance_cents,
        reported_balance_cents,
        adjustment_cents,
        posted,
        transaction_id,
    })
}

/// Posts one bucket adjustment leg pair against the opening equity
/// account under a fresh external id, so re-anchoring the same report
/// after the computed balance moves again posts a new delta. Repeating
/// a report while tied out never reaches here: the caller sees a zero
/// delta then.
async fn post_savings_delta(
    session: &mut dyn ImportSession,
    wallet_account_id: i64,
    date: &str,
    account_id: i64,
    reported_balance_cents: i64,
    adjustment_cents: i64,
) -> Result<(bool, Option<i64>), SyncError> {
    let equity_account_id = opening_equity_account_id(session).await?;
    let unique = chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default();
    let external_id = format!(
        "pluggy-savings-adjustment-{wallet_account_id}-{account_id}-{date}-{reported_balance_cents}-{unique}"
    );
    let new = NewTransaction {
        date: date.to_string(),
        description: SAVINGS_ADJUSTMENT_DESCRIPTION.to_string(),
        category_id: None,
        legs: vec![
            NewLeg {
                account_id,
                amount_cents: adjustment_cents,
                payment_method_id: None,
            },
            NewLeg {
                account_id: equity_account_id,
                amount_cents: checked_neg(adjustment_cents)?,
                payment_method_id: None,
            },
        ],
    };
    Ok(
        match session
            .create_imported_transaction(SAVINGS_ADJUSTMENT_SOURCE, &external_id, new)
            .await?
        {
            Some(transaction) => (true, Some(transaction.id)),
            None => (false, None),
        },
    )
}

/// The previously posted opening for this wallet, if any. A replay with
/// the confirmed amount returns it; a different amount is refused so a
/// corrected opening requires deleting the old transaction first.
async fn existing_opening(
    session: &mut dyn ImportSession,
    wallet_account_id: i64,
    external_id: &str,
    amount_cents: i64,
) -> Result<Option<OpeningBalanceReport>, SyncError> {
    let Some(existing) = session
        .get_imported_transaction(OPENING_SOURCE, external_id)
        .await?
    else {
        return Ok(None);
    };
    let posted = existing
        .legs
        .iter()
        .find(|leg| leg.account_id == wallet_account_id)
        .map(|leg| leg.amount_cents);
    if posted != Some(amount_cents) {
        return Err(SyncError::Invalid(
            "opening balance already posted with a different amount; \
             delete that transaction before posting a corrected one"
                .to_string(),
        ));
    }
    Ok(Some(OpeningBalanceReport {
        already_posted: true,
        transaction: existing,
    }))
}

pub(super) async fn build_opening_transaction(
    session: &mut dyn ImportSession,
    wallet_account_id: i64,
    amount_cents: i64,
) -> Result<NewTransaction, SyncError> {
    let equity_account_id = opening_equity_account_id(session).await?;
    let date = opening_date(session, wallet_account_id).await?;
    Ok(NewTransaction {
        date,
        description: OPENING_DESCRIPTION.to_string(),
        category_id: None,
        legs: vec![
            NewLeg {
                account_id: wallet_account_id,
                amount_cents,
                payment_method_id: None,
            },
            NewLeg {
                account_id: equity_account_id,
                amount_cents: checked_neg(amount_cents)?,
                payment_method_id: None,
            },
        ],
    })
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
        return Ok(super::mapping::today_in_brazil());
    };
    let parsed = chrono::NaiveDate::parse_from_str(&earliest, "%Y-%m-%d").map_err(|_| {
        SyncError::Invalid(format!("stored transaction date '{earliest}' is invalid"))
    })?;
    Ok((parsed - chrono::Duration::days(1))
        .format("%Y-%m-%d")
        .to_string())
}
