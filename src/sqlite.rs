use std::collections::HashMap;
use std::str::FromStr;

use async_trait::async_trait;
use chrono::Utc;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow};
use sqlx::{Row, SqliteConnection, SqlitePool};

use crate::account::{Account, AccountKind, AccountStore};
use crate::category::{Category, CategoryStore};
use crate::error::StoreError;
use crate::transaction::{Leg, NewLeg, NewTransaction, Transaction, TransactionStore};

pub struct SqliteStore {
    pool: SqlitePool,
}

impl SqliteStore {
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::from_str(url)?
            .create_if_missing(true)
            .foreign_keys(true);
        let max_connections = if url.contains(":memory:") { 1 } else { 5 };
        let pool = SqlitePoolOptions::new()
            .max_connections(max_connections)
            .connect_with(options)
            .await?;
        ensure_supported_shape(&pool).await?;
        sqlx::migrate!().run(&pool).await?;
        verify_supported_shape(&pool).await?;
        Ok(Self { pool })
    }
}

/// Databases created before versioned migrations have no `_sqlx_migrations`
/// table, and some diverged from every shipped schema (e.g. the pre-#9 model
/// with per-leg categories). The migrations below are `IF NOT EXISTS` no-ops
/// on those databases, so they would be silently recorded as current while
/// keeping an unsupported shape. Reject any existing shape that is neither a
/// fresh database, the untracked master (v1) shape, nor the migrated shape,
/// before migrating anything.
async fn ensure_supported_shape(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let transactions = table_columns(pool, "transactions").await?;
    let legs = table_columns(pool, "legs").await?;
    if transactions.is_empty() && legs.is_empty() {
        return Ok(());
    }
    let has_category = transactions.iter().any(|c| c == "category_id");
    let has_source = transactions.iter().any(|c| c == "source");
    let has_external_id = transactions.iter().any(|c| c == "external_id");
    let legs_have_category = legs.iter().any(|c| c == "category_id");
    let import_columns_consistent = has_source == has_external_id;
    if has_category && !legs_have_category && import_columns_consistent {
        return Ok(());
    }
    Err(unsupported_format())
}

async fn verify_supported_shape(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let transactions = table_columns(pool, "transactions").await?;
    let legs = table_columns(pool, "legs").await?;
    let shape_ok = transactions.iter().any(|c| c == "category_id")
        && transactions.iter().any(|c| c == "source")
        && transactions.iter().any(|c| c == "external_id")
        && !legs.iter().any(|c| c == "category_id");
    if shape_ok {
        Ok(())
    } else {
        Err(unsupported_format())
    }
}

async fn table_columns(pool: &SqlitePool, table: &str) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(&format!("SELECT name FROM pragma_table_info('{table}')"))
        .fetch_all(pool)
        .await
}

fn unsupported_format() -> sqlx::Error {
    sqlx::Error::Protocol(
        "unsupported database format: this database does not match any supported \
         schema version; delete the database file and recreate it"
            .to_string(),
    )
}

fn now() -> String {
    Utc::now().to_rfc3339()
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db) if db.is_unique_violation())
}

fn is_foreign_key_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db)
        if db.is_foreign_key_violation()
            // SQLite reports a failed FK action (e.g. RESTRICT on DELETE) under
            // extended code 1811, not 787. This schema has no triggers, so 1811
            // can only mean an FK action failed here.
            || db.code().as_deref() == Some("1811"))
}

fn map_db(err: sqlx::Error) -> StoreError {
    if is_unique_violation(&err) {
        // Call sites that know which name was involved check for it first
        // and return a specific message; this fallback covers races on
        // those checks and other unique indexes without claiming a name
        // was the cause.
        StoreError::Conflict("unique constraint violated".to_string())
    } else if is_foreign_key_violation(&err) {
        StoreError::Invalid("referenced record does not exist".to_string())
    } else {
        StoreError::Internal(err.to_string())
    }
}

