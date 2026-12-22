use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::{Row, SqlitePool};
use std::str::FromStr;

use monip::account::AccountKind;
use monip::account::AccountStore;
use monip::sqlite::SqliteStore;

const MASTER_BASELINE: &str = include_str!("../migrations/0001_init.sql");

/// Pre-#9 schema: per-leg categories, no transaction-level category_id.
const PRE_V2_SCHEMA: &str = r#"
CREATE TABLE accounts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('wallet', 'external', 'equity')),
    created_at TEXT NOT NULL
);
CREATE TABLE categories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    created_at TEXT NOT NULL
);
CREATE TABLE transactions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    date TEXT NOT NULL,
    description TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE TABLE legs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
    account_id INTEGER NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    amount_cents INTEGER NOT NULL CHECK (amount_cents <> 0),
    category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL
);
INSERT INTO accounts (name, kind, created_at) VALUES ('Old Wallet', 'wallet', 'now');
"#;

fn db_path(test: &str) -> std::path::PathBuf {
    let path =
        std::env::temp_dir().join(format!("monip-migrations-{test}-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn url(path: &std::path::Path) -> String {
    format!("sqlite://{}", path.display())
}

async fn pool_for(path: &std::path::Path) -> SqlitePool {
    let options = SqliteConnectOptions::from_str(&url(path))
        .expect("valid sqlite url")
        .create_if_missing(true)
        .foreign_keys(true);
    SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .expect("connect fixture db")
}

async fn columns(pool: &SqlitePool, table: &str) -> Vec<String> {
    // `table` is a literal at every call site below; AssertSqlSafe marks it.
    let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}')"
    )))
    .fetch_all(pool)
    .await
    .expect("pragma_table_info");
    rows.iter()
        .map(|row| row.try_get::<String, _>("name").expect("name column"))
        .collect()
}

async fn applied_versions(pool: &SqlitePool) -> Vec<i64> {
    let rows = sqlx::query("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .expect("_sqlx_migrations table");
    rows.iter()
        .map(|row| row.try_get::<i64, _>("version").expect("version column"))
        .collect()
}

#[tokio::test]
async fn fresh_database_is_migrated_to_the_latest_version_once() {
    let path = db_path("fresh");
    let store = SqliteStore::connect(&url(&path))
        .await
        .expect("fresh connect migrates");
    assert!(
        store
            .list_accounts()
            .await
            .expect("list accounts")
            .is_empty()
    );
    drop(store);

    // Reopening must not re-apply migrations (ALTER would fail on a second run).
    let store = SqliteStore::connect(&url(&path))
        .await
        .expect("reopen is idempotent");
    drop(store);

    let pool = pool_for(&path).await;
    assert_eq!(applied_versions(&pool).await, vec![1, 2]);
    let tx_columns = columns(&pool, "transactions").await;
    for expected in ["category_id", "source", "external_id"] {
        assert!(tx_columns.iter().any(|c| c == expected), "{tx_columns:?}");
    }
    assert!(
        !columns(&pool, "legs")
            .await
            .iter()
            .any(|c| c == "category_id")
    );
    pool.close().await;
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn untracked_master_shape_database_upgrades_in_place() {
    let path = db_path("master-shape");
    let pool = pool_for(&path).await;
    sqlx::raw_sql(MASTER_BASELINE)
        .execute(&pool)
        .await
        .expect("baseline");
    sqlx::query(
        "INSERT INTO accounts (name, kind, created_at) VALUES ('Old Wallet', 'wallet', 'now')",
    )
    .execute(&pool)
    .await
    .expect("seed account");
    pool.close().await;

    let store = SqliteStore::connect(&url(&path))
        .await
        .expect("master-shape db upgrades without recreation");
    let accounts = store.list_accounts().await.expect("list accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].name, "Old Wallet");
    assert_eq!(accounts[0].kind, AccountKind::Wallet);
    drop(store);

    let pool = pool_for(&path).await;
    assert_eq!(applied_versions(&pool).await, vec![1, 2]);
    assert!(
        columns(&pool, "transactions")
            .await
            .iter()
            .any(|c| c == "source")
    );
    pool.close().await;
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn pre_v2_shape_database_fails_fast_with_recreate_guidance() {
    let path = db_path("pre-v2");
    let pool = pool_for(&path).await;
    sqlx::raw_sql(PRE_V2_SCHEMA)
        .execute(&pool)
        .await
        .expect("old schema");
    pool.close().await;

    let err = match SqliteStore::connect(&url(&path)).await {
        Ok(_) => panic!("pre-v2 shape must not half-migrate"),
        Err(err) => err,
    };
    let message = err.to_string().to_lowercase();
    assert!(
        message.contains("recreate"),
        "error should tell the operator to recreate the database: {err}"
    );
    let _ = std::fs::remove_file(&path);
}
