use serde::{Deserialize, Serialize};

use super::{ImportSession, PluggySync, SyncError};
use crate::account::AccountKind;
use crate::transaction::{NewLeg, NewTransaction, Transaction};

const OPENING_SOURCE: &str = "pluggy-opening";
const OPENING_EQUITY_NAME: &str = "Opening balance";
const OPENING_DESCRIPTION: &str = "Pluggy opening balance";

/// Outcome of a confirmed opening-balance posting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpeningBalanceReport {
    /// True when the opening was already posted earlier (idempotent
    /// replay of the same confirmation).
    pub already_posted: bool,
    pub transaction: Transaction,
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
        let external_id = format!("pluggy-opening-{pluggy_account_id}-{wallet_account_id}");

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

async fn build_opening_transaction(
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
