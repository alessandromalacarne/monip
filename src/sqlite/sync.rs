use async_trait::async_trait;
use sqlx::Transaction;
use sqlx::sqlite::Sqlite;

use super::SqliteStore;
use super::accounts::{create_account_on, get_account_on, list_accounts_on};
use super::map_db;
use super::transactions::{
    account_balance_on, create_imported_on, earliest_transaction_date_on, get_imported_on,
};
use crate::account::{Account, AccountKind};
use crate::error::StoreError;
use crate::sync::{ImportSession, ImportStore, PluggyBalance};
use crate::transaction::{NewTransaction, Transaction as LedgerTransaction};

struct SqliteImportSession<'c> {
    tx: Transaction<'c, Sqlite>,
}

#[async_trait]
impl ImportSession for SqliteImportSession<'_> {
    async fn list_accounts(&mut self) -> Result<Vec<Account>, StoreError> {
        list_accounts_on(&mut self.tx).await
    }

    async fn get_account(&mut self, id: i64) -> Result<Option<Account>, StoreError> {
        get_account_on(&mut self.tx, id).await
    }

    async fn create_account(
        &mut self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError> {
        create_account_on(&mut self.tx, name, kind, parent_account_id).await
    }

    async fn create_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<LedgerTransaction>, StoreError> {
        create_imported_on(&mut self.tx, source, external_id, new).await
    }

    async fn account_balance(&mut self, account_id: i64) -> Result<i64, StoreError> {
        account_balance_on(&mut self.tx, account_id).await
    }

    async fn earliest_transaction_date(
        &mut self,
        account_id: i64,
    ) -> Result<Option<String>, StoreError> {
        earliest_transaction_date_on(&mut self.tx, account_id).await
    }

    async fn get_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
    ) -> Result<Option<LedgerTransaction>, StoreError> {
        get_imported_on(&mut self.tx, source, external_id).await
    }

    async fn set_pluggy_balance(
        &mut self,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        balance_cents: i64,
        updated_at: &str,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO pluggy_balances (wallet_account_id, pluggy_account_id, balance_cents, updated_at) \
             VALUES (?, ?, ?, ?) \
             ON CONFLICT(wallet_account_id, pluggy_account_id) DO UPDATE SET \
             balance_cents = excluded.balance_cents, updated_at = excluded.updated_at",
        )
        .bind(wallet_account_id)
        .bind(pluggy_account_id)
        .bind(balance_cents)
        .bind(updated_at)
        .execute(&mut *self.tx)
        .await
        .map_err(map_db)?;
        Ok(())
    }

    async fn commit(self: Box<Self>) -> Result<(), StoreError> {
        let session = *self;
        session.tx.commit().await.map_err(map_db)
    }
}

#[async_trait]
impl ImportStore for SqliteStore {
    async fn begin_import(&self) -> Result<Box<dyn ImportSession>, StoreError> {
        // One BEGIN IMMEDIATE for the whole import. Taking the write lock
        // up front keeps the account snapshot stable for the loop:
        // concurrent writers queue on busy_timeout instead of changing
        // accounts underneath a running sync, and dropping the session
        // without committing rolls the whole import back. It must be a
        // pooled connection (not a fresh one) so `sqlite::memory:` — one
        // connection per pool — sees the same database.
        let tx = self
            .pool
            .begin_with("BEGIN IMMEDIATE")
            .await
            .map_err(map_db)?;
        Ok(Box::new(SqliteImportSession { tx }))
    }

    async fn pluggy_balances(&self) -> Result<Vec<PluggyBalance>, StoreError> {
        let rows = sqlx::query(
            "SELECT wallet_account_id, pluggy_account_id, balance_cents, updated_at \
             FROM pluggy_balances ORDER BY wallet_account_id, pluggy_account_id",
        )
        .fetch_all(&self.pool)
        .await
        .map_err(map_db)?;
        rows.iter()
            .map(|row| {
                use sqlx::Row;
                Ok(PluggyBalance {
                    wallet_account_id: row.try_get("wallet_account_id").map_err(map_db)?,
                    pluggy_account_id: row.try_get("pluggy_account_id").map_err(map_db)?,
                    balance_cents: row.try_get("balance_cents").map_err(map_db)?,
                    updated_at: row.try_get("updated_at").map_err(map_db)?,
                })
            })
            .collect()
    }
}
