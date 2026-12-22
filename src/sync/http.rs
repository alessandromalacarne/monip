use std::sync::Arc;

use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{Duration, NaiveDate};
use serde::Deserialize;

use super::mapping::today_in_brazil;
use super::{DEFAULT_WINDOW_DAYS, PluggySync, SyncError, SyncReport};
use crate::api::ApiJson;
use crate::error::AppError;
use crate::pluggy::PluggyAccount;
use crate::validation::validate_date;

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
