use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::{SqliteStore, map_db, now};
use crate::error::StoreError;
use crate::payment_method::{
    NewPaymentMethod, PaymentMethod, PaymentMethodKind, PaymentMethodStore,
};

fn payment_method_from_row(row: &SqliteRow) -> Result<PaymentMethod, StoreError> {
    let id: i64 = row.try_get("id").map_err(map_db)?;
    let kind_value: String = row.try_get("kind").map_err(map_db)?;
    let kind = PaymentMethodKind::parse(&kind_value).ok_or_else(|| {
        StoreError::Internal(format!("invalid payment method kind: {kind_value}"))
    })?;
    // The virtual flag lives in the card-only table: a card row must
    // be present for card kinds and absent for every other kind.
    let stored_virtual: Option<i64> = row.try_get("is_virtual").map_err(map_db)?;
    let is_virtual = match (kind.card_behavior().is_some(), stored_virtual) {
        (true, Some(value)) => value != 0,
        (false, None) => false,
        _ => {
            return Err(StoreError::Internal(format!(
                "payment method {id} has an inconsistent card row"
            )));
        }
    };
    Ok(PaymentMethod {
        id,
        account_id: row.try_get("account_id").map_err(map_db)?,
        kind,
        identifier: row.try_get("identifier").map_err(map_db)?,
        is_virtual,
    })
}

/// Cash is the one kind a wallet may hold at most once; the partial
/// unique index in the migration backstops races past this check.
async fn cash_conflict(
    conn: &mut SqliteConnection,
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
    .fetch_one(&mut *conn)
    .await
    .map_err(map_db)?;
    if duplicate > 0 {
        return Err(StoreError::Conflict(
            "wallet already has a cash payment method".to_string(),
        ));
    }
    Ok(())
}

/// Keeps the card-only row in step with the method's kind: cards upsert
/// their flag, every other kind has no row at all.
async fn sync_card_row(
    conn: &mut SqliteConnection,
    id: i64,
    kind: PaymentMethodKind,
    is_virtual: bool,
) -> Result<(), StoreError> {
    if kind.card_behavior().is_some() {
        sqlx::query(
            "INSERT INTO payment_method_cards (payment_method_id, is_virtual)
             VALUES (?, ?)
             ON CONFLICT(payment_method_id)
             DO UPDATE SET is_virtual = excluded.is_virtual",
        )
        .bind(id)
        .bind(i64::from(is_virtual))
        .execute(&mut *conn)
        .await
        .map_err(map_db)?;
    } else {
        sqlx::query("DELETE FROM payment_method_cards WHERE payment_method_id = ?")
            .bind(id)
            .execute(&mut *conn)
            .await
            .map_err(map_db)?;
    }
    Ok(())
}

#[async_trait]
impl PaymentMethodStore for SqliteStore {
    async fn list_payment_methods(&self) -> Result<Vec<PaymentMethod>, StoreError> {
        let rows = sqlx::query(
            "SELECT p.id, p.account_id, p.kind, p.identifier, c.is_virtual AS is_virtual
             FROM payment_methods p
             LEFT JOIN payment_method_cards c ON c.payment_method_id = p.id
             ORDER BY p.account_id, p.id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        rows.iter().map(payment_method_from_row).collect()
    }

    async fn get_payment_method(&self, id: i64) -> Result<Option<PaymentMethod>, StoreError> {
        let row = sqlx::query(
            "SELECT p.id, p.account_id, p.kind, p.identifier, c.is_virtual AS is_virtual
             FROM payment_methods p
             LEFT JOIN payment_method_cards c ON c.payment_method_id = p.id
             WHERE p.id = ?",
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
        let mut tx = self.pool.begin().await.map_err(map_db)?;
        cash_conflict(&mut tx, new.account_id, new.kind, None).await?;
        let result = sqlx::query(
            "INSERT INTO payment_methods (account_id, kind, identifier, created_at)
             VALUES (?, ?, ?, ?)",
        )
        .bind(new.account_id)
        .bind(new.kind.as_str())
        .bind(&new.identifier)
        .bind(now())
        .execute(&mut *tx)
        .await
        .map_err(map_db)?;
        let id = result.last_insert_rowid();
        sync_card_row(&mut tx, id, new.kind, new.is_virtual).await?;
        tx.commit().await.map_err(map_db)?;
        Ok(PaymentMethod {
            id,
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
        let mut tx = self.pool.begin().await.map_err(map_db)?;
        cash_conflict(&mut tx, new.account_id, new.kind, Some(id)).await?;
        sqlx::query(
            "UPDATE payment_methods
             SET account_id = ?, kind = ?, identifier = ?
             WHERE id = ?",
        )
        .bind(new.account_id)
        .bind(new.kind.as_str())
        .bind(&new.identifier)
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(map_db)?;
        sync_card_row(&mut tx, id, new.kind, new.is_virtual).await?;
        tx.commit().await.map_err(map_db)?;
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
