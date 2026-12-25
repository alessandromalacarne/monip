use std::collections::HashMap;

use async_trait::async_trait;
use sqlx::Row;
use sqlx::SqliteConnection;
use sqlx::sqlite::SqliteRow;

use super::{SqliteStore, is_unique_violation, map_db, now};
use crate::error::StoreError;
use crate::transaction::{Leg, NewLeg, NewTransaction, Transaction, TransactionStore};

fn leg_from_row(row: &SqliteRow) -> Result<Leg, StoreError> {
    Ok(Leg {
        id: row.try_get("id").map_err(map_db)?,
        transaction_id: row.try_get("transaction_id").map_err(map_db)?,
        account_id: row.try_get("account_id").map_err(map_db)?,
        amount_cents: row.try_get("amount_cents").map_err(map_db)?,
    })
}

async fn account_exists(conn: &mut SqliteConnection, id: i64) -> Result<bool, StoreError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE id = ?")
        .bind(id)
        .fetch_one(conn)
        .await
        .map_err(map_db)?;
    Ok(count > 0)
}

async fn category_exists(conn: &mut SqliteConnection, id: i64) -> Result<bool, StoreError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE id = ?")
        .bind(id)
        .fetch_one(conn)
        .await
        .map_err(map_db)?;
    Ok(count > 0)
}

async fn validate_references(
    conn: &mut SqliteConnection,
    new: &NewTransaction,
) -> Result<(), StoreError> {
    for leg in &new.legs {
        if !account_exists(&mut *conn, leg.account_id).await? {
            return Err(StoreError::Invalid(format!(
                "account {} does not exist",
                leg.account_id
            )));
        }
    }
    if let Some(category_id) = new.category_id
        && !category_exists(&mut *conn, category_id).await?
    {
        return Err(StoreError::Invalid(format!(
            "category {category_id} does not exist"
        )));
    }
    Ok(())
}

async fn insert_legs(
    conn: &mut SqliteConnection,
    transaction_id: i64,
    legs: &[NewLeg],
) -> Result<Vec<Leg>, StoreError> {
    let mut inserted = Vec::with_capacity(legs.len());
    for leg in legs {
        let result = sqlx::query(
            "INSERT INTO legs (transaction_id, account_id, amount_cents)
             VALUES (?, ?, ?)",
        )
        .bind(transaction_id)
        .bind(leg.account_id)
        .bind(leg.amount_cents)
        .execute(&mut *conn)
        .await
        .map_err(map_db)?;
        inserted.push(Leg {
            id: result.last_insert_rowid(),
            transaction_id,
            account_id: leg.account_id,
            amount_cents: leg.amount_cents,
        });
    }
    Ok(inserted)
}

/// Inserts the transaction header for an imported row and returns its id.
/// `Ok(None)` means a writer outside the caller's transaction lock (e.g.
/// another process on an older binary) committed the same
/// (source, external_id) first: that is a duplicate, not a name conflict.
/// Dropping the caller's transaction rolls back.
async fn insert_imported_header(
    conn: &mut SqliteConnection,
    source: &str,
    external_id: &str,
    new: &NewTransaction,
    timestamp: &str,
) -> Result<Option<i64>, StoreError> {
    let result = sqlx::query(
        "INSERT INTO transactions (date, description, category_id, source, external_id, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&new.date)
    .bind(&new.description)
    .bind(new.category_id)
    .bind(source)
    .bind(external_id)
    .bind(timestamp)
    .bind(timestamp)
    .execute(&mut *conn)
    .await;
    match result {
        Ok(result) => Ok(Some(result.last_insert_rowid())),
        Err(err) if is_unique_violation(&err) => Ok(None),
        Err(err) => Err(map_db(err)),
    }
}

/// `create_imported_transaction` without its own BEGIN/COMMIT: runs on the
/// caller's connection (and transaction, if any), so a whole-sync session
/// can import many rows atomically.
pub(super) async fn create_imported_on(
    conn: &mut SqliteConnection,
    source: &str,
    external_id: &str,
    new: NewTransaction,
) -> Result<Option<Transaction>, StoreError> {
    let existing: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM transactions WHERE source = ? AND external_id = ?",
    )
    .bind(source)
    .bind(external_id)
    .fetch_one(&mut *conn)
    .await
    .map_err(map_db)?;
    if existing > 0 {
        return Ok(None);
    }
    validate_references(conn, &new).await?;

    let timestamp = now();
    let Some(id) = insert_imported_header(conn, source, external_id, &new, &timestamp).await?
    else {
        return Ok(None);
    };
    let legs = insert_legs(conn, id, &new.legs).await?;

    Ok(Some(Transaction {
        id,
        date: new.date.clone(),
        description: new.description.clone(),
        category_id: new.category_id,
        legs,
    }))
}

