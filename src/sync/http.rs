use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, NaiveDate};
use serde::Deserialize;

use super::{
    DEFAULT_WINDOW_DAYS, OpeningBalanceReport, PluggyBalance, PluggySync, SavingsAdjustmentReport,
    SyncError, SyncReport,
};
use crate::api::ApiJson;
use crate::error::AppError;
use crate::pluggy::{PluggyAccount, PluggyCredentials};
use crate::validation::validate_date;

pub fn router(sync: Option<Arc<PluggySync>>) -> Router {
    Router::new()
        .route("/pluggy/accounts", post(list_accounts))
        .route("/pluggy/sync", post(sync_transactions))
        .route("/pluggy/opening-balance", post(post_opening_balance))
        .route("/pluggy/balances", get(list_pluggy_balances))
        .route(
            "/pluggy/savings-adjustments",
            post(post_savings_adjustments),
        )
        .with_state(sync)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CredentialsPayload {
    credentials: PluggyCredentials,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncPayload {
    credentials: PluggyCredentials,
    wallet_account_id: i64,
    pluggy_account_id: String,
    #[serde(default)]
    date_from: Option<String>,
    #[serde(default)]
    date_to: Option<String>,
}

fn validated_credentials(credentials: &PluggyCredentials) -> Result<PluggyCredentials, AppError> {
    credentials.validated().map_err(AppError::validation)
}

async fn list_accounts(
    State(sync): State<Option<Arc<PluggySync>>>,
    ApiJson(payload): ApiJson<CredentialsPayload>,
) -> Result<Json<Vec<PluggyAccount>>, AppError> {
    let sync = configured(sync)?;
    let credentials = validated_credentials(&payload.credentials)?;
    Ok(Json(
        sync.list_accounts(&credentials)
            .await
            .map_err(map_sync_error)?,
    ))
}

async fn sync_transactions(
    State(sync): State<Option<Arc<PluggySync>>>,
    ApiJson(payload): ApiJson<SyncPayload>,
) -> Result<Json<SyncReport>, AppError> {
    let sync = configured(sync)?;
    let credentials = validated_credentials(&payload.credentials)?;
    let pluggy_account_id = payload.pluggy_account_id.trim().to_string();
    if pluggy_account_id.is_empty() {
        return Err(AppError::validation("pluggy_account_id must not be empty"));
    }

    let date_to = match &payload.date_to {
        Some(value) => validate_date(value).map_err(AppError::validation)?,
        None => super::mapping::today_in_brazil(),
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
            &credentials,
            payload.wallet_account_id,
            &pluggy_account_id,
            &date_from,
            &date_to,
        )
        .await
        .map_err(map_sync_error)?;
    Ok(Json(report))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpeningBalancePayload {
    wallet_account_id: i64,
    pluggy_account_id: String,
    amount_cents: i64,
}

/// Posts the opening balance from a sync report's implied opening —
/// the exact amount the user confirmed in the UI. No Pluggy call is
/// made here: re-deriving the amount would let later provider state
/// change what gets posted.
async fn post_opening_balance(
    State(sync): State<Option<Arc<PluggySync>>>,
    ApiJson(payload): ApiJson<OpeningBalancePayload>,
) -> Result<Json<OpeningBalanceReport>, AppError> {
    let sync = configured(sync)?;
    let pluggy_account_id = payload.pluggy_account_id.trim().to_string();
    if pluggy_account_id.is_empty() {
        return Err(AppError::validation("pluggy_account_id must not be empty"));
    }
    let report = sync
        .post_opening_balance(
            payload.wallet_account_id,
            &pluggy_account_id,
            payload.amount_cents,
        )
        .await
        .map_err(map_sync_error)?;
    Ok(Json(report))
}

/// The last Pluggy-reported balance per wallet, persisted at sync time.
async fn list_pluggy_balances(
    State(sync): State<Option<Arc<PluggySync>>>,
) -> Result<Json<Vec<PluggyBalance>>, AppError> {
    let sync = configured(sync)?;
    Ok(Json(
        sync.list_pluggy_balances().await.map_err(map_sync_error)?,
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavingsBalancePayload {
    account_id: i64,
    balance_cents: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SavingsAdjustmentsPayload {
    wallet_account_id: i64,
    #[serde(default)]
    date: Option<String>,
    balances: Vec<SavingsBalancePayload>,
}

/// Anchors savings buckets to the balances the bank app currently shows
/// (which Pluggy does not report per bucket): posts one equity-backed
/// adjustment per bucket that differs. No upstream call is made.
async fn post_savings_adjustments(
    State(sync): State<Option<Arc<PluggySync>>>,
    ApiJson(payload): ApiJson<SavingsAdjustmentsPayload>,
) -> Result<Json<SavingsAdjustmentReport>, AppError> {
    let sync = configured(sync)?;
    let balances: Vec<(i64, i64)> = payload
        .balances
        .iter()
        .map(|balance| (balance.account_id, balance.balance_cents))
        .collect();
    let report = sync
        .post_savings_adjustments(payload.wallet_account_id, payload.date, &balances)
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
