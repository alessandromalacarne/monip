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
    Savings,
    External,
    Equity,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Wallet => "wallet",
            Self::Savings => "savings",
            Self::External => "external",
            Self::Equity => "equity",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "wallet" => Some(Self::Wallet),
            "savings" => Some(Self::Savings),
            "external" => Some(Self::External),
            "equity" => Some(Self::Equity),
            _ => None,
        }
    }

    /// Owned money (a wallet or a savings bucket inside one) counts
    /// toward net worth; external and equity accounts do not.
    pub fn counts_toward_net_worth(self) -> bool {
        matches!(self, Self::Wallet | Self::Savings)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub kind: AccountKind,
    /// The wallet a savings account lives inside; `None` for every
    /// other kind.
    pub parent_account_id: Option<i64>,
}

#[async_trait]
pub trait AccountStore: Send + Sync {
    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError>;
    async fn get_account(&self, id: i64) -> Result<Option<Account>, StoreError>;
    async fn create_account(
        &self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError>;
    async fn update_account(
        &self,
        id: i64,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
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
    #[serde(default)]
    parent_account_id: Option<i64>,
}

/// Savings accounts live inside a wallet: they must name one, and no
/// other kind may carry a parent.
async fn validated_parent(
    accounts: &Arc<dyn AccountStore>,
    kind: AccountKind,
    parent_account_id: Option<i64>,
) -> Result<Option<i64>, AppError> {
    match (kind, parent_account_id) {
        (AccountKind::Savings, Some(parent_id)) => {
            let parent = accounts.get_account(parent_id).await?.ok_or_else(|| {
                AppError::validation(format!("parent account {parent_id} not found"))
            })?;
            if parent.kind != AccountKind::Wallet {
                return Err(AppError::validation(format!(
                    "parent account {parent_id} is not a wallet account"
                )));
            }
            Ok(Some(parent_id))
        }
        (AccountKind::Savings, None) => Err(AppError::validation(
            "savings accounts must have a parent wallet account",
        )),
        (_, Some(_)) => Err(AppError::validation(
            "only savings accounts have a parent account",
        )),
        (_, None) => Ok(None),
    }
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
    let parent = validated_parent(&accounts, payload.kind, payload.parent_account_id).await?;
    let account = accounts.create_account(&name, payload.kind, parent).await?;
    Ok((StatusCode::CREATED, Json(account)))
}

async fn update_account(
    State(accounts): State<Arc<dyn AccountStore>>,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<AccountPayload>,
) -> Result<Json<Account>, AppError> {
    let name = normalize_name("name", &payload.name).map_err(AppError::validation)?;
    if payload.parent_account_id == Some(id) {
        return Err(AppError::validation("an account cannot be its own parent"));
    }
    // A wallet that savings accounts live inside must stay a wallet.
    if payload.kind != AccountKind::Wallet
        && accounts
            .list_accounts()
            .await?
            .iter()
            .any(|account| account.parent_account_id == Some(id))
    {
        return Err(AppError::validation(format!(
            "account {id} is the parent of a savings account and must stay a wallet"
        )));
    }
    let parent = validated_parent(&accounts, payload.kind, payload.parent_account_id).await?;
    accounts
        .update_account(id, &name, payload.kind, parent)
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