/// Balance of one account on the caller's connection: the sum of its legs.
#[cfg(feature = "pluggy")]
pub(super) async fn account_balance_on(
    conn: &mut SqliteConnection,
    account_id: i64,
) -> Result<i64, StoreError> {
    sqlx::query_scalar("SELECT COALESCE(SUM(amount_cents), 0) FROM legs WHERE account_id = ?")
        .bind(account_id)
        .fetch_one(conn)
        .await
        .map_err(map_db)
}

/// Earliest transaction date touching one account on the caller's connection.
#[cfg(feature = "pluggy")]
pub(super) async fn earliest_transaction_date_on(
    conn: &mut SqliteConnection,
    account_id: i64,
) -> Result<Option<String>, StoreError> {
    sqlx::query_scalar(
        "SELECT MIN(t.date) FROM transactions t
         JOIN legs l ON l.transaction_id = t.id
         WHERE l.account_id = ?",
    )
    .bind(account_id)
    .fetch_one(conn)
    .await
    .map_err(map_db)
}

/// The imported transaction for (`source`, `external_id`), if one exists.
#[cfg(feature = "pluggy")]
pub(super) async fn get_imported_on(
    conn: &mut SqliteConnection,
    source: &str,
    external_id: &str,
) -> Result<Option<Transaction>, StoreError> {
    let row = sqlx::query(
        "SELECT id, date, description, category_id FROM transactions
         WHERE source = ? AND external_id = ?",
    )
    .bind(source)
    .bind(external_id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(map_db)?;
    let Some(row) = row else {
        return Ok(None);
    };
    let id: i64 = row.try_get("id").map_err(map_db)?;
    let leg_rows = sqlx::query(
        "SELECT id, transaction_id, account_id, amount_cents
         FROM legs WHERE transaction_id = ? ORDER BY id",
    )
    .bind(id)
    .fetch_all(conn)
    .await
    .map_err(map_db)?;
    let legs = leg_rows
        .iter()
        .map(leg_from_row)
        .collect::<Result<_, _>>()?;
    Ok(Some(Transaction {
        id,
        date: row.try_get("date").map_err(map_db)?,
        description: row.try_get("description").map_err(map_db)?,
        category_id: row.try_get("category_id").map_err(map_db)?,
        legs,
    }))
}

#[async_trait]
impl TransactionStore for SqliteStore {
    async fn list_transactions(&self) -> Result<Vec<Transaction>, StoreError> {
        let rows = sqlx::query(
            "SELECT id, date, description, category_id FROM transactions ORDER BY date DESC, id DESC",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        let leg_rows = sqlx::query(
            "SELECT id, transaction_id, account_id, amount_cents
             FROM legs ORDER BY transaction_id, id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;

        let mut legs_by_transaction: HashMap<i64, Vec<Leg>> = HashMap::new();
        for row in &leg_rows {
            let leg = leg_from_row(row)?;
            legs_by_transaction
                .entry(leg.transaction_id)
                .or_default()
                .push(leg);
        }

        let mut transactions = Vec::with_capacity(rows.len());
        for row in &rows {
            let id: i64 = row.try_get("id").map_err(map_db)?;
            transactions.push(Transaction {
                id,
                date: row.try_get("date").map_err(map_db)?,
                description: row.try_get("description").map_err(map_db)?,
                category_id: row.try_get("category_id").map_err(map_db)?,
                legs: legs_by_transaction.remove(&id).unwrap_or_default(),
            });
        }
        Ok(transactions)
    }

    async fn get_transaction(&self, id: i64) -> Result<Option<Transaction>, StoreError> {
        let row =
            sqlx::query("SELECT id, date, description, category_id FROM transactions WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await
                .map_err(map_db)?;
        let Some(row) = row else {
            return Ok(None);
        };
        let leg_rows = sqlx::query(
            "SELECT id, transaction_id, account_id, amount_cents
             FROM legs WHERE transaction_id = ? ORDER BY id",
        )
        .bind(id)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        let legs = leg_rows
            .iter()
            .map(leg_from_row)
            .collect::<Result<_, _>>()?;
        Ok(Some(Transaction {
            id,
            date: row.try_get("date").map_err(map_db)?,
            description: row.try_get("description").map_err(map_db)?,
            category_id: row.try_get("category_id").map_err(map_db)?,
            legs,
        }))
    }

    async fn create_transaction(&self, new: NewTransaction) -> Result<Transaction, StoreError> {
        let mut db = self.pool.begin().await.map_err(map_db)?;
        validate_references(&mut db, &new).await?;

        let timestamp = now();
        let result = sqlx::query(
            "INSERT INTO transactions (date, description, category_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?)",
        )
        .bind(&new.date)
        .bind(&new.description)
        .bind(new.category_id)
        .bind(&timestamp)
        .bind(&timestamp)
        .execute(&mut *db)
        .await
        .map_err(map_db)?;
        let id = result.last_insert_rowid();
        let legs = insert_legs(&mut db, id, &new.legs).await?;
        db.commit().await.map_err(map_db)?;

        Ok(Transaction {
            id,
            date: new.date.clone(),
            description: new.description.clone(),
            category_id: new.category_id,
            legs,
        })
    }

    async fn create_imported_transaction(
        &self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError> {
        // BEGIN IMMEDIATE takes the write lock up front: concurrent imports
        // queue on busy_timeout instead of failing with a busy-snapshot
        // error when a deferred transaction tries to upgrade its read
        // snapshot, so the count check below sees committed duplicates.
        let mut db = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_db)?;
        let created = create_imported_on(&mut db, source, external_id, new).await?;
        db.commit().await.map_err(map_db)?;
        Ok(created)
    }

    async fn update_transaction(
        &self,
        id: i64,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError> {
        let mut db = self.pool.begin().await.map_err(map_db)?;
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM transactions WHERE id = ?")
            .bind(id)
            .fetch_one(&mut *db)
            .await
            .map_err(map_db)?;
        if count == 0 {
            return Ok(None);
        }
        validate_references(&mut db, &new).await?;

        sqlx::query(
            "UPDATE transactions SET date = ?, description = ?, category_id = ?, updated_at = ? WHERE id = ?",
        )
        .bind(&new.date)
        .bind(&new.description)
        .bind(new.category_id)
        .bind(now())
        .bind(id)
        .execute(&mut *db)
        .await
        .map_err(map_db)?;
        sqlx::query("DELETE FROM legs WHERE transaction_id = ?")
            .bind(id)
            .execute(&mut *db)
            .await
            .map_err(map_db)?;
        let legs = insert_legs(&mut db, id, &new.legs).await?;
        db.commit().await.map_err(map_db)?;

        Ok(Some(Transaction {
            id,
            date: new.date.clone(),
            description: new.description.clone(),
            category_id: new.category_id,
            legs,
        }))
    }

    async fn delete_transaction(&self, id: i64) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM transactions WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(result.rows_affected() > 0)
    }

    async fn account_balances(&self) -> Result<Vec<(i64, i64)>, StoreError> {
        let rows = sqlx::query(
            "SELECT account_id, SUM(amount_cents) AS balance
             FROM legs GROUP BY account_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("account_id").map_err(map_db)?,
                    row.try_get("balance").map_err(map_db)?,
                ))
            })
            .collect()
    }

    async fn category_totals(
        &self,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Vec<(i64, i64)>, StoreError> {
        // Wallet impact: only legs on owned accounts (wallets and the
        // savings buckets inside them) move net worth, so a category
        // total is the sum of those legs (0 for internal moves and
        // external-to-external transactions, which still get a row).
        let rows = sqlx::query(
            "SELECT t.category_id AS category_id,
                    COALESCE(SUM(CASE WHEN a.kind IN ('wallet', 'savings') THEN l.amount_cents END), 0) AS total
             FROM transactions t
             LEFT JOIN legs l ON l.transaction_id = t.id
             LEFT JOIN accounts a ON a.id = l.account_id
             WHERE t.category_id IS NOT NULL
               AND (? IS NULL OR t.date >= ?)
               AND (? IS NULL OR t.date <= ?)
             GROUP BY t.category_id
             ORDER BY t.category_id",
        )
        .bind(from)
        .bind(from)
        .bind(to)
        .bind(to)
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("category_id").map_err(map_db)?,
                    row.try_get("total").map_err(map_db)?,
                ))
            })
            .collect()
    }
}
