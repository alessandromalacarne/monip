use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::account::{AccountKind, AccountStore};
use crate::category::{Category, CategoryStore};
use crate::error::AppError;
use crate::transaction::TransactionStore;
use crate::validation::validate_date;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountWithBalance {
    pub id: i64,
    pub name: String,
    pub kind: AccountKind,
    pub balance_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CategoryTotal {
    pub category: Category,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dashboard {
    pub accounts: Vec<AccountWithBalance>,
    pub category_totals: Vec<CategoryTotal>,
    pub net_worth_cents: i64,
}

#[derive(Clone)]
pub struct DashboardState {
    pub accounts: Arc<dyn AccountStore>,
    pub categories: Arc<dyn CategoryStore>,
    pub transactions: Arc<dyn TransactionStore>,
}

pub fn router(state: DashboardState) -> Router {
    Router::new()
        .route("/dashboard", get(dashboard))
        .with_state(state)
}

#[derive(Deserialize)]
struct DashboardQuery {
    from: Option<String>,
    to: Option<String>,
}

async fn dashboard(
    State(state): State<DashboardState>,
    Query(query): Query<DashboardQuery>,
) -> Result<Json<Dashboard>, AppError> {
    let from = query
        .from
        .as_deref()
        .map(validate_date)
        .transpose()
        .map_err(AppError::validation)?;
    let to = query
        .to
        .as_deref()
        .map(validate_date)
        .transpose()
        .map_err(AppError::validation)?;

    let accounts = state.accounts.list_accounts().await?;
    let balances: HashMap<i64, i64> = state
        .transactions
        .account_balances()
        .await?
        .into_iter()
        .collect();

    let mut net_worth_cents: i64 = 0;
    let mut accounts_with_balance = Vec::with_capacity(accounts.len());
    for account in accounts {
        let balance_cents = balances.get(&account.id).copied().unwrap_or(0);
        if account.kind == AccountKind::Wallet {
            net_worth_cents = net_worth_cents
                .checked_add(balance_cents)
                .ok_or_else(|| AppError::internal("net worth overflow"))?;
        }
        accounts_with_balance.push(AccountWithBalance {
            id: account.id,
            name: account.name,
            kind: account.kind,
            balance_cents,
        });
    }

    let categories: HashMap<i64, Category> = state
        .categories
        .list_categories()
        .await?
        .into_iter()
        .map(|category| (category.id, category))
        .collect();
    let mut category_totals = Vec::new();
    for (category_id, amount_cents) in state
        .transactions
        .category_totals(from.as_deref(), to.as_deref())
        .await?
    {
        if let Some(category) = categories.get(&category_id) {
            category_totals.push(CategoryTotal {
                category: category.clone(),
                amount_cents,
            });
        }
    }

    Ok(Json(Dashboard {
        accounts: accounts_with_balance,
        category_totals,
        net_worth_cents,
    }))
}
