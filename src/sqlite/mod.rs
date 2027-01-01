use std::str::FromStr;

use chrono::Utc;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};

use crate::error::StoreError;

mod accounts;
mod categories;
mod payment_methods;
#[cfg(feature = "pluggy")]
mod sync;
mod transactions;

pub struct SqliteStore {
    pool: SqlitePool,
}

impl SqliteStore {
    pub async fn connect(url: &str) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::from_str(url)?
            .create_if_missing(true)
            .foreign_keys(true);
        let max_connections = if url.contains(":memory:") { 1 } else { 5 };
        Self::connect_with_options(options, max_connections).await
    }

    /// Connect by filesystem path instead of a `sqlite://` URL. Embedders
    /// that resolve a platform data directory (e.g. a desktop shell) use
    /// this because URL parsing mangles Windows drive-letter paths.
    /// `Path::new(":memory:")` gives an in-memory database.
    pub async fn connect_path(path: &std::path::Path) -> Result<Self, sqlx::Error> {
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .foreign_keys(true);
        let max_connections = if path == std::path::Path::new(":memory:") {
            1
        } else {
            5
        };
        Self::connect_with_options(options, max_connections).await
    }

    async fn connect_with_options(
        options: SqliteConnectOptions,
        max_connections: u32,
    ) -> Result<Self, sqlx::Error> {
        // SQLite creates the file but not its parent directory; make the
        // default config-dir location (and any nested custom path) work
        // on first run. `std::fs` because tokio's `fs` feature is off.
        if let Some(parent) = options.get_filename().parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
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
    let has_category = has_column(&transactions, "category_id");
    let has_source = has_column(&transactions, "source");
    let has_external_id = has_column(&transactions, "external_id");
    let legs_have_category = has_column(&legs, "category_id");
    let import_columns_consistent = has_source == has_external_id;
    // The payment-methods migrations add the table, the leg column and
    // the card-rows table in step (v4: table+column, v5: card rows and
    // no virtual column on the table); any other mix is half-migrated.
    let payment_methods = table_columns(pool, "payment_methods").await?;
    let payment_method_cards = table_columns(pool, "payment_method_cards").await?;
    let payment_columns_consistent = matches!(
        (
            has_column(&legs, "payment_method_id"),
            payment_methods.is_empty(),
            payment_method_cards.is_empty(),
            has_column(&payment_methods, "is_virtual"),
        ),
        (false, true, true, false) | (true, false, true, true) | (true, false, false, false)
    );
    if has_category
        && !legs_have_category
        && import_columns_consistent
        && payment_columns_consistent
    {
        return Ok(());
    }
    Err(unsupported_format())
}

async fn verify_supported_shape(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let transactions = table_columns(pool, "transactions").await?;
    let legs = table_columns(pool, "legs").await?;
    let accounts = table_columns(pool, "accounts").await?;
    let payment_methods = table_columns(pool, "payment_methods").await?;
    let payment_method_cards = table_columns(pool, "payment_method_cards").await?;
    let pluggy_balances = table_columns(pool, "pluggy_balances").await?;
    if has_supported_shape(
        &transactions,
        &legs,
        &accounts,
        &payment_methods,
        &payment_method_cards,
        &pluggy_balances,
    ) {
        Ok(())
    } else {
        Err(unsupported_format())
    }
}

fn has_supported_shape(
    transactions: &[String],
    legs: &[String],
    accounts: &[String],
    payment_methods: &[String],
    payment_method_cards: &[String],
    pluggy_balances: &[String],
) -> bool {
    has_columns(transactions, &["category_id", "source", "external_id"])
        && !has_column(legs, "category_id")
        && has_column(accounts, "parent_account_id")
        && has_column(legs, "payment_method_id")
        && has_columns(payment_methods, &["account_id", "kind", "identifier"])
        && has_columns(payment_method_cards, &["payment_method_id", "is_virtual"])
        && has_column(pluggy_balances, "balance_cents")
}

fn has_column(columns: &[String], name: &str) -> bool {
    columns.iter().any(|column| column == name)
}

fn has_columns(columns: &[String], required: &[&str]) -> bool {
    required.iter().all(|name| has_column(columns, name))
}

async fn table_columns(pool: &SqlitePool, table: &str) -> Result<Vec<String>, sqlx::Error> {
    // `table` is an internal literal ("transactions"/"legs") from the two
    // callers below, never user input; AssertSqlSafe marks that audit point.
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}')"
    )))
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

pub(super) fn now() -> String {
    Utc::now().to_rfc3339()
}

pub(super) fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db) if db.is_unique_violation())
}

pub(super) fn is_foreign_key_violation(err: &sqlx::Error) -> bool {
    matches!(err, sqlx::Error::Database(db)
        if db.is_foreign_key_violation()
            // SQLite reports a failed FK action (e.g. RESTRICT on DELETE) under
            // extended code 1811, not 787. This schema has no triggers, so 1811
            // can only mean an FK action failed here.
            || db.code().as_deref() == Some("1811"))
}

pub(super) fn map_db(err: sqlx::Error) -> StoreError {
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

#[cfg(test)]
mod tests {
    use super::*;

    async fn store() -> SqliteStore {
        SqliteStore::connect("sqlite::memory:").await.unwrap()
    }

    #[tokio::test]
    async fn connect_creates_missing_parent_directory() {
        let dir = std::env::temp_dir().join(format!(
            "monip-config-dir-test-{}-nested",
            std::process::id()
        ));
        let path = dir.join("monip.db");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!dir.exists());
        let url = format!("sqlite://{}", path.display());
        let store = SqliteStore::connect(&url).await.unwrap();
        assert!(path.is_file(), "database file should be created");
        drop(store);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn connect_path_creates_missing_parent_directory_and_persists() {
        let dir = std::env::temp_dir().join(format!(
            "monip-path-connect-test-{}-nested",
            std::process::id()
        ));
        let path = dir.join("monip.db");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!dir.exists());
        let store = SqliteStore::connect_path(&path).await.unwrap();
        assert!(path.is_file(), "database file should be created");
        sqlx::query(
            "INSERT INTO accounts (name, kind, created_at) VALUES ('Checking', 'wallet', 'now')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
        drop(store);
        // Reconnecting by path sees the same database (not a fresh one).
        let reopened = SqliteStore::connect_path(&path).await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts")
            .fetch_one(&reopened.pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
        drop(reopened);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn connect_path_supports_in_memory() {
        let store = SqliteStore::connect_path(std::path::Path::new(":memory:"))
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO accounts (name, kind, created_at) VALUES ('Checking', 'wallet', 'now')",
        )
        .execute(&store.pool)
        .await
        .unwrap();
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