fn account_from_row(row: &SqliteRow) -> Result<Account, StoreError> {
    let kind_value: String = row.try_get("kind").map_err(map_db)?;
    let kind = AccountKind::parse(&kind_value)
        .ok_or_else(|| StoreError::Internal(format!("invalid account kind: {kind_value}")))?;
    Ok(Account {
        id: row.try_get("id").map_err(map_db)?,
        name: row.try_get("name").map_err(map_db)?,
        kind,
    })
}

fn category_from_row(row: &SqliteRow) -> Result<Category, StoreError> {
    Ok(Category {
        id: row.try_get("id").map_err(map_db)?,
        name: row.try_get("name").map_err(map_db)?,
    })
}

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

#[async_trait]
impl AccountStore for SqliteStore {
    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        let rows =
            sqlx::query("SELECT id, name, kind FROM accounts ORDER BY name COLLATE NOCASE, id")
                .fetch_all(&self.pool)
                .await
                .map_err(map_db)?;
        rows.iter().map(account_from_row).collect()
    }

    async fn get_account(&self, id: i64) -> Result<Option<Account>, StoreError> {
        let row = sqlx::query("SELECT id, name, kind FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db)?;
        row.as_ref().map(account_from_row).transpose()
    }

    async fn create_account(&self, name: &str, kind: AccountKind) -> Result<Account, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE name = ?")
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count > 0 {
            return Err(StoreError::Conflict(
                "account name already exists".to_string(),
            ));
        }
        let result = sqlx::query("INSERT INTO accounts (name, kind, created_at) VALUES (?, ?, ?)")
            .bind(name)
            .bind(kind.as_str())
            .bind(now())
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Account {
            id: result.last_insert_rowid(),
            name: name.to_string(),
            kind,
        })
    }

    async fn update_account(
        &self,
        id: i64,
        name: &str,
        kind: AccountKind,
    ) -> Result<Option<Account>, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count == 0 {
            return Ok(None);
        }
        let duplicate: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE name = ? AND id <> ?")
                .bind(name)
                .bind(id)
                .fetch_one(&self.pool)
                .await
                .map_err(map_db)?;
        if duplicate > 0 {
            return Err(StoreError::Conflict(
                "account name already exists".to_string(),
            ));
        }
        sqlx::query("UPDATE accounts SET name = ?, kind = ? WHERE id = ?")
            .bind(name)
            .bind(kind.as_str())
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Some(Account {
            id,
            name: name.to_string(),
            kind,
        }))
    }

    async fn delete_account(&self, id: i64) -> Result<bool, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count == 0 {
            return Ok(false);
        }
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM legs WHERE account_id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if used > 0 {
            return Err(StoreError::Conflict(
                "account is used by transactions".to_string(),
            ));
        }
        sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(|err| {
                if is_foreign_key_violation(&err) {
                    StoreError::Conflict("account is used by transactions".to_string())
                } else {
                    map_db(err)
                }
            })?;
        Ok(true)
    }
}

#[async_trait]
impl CategoryStore for SqliteStore {
    async fn list_categories(&self) -> Result<Vec<Category>, StoreError> {
        let rows = sqlx::query("SELECT id, name FROM categories ORDER BY name COLLATE NOCASE, id")
            .fetch_all(&self.pool)
            .await
            .map_err(map_db)?;
        rows.iter().map(category_from_row).collect()
    }

