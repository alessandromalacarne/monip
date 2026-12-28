use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use super::{SqliteStore, map_db, now};
use crate::error::StoreError;
use crate::payment_method::{
    NewPaymentMethod, PaymentMethod, PaymentMethodKind, PaymentMethodStore,
};

fn payment_method_from_row(row: &SqliteRow) -> Result<PaymentMethod, StoreError> {
    let kind_value: String = row.try_get("kind").map_err(map_db)?;
    let kind = PaymentMethodKind::parse(&kind_value).ok_or_else(|| {
        StoreError::Internal(format!("invalid payment method kind: {kind_value}"))
    })?;
    let is_virtual: i64 = row.try_get("is_virtual").map_err(map_db)?;
    Ok(PaymentMethod {
        id: row.try_get("id").map_err(map_db)?,
        account_id: row.try_get("account_id").map_err(map_db)?,
        kind,
        identifier: row.try_get("identifier").map_err(map_db)?,
        is_virtual: is_virtual != 0,
    })
}

/// Cash is the one kind a wallet may hold at most once; the partial
/// unique index in the migration backstops races past this check.
async fn cash_conflict(
    store: &SqliteStore,
    account_id: i64,
    kind: PaymentMethodKind,
    exclude_id: Option<i64>,
) -> Result<(), StoreError> {
    if kind.behavior().multiple_per_account() {
        return Ok(());
    }
    let duplicate: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM payment_methods
         WHERE account_id = ? AND kind = ? AND (? IS NULL OR id <> ?)",
    )
    .bind(account_id)
    .bind(kind.as_str())
    .bind(exclude_id)
    .bind(exclude_id)
    .fetch_one(&store.pool)
    .await
    .map_err(map_db)?;
    if duplicate > 0 {
        return Err(StoreError::Conflict(
            "wallet already has a cash payment method".to_string(),
        ));
    }
    Ok(())
}

#[async_trait]
impl PaymentMethodStore for SqliteStore {
    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, account_id, kind, identifier, is_virtual
             FROM payment_methods ORDER BY account_id, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        rows.iter().map(payment_method_from_row).collect()
    }

    async fn get_payment_method(&self, id: i64) -> Result<Option<PaymentMethod>, StoreError> {
        let row = sqlx::query(
            "SELECT id, account_id, kind, identifier, is_virtual
             FROM payment_methods WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(map_db)?;
        row.as_ref().map(payment_method_from_row).transpose()
    }

    async fn create_payment_method(
        &self,
        new: NewPaymentMethod,
    ) -> Result<PaymentMethod, StoreError> {
        cash_conflict(self, new.account_id, new.kind, None).await?;
        let result = sqlx::query(
            "INSERT INTO payment_methods (account_id, kind, identifier, is_virtual, created_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(new.account_id)
        .bind(new.kind.as_str())
        .bind(&new.identifier)
        .bind(i64::from(new.is_virtual))
        .bind(now())
        .execute(&self.pool)
        .await
        .map_err(map_db)?;
        Ok(PaymentMethod {
            id: result.last_insert_rowid(),
            account_id: new.account_id,
            kind: new.kind,
            identifier: new.identifier,
            is_virtual: new.is_virtual,
        })
    }

    async fn update_payment_method(
        &self,
        id: i64,
        new: NewPaymentMethod,
    ) -> Result<Option<PaymentMethod>, StoreError> {
        let Some(existing) = self.get_payment_method(id).await? else {
            return Ok(None);
        };
        // Moving a used method to another wallet would leave its legs
        // pointing at a method their account (or parent) does not own.
        if existing.account_id != new.account_id {
            let used: i64 =
                sqlx::query_scalar("SELECT COUNT(*) FROM legs WHERE payment_method_id = ?")
                    .bind(id)
                    .fetch_one(&self.pool)
                    .await
                    .map_err(map_db)?;
            if used > 0 {
                return Err(StoreError::Conflict(
                    "payment method is used by transactions".to_string(),
                ));
            }
        }
        cash_conflict(self, new.account_id, new.kind, Some(id)).await?;
        sqlx::query(
            "UPDATE payment_methods
             SET account_id = ?, kind = ?, identifier = ?, is_virtual = ?
             WHERE id = ?",
        )
        .bind(new.account_id)
        .bind(new.kind.as_str())
        .bind(&new.identifier)
        .bind(i64::from(new.is_virtual))
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(map_db)?;
        Ok(Some(PaymentMethod {
            id,
            account_id: new.account_id,
            kind: new.kind,
            identifier: new.identifier,
            is_virtual: new.is_virtual,
        }))
    }

    async fn delete_payment_method(&self, id: i64) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM payment_methods WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(result.rows_affected() > 0)
    }
}
