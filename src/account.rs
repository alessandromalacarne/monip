use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::api::ApiJson;
use crate::error::{AppError, StoreError};
use crate::validation::normalize_name;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Wallet,
    External,
    Equity,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wallet => "wallet",
            Self::External => "external",
            Self::Equity => "equity",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "wallet" => Some(Self::Wallet),
            "external" => Some(Self::External),
            "equity" => Some(Self::Equity),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub kind: AccountKind,
}

#[async_trait]
pub trait AccountStore: Send + Sync {
    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError>;
    async fn get_account(&self, id: i64) -> Result<Option<Account>, StoreError>;
    async fn create_account(&self, name: &str, kind: AccountKind) -> Result<Account, StoreError>;
    async fn update_account(
        &self,
        id: i64,
        name: &str,
        kind: AccountKind,
    ) -> Result<Option<Account>, StoreError>;
    async fn delete_account(&self, id: i64) -> Result<bool, StoreError>;
}

pub fn router(accounts: Arc<dyn AccountStore>) -> Router {
    Router::new()
        .route("/accounts", get(list_accounts).post(create_account))
        .route(
            "/accounts/{id}",
            get(get_account).put(update_account).delete(delete_account),
        )
        .with_state(accounts)
}

#[derive(Deserialize)]
struct AccountPayload {
    name: String,
    kind: AccountKind,
}

async fn list_accounts(
    State(accounts): State<Arc<dyn AccountStore>>,
) -> Result<Json<Vec<Account>>, AppError> {
    Ok(Json(accounts.list_accounts().await?))
}

async fn get_account(
    State(accounts): State<Arc<dyn AccountStore>>,
    Path(id): Path<i64>,
) -> Result<Json<Account>, AppError> {
    accounts
        .get_account(id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("account {id} not found")))
}

async fn create_account(
    State(accounts): State<Arc<dyn AccountStore>>,
    ApiJson(payload): ApiJson<AccountPayload>,
) -> Result<(StatusCode, Json<Account>), AppError> {
    let name = normalize_name("name", &payload.name).map_err(AppError::validation)?;
    let account = accounts.create_account(&name, payload.kind).await?;
    Ok((StatusCode::CREATED, Json(account)))
}

async fn update_account(
    State(accounts): State<Arc<dyn AccountStore>>,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<AccountPayload>,
) -> Result<Json<Account>, AppError> {
    let name = normalize_name("name", &payload.name).map_err(AppError::validation)?;
    accounts
        .update_account(id, &name, payload.kind)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("account {id} not found")))
}

async fn delete_account(
    State(accounts): State<Arc<dyn AccountStore>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    if accounts.delete_account(id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found(format!("account {id} not found")))
    }
}
