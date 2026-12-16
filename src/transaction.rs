use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::api::ApiJson;
use crate::error::{AppError, StoreError};
use crate::validation::validate_date;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Leg {
    pub id: i64,
    pub transaction_id: i64,
    pub account_id: i64,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: i64,
    pub date: String,
    pub description: String,
    pub category_id: Option<i64>,
    pub legs: Vec<Leg>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewLeg {
    pub account_id: i64,
    pub amount_cents: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTransaction {
    pub date: String,
    pub description: String,
    #[serde(default)]
    pub category_id: Option<i64>,
    #[serde(default)]
    pub legs: Vec<NewLeg>,
}

impl NewTransaction {
    pub fn normalized(self) -> Result<Self, String> {
        let date = validate_date(&self.date)?;
        let description = self.description.trim().to_string();
        if description.is_empty() {
            return Err("description must not be empty".to_string());
        }
        if self.legs.len() != 2 {
            return Err("a transaction must have exactly two legs".to_string());
        }
        if self.legs[0].account_id == self.legs[1].account_id {
            return Err("legs must use different accounts".to_string());
        }

        let mut total: i64 = 0;
        for leg in &self.legs {
            if leg.amount_cents == 0 {
                return Err("leg amount must not be zero".to_string());
            }
            total = total
                .checked_add(leg.amount_cents)
                .ok_or_else(|| "leg amounts overflow".to_string())?;
        }
        if total != 0 {
            return Err("leg amounts must sum to zero".to_string());
        }

        Ok(Self {
            date,
            description,
            category_id: self.category_id,
            legs: self.legs,
        })
    }
}

#[async_trait]
pub trait TransactionStore: Send + Sync {
    async fn list_transactions(&self) -> Result<Vec<Transaction>, StoreError>;
    async fn get_transaction(&self, id: i64) -> Result<Option<Transaction>, StoreError>;
    async fn create_transaction(&self, new: NewTransaction) -> Result<Transaction, StoreError>;
    /// Creates an imported transaction unless one already exists for
    /// (`source`, `external_id`); returns `None` when it was a duplicate.
    async fn create_imported_transaction(
        &self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError>;
    async fn update_transaction(
        &self,
        id: i64,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError>;
    async fn delete_transaction(&self, id: i64) -> Result<bool, StoreError>;

    async fn account_balances(&self) -> Result<Vec<(i64, i64)>, StoreError>;
    async fn category_totals(
        &self,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Vec<(i64, i64)>, StoreError>;
}

pub fn router(transactions: Arc<dyn TransactionStore>) -> Router {
    Router::new()
        .route(
            "/transactions",
            get(list_transactions).post(create_transaction),
        )
        .route(
            "/transactions/{id}",
            get(get_transaction)
                .put(update_transaction)
                .delete(delete_transaction),
        )
        .with_state(transactions)
}

async fn list_transactions(
    State(transactions): State<Arc<dyn TransactionStore>>,
) -> Result<Json<Vec<Transaction>>, AppError> {
    Ok(Json(transactions.list_transactions().await?))
}

async fn get_transaction(
    State(transactions): State<Arc<dyn TransactionStore>>,
    Path(id): Path<i64>,
) -> Result<Json<Transaction>, AppError> {
    transactions
        .get_transaction(id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("transaction {id} not found")))
}

async fn create_transaction(
    State(transactions): State<Arc<dyn TransactionStore>>,
    ApiJson(payload): ApiJson<NewTransaction>,
) -> Result<(StatusCode, Json<Transaction>), AppError> {
    let new = payload.normalized().map_err(AppError::validation)?;
    let transaction = transactions.create_transaction(new).await?;
    Ok((StatusCode::CREATED, Json(transaction)))
}

async fn update_transaction(
    State(transactions): State<Arc<dyn TransactionStore>>,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<NewTransaction>,
) -> Result<Json<Transaction>, AppError> {
    let new = payload.normalized().map_err(AppError::validation)?;
    transactions
        .update_transaction(id, new)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("transaction {id} not found")))
}

async fn delete_transaction(
    State(transactions): State<Arc<dyn TransactionStore>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    if transactions.delete_transaction(id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found(format!("transaction {id} not found")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legs(amounts: &[i64]) -> Vec<NewLeg> {
        amounts
            .iter()
            .enumerate()
            .map(|(index, amount)| NewLeg {
                account_id: (index + 1) as i64,
                amount_cents: *amount,
            })
            .collect()
    }

    fn new_tx(date: &str, description: &str, amounts: &[i64]) -> NewTransaction {
        NewTransaction {
            date: date.to_string(),
            description: description.to_string(),
            category_id: None,
            legs: legs(amounts),
        }
    }

    #[test]
    fn normalized_trims_description_and_keeps_valid_transaction() {
        let tx = new_tx("2026-01-10", "  Bread  ", &[-500, 500])
            .normalized()
            .unwrap();
        assert_eq!(tx.description, "Bread");
    }

    #[test]
    fn normalized_rejects_invalid_transactions() {
        assert!(new_tx("2026-01-10", "X", &[-500]).normalized().is_err());
        assert!(
            new_tx("2026-01-10", "X", &[-500, 400])
                .normalized()
                .is_err()
        );
        assert!(new_tx("2026-01-10", "X", &[0, 0]).normalized().is_err());
        assert!(
            new_tx("2026-01-10", " ", &[-500, 500])
                .normalized()
                .is_err()
        );
        assert!(
            new_tx("10/01/2026", "X", &[-500, 500])
                .normalized()
                .is_err()
        );
        assert!(new_tx("2026-1-10", "X", &[-500, 500]).normalized().is_err());
    }

    #[test]
    fn normalized_rejects_three_legs_and_same_account_twice() {
        assert!(
            new_tx("2026-01-10", "X", &[-500, 300, 200])
                .normalized()
                .is_err()
        );

        let mut same_account = new_tx("2026-01-10", "X", &[-500, 500]);
        same_account.legs[1].account_id = same_account.legs[0].account_id;
        assert!(same_account.normalized().is_err());
    }

    #[test]
    fn normalized_rejects_overflowing_sum() {
        assert!(
            new_tx("2026-01-10", "X", &[i64::MAX, i64::MAX])
                .normalized()
                .is_err()
        );
    }
}