    async fn get_category(&self, id: i64) -> Result<Option<Category>, StoreError> {
        let row = sqlx::query("SELECT id, name FROM categories WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db)?;
        row.as_ref().map(category_from_row).transpose()
    }

    async fn create_category(&self, name: &str) -> Result<Category, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE name = ?")
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count > 0 {
            return Err(StoreError::Conflict(
                "category name already exists".to_string(),
            ));
        }
        let result = sqlx::query("INSERT INTO categories (name, created_at) VALUES (?, ?)")
            .bind(name)
            .bind(now())
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Category {
            id: result.last_insert_rowid(),
            name: name.to_string(),
        })
    }

    async fn update_category(&self, id: i64, name: &str) -> Result<Option<Category>, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count == 0 {
            return Ok(None);
        }
        let duplicate: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE name = ? AND id <> ?")
                .bind(name)
                .bind(id)
                .fetch_one(&self.pool)
                .await
                .map_err(map_db)?;
        if duplicate > 0 {
            return Err(StoreError::Conflict(
                "category name already exists".to_string(),
            ));
        }
        sqlx::query("UPDATE categories SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Some(Category {
            id,
            name: name.to_string(),
        }))
    }

    async fn delete_category(&self, id: i64) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM categories WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(result.rows_affected() > 0)
    }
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
        let existing: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM transactions WHERE source = ? AND external_id = ?",
        )
        .bind(source)
        .bind(external_id)
        .fetch_one(&mut *db)
        .await
        .map_err(map_db)?;
        if existing > 0 {
            return Ok(None);
        }
        validate_references(&mut db, &new).await?;

        let timestamp = now();
        let result = sqlx::query(
            "INSERT INTO transactions (date, description, category_id, source, external_id, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&new.date)
        .bind(&new.description)
        .bind(new.category_id)
        .bind(source)
        .bind(external_id)
        .bind(&timestamp)
        .bind(&timestamp)
        .execute(&mut *db)
        .await;
        let result = match result {
            Ok(result) => result,
            // A writer outside this transaction's lock (e.g. another
            // process on an older binary) committed the same
            // (source, external_id) first: that is a duplicate, not a
            // name conflict. Dropping `db` rolls this transaction back.
            Err(err) if is_unique_violation(&err) => return Ok(None),
            Err(err) => return Err(map_db(err)),
        };
        let id = result.last_insert_rowid();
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
        // Wallet impact: only legs on wallet accounts move net worth, so a
        // category total is the sum of those legs (0 for internal moves and
        // external-to-external transactions, which still get a row).
        let rows = sqlx::query(
            "SELECT t.category_id AS category_id,
                    COALESCE(SUM(CASE WHEN a.kind = 'wallet' THEN l.amount_cents END), 0) AS total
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

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> SqliteStore {
        SqliteStore::connect("sqlite::memory:").await.unwrap()
    }

    #[tokio::test]
    async fn duplicate_name_error_maps_to_conflict() {
        let store = store().await;
        let insert =
            "INSERT INTO accounts (name, kind, created_at) VALUES ('Checking', 'wallet', 'now')";
        sqlx::query(insert).execute(&store.pool).await.unwrap();
        let err = sqlx::query(insert).execute(&store.pool).await.unwrap_err();
        // The fallback must stay neutral: map_db cannot know which unique
        // constraint fired, so it must not claim a name was involved.
        assert!(matches!(
            map_db(err),
            StoreError::Conflict(ref message) if message == "unique constraint violated"
        ));
    }

    #[tokio::test]
    async fn foreign_key_error_maps_to_invalid() {
        let store = store().await;
        let tx = sqlx::query(
            "INSERT INTO transactions (date, description, created_at, updated_at) \
             VALUES ('2026-01-10', 'Bread', 'now', 'now')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        let err = sqlx::query(
            "INSERT INTO legs (transaction_id, account_id, amount_cents) VALUES (?, 9999, -500)",
        )
        .bind(tx.last_insert_rowid())
        .execute(&store.pool)
        .await
        .unwrap_err();
        assert!(matches!(map_db(err), StoreError::Invalid(_)));
    }

    #[tokio::test]
    async fn foreign_key_error_is_detected_for_account_delete() {
        let store = store().await;
        let account = sqlx::query(
            "INSERT INTO accounts (name, kind, created_at) VALUES ('Checking', 'wallet', 'now')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        let account_id = account.last_insert_rowid();
        let tx = sqlx::query(
            "INSERT INTO transactions (date, description, created_at, updated_at) \
             VALUES ('2026-01-10', 'Bread', 'now', 'now')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO legs (transaction_id, account_id, amount_cents) VALUES (?, ?, -500)",
        )
        .bind(tx.last_insert_rowid())
        .bind(account_id)
        .execute(&store.pool)
        .await
        .unwrap();
        let err = sqlx::query("DELETE FROM accounts WHERE id = ?")
            .bind(account_id)
            .execute(&store.pool)
            .await
            .unwrap_err();
        assert!(is_foreign_key_violation(&err));
    }
}
