use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::{SqliteConnection, SqliteRow};

use super::{SqliteStore, is_foreign_key_violation, map_db, now};
use crate::account::{Account, AccountKind, AccountStore};
use crate::error::StoreError;

fn account_from_row(row: &SqliteRow) -> Result<Account, StoreError> {
    let kind_value: String = row.try_get("kind").map_err(map_db)?;
    let kind = AccountKind::parse(&kind_value)
        .ok_or_else(|| StoreError::Internal(format!("invalid account kind: {kind_value}")))?;
    Ok(Account {
        id: row.try_get("id").map_err(map_db)?,
        name: row.try_get("name").map_err(map_db)?,
        kind,
        parent_account_id: row.try_get("parent_account_id").map_err(map_db)?,
    })
}

pub(super) async fn list_accounts_on(
    conn: &mut SqliteConnection,
) -> Result<Vec<Account>, StoreError> {
    let rows = sqlx::query(
        "SELECT id, name, kind, parent_account_id FROM accounts ORDER BY name COLLATE NOCASE, id",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(map_db)?;
    rows.iter().map(account_from_row).collect()
}

pub(super) async fn get_account_on(
    conn: &mut SqliteConnection,
    id: i64,
) -> Result<Option<Account>, StoreError> {
    let row = sqlx::query("SELECT id, name, kind, parent_account_id FROM accounts WHERE id = ?")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
        .map_err(map_db)?;
    row.as_ref().map(account_from_row).transpose()
}

pub(super) async fn create_account_on(
    conn: &mut SqliteConnection,
    name: &str,
    kind: AccountKind,
    parent_account_id: Option<i64>,
) -> Result<Account, StoreError> {
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM accounts WHERE name = ?")
        .bind(name)
        .fetch_one(&mut *conn)
        .await
        .map_err(map_db)?;
    if count > 0 {
        return Err(StoreError::Conflict(
            "account name already exists".to_string(),
        ));
    }
    let result = sqlx::query(
        "INSERT INTO accounts (name, kind, parent_account_id, created_at) VALUES (?, ?, ?, ?)",
    )
    .bind(name)
    .bind(kind.as_str())
    .bind(parent_account_id)
    .bind(now())
    .execute(&mut *conn)
    .await
    .map_err(map_db)?;
    Ok(Account {
        id: result.last_insert_rowid(),
        name: name.to_string(),
        kind,
        parent_account_id,
    })
}

#[async_trait]
impl AccountStore for SqliteStore {
    async fn list_accounts(&self) -> Result<Vec<Account>, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(map_db)?;
        list_accounts_on(&mut conn).await
    }

    async fn get_account(&self, id: i64) -> Result<Option<Account>, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(map_db)?;
        get_account_on(&mut conn, id).await
    }

    async fn create_account(
        &self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError> {
        let mut conn = self.pool.acquire().await.map_err(map_db)?;
        create_account_on(&mut conn, name, kind, parent_account_id).await
    }

    async fn update_account(
        &self,
        id: i64,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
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
        sqlx::query("UPDATE accounts SET name = ?, kind = ?, parent_account_id = ? WHERE id = ?")
            .bind(name)
            .bind(kind.as_str())
            .bind(parent_account_id)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Some(Account {
            id,
            name: name.to_string(),
            kind,
            parent_account_id,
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
