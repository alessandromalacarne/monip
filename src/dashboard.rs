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
    /// The wallet a savings account lives inside; `None` for every
    /// other kind.
    pub parent_account_id: Option<i64>,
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

fn validated_range(query: &DashboardQuery) -> Result<(Option<String>, Option<String>), AppError> {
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
    Ok((from, to))
}

async fn accounts_with_balances(
    state: &DashboardState,
) -> Result<(Vec<AccountWithBalance>, i64), AppError> {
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
        if account.kind.counts_toward_net_worth() {
            net_worth_cents = net_worth_cents
                .checked_add(balance_cents)
                .ok_or_else(|| AppError::internal("net worth overflow"))?;
        }
        accounts_with_balance.push(AccountWithBalance {
            id: account.id,
            name: account.name,
            kind: account.kind,
            parent_account_id: account.parent_account_id,
            balance_cents,
        });
    }
    Ok((accounts_with_balance, net_worth_cents))
}

async fn category_totals_for(
    state: &DashboardState,
    from: Option<&str>,
    to: Option<&str>,
) -> Result<Vec<CategoryTotal>, AppError> {
    let categories: HashMap<i64, Category> = state
        .categories
        .list_categories()
        .await?
        .into_iter()
        .map(|category| (category.id, category))
        .collect();
    let totals = state.transactions.category_totals(from, to).await?;
    resolve_category_totals(&categories, totals)
}

fn resolve_category_totals(
    categories: &HashMap<i64, Category>,
    totals: Vec<(i64, i64)>,
) -> Result<Vec<CategoryTotal>, AppError> {
    let mut category_totals = Vec::with_capacity(totals.len());
    for (category_id, amount_cents) in totals {
        let category = categories.get(&category_id).ok_or_else(|| {
            AppError::internal(format!(
                "category total references missing category {category_id}"
            ))
        })?;
        category_totals.push(CategoryTotal {
            category: category.clone(),
            amount_cents,
        });
    }
    Ok(category_totals)
}

async fn dashboard(
    State(state): State<DashboardState>,
    Query(query): Query<DashboardQuery>,
) -> Result<Json<Dashboard>, AppError> {
    let (from, to) = validated_range(&query)?;
    let (accounts, net_worth_cents) = accounts_with_balances(&state).await?;
    let category_totals = category_totals_for(&state, from.as_deref(), to.as_deref()).await?;

    Ok(Json(Dashboard {
        accounts,
        category_totals,
        net_worth_cents,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn categories() -> HashMap<i64, Category> {
        HashMap::from([(
            1,
            Category {
                id: 1,
                name: "Groceries".to_string(),
            },
        )])
    }

    #[test]
    fn resolve_category_totals_keeps_known_categories() {
        let totals = resolve_category_totals(&categories(), vec![(1, -500)])
            .expect("known category resolves");
        assert_eq!(totals.len(), 1);
        assert_eq!(totals[0].category.name, "Groceries");
        assert_eq!(totals[0].amount_cents, -500);
    }

    #[test]
    fn resolve_category_totals_rejects_missing_category() {
        let error = resolve_category_totals(&categories(), vec![(99, -500)])
            .expect_err("missing category must fail loudly instead of being dropped");
        assert!(matches!(error, AppError::Internal(_)), "{error:?}");
    }
}
