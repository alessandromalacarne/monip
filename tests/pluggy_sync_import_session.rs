#![cfg(feature = "pluggy")]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use common::pluggy::{FakePluggy, MP_ACCOUNT, credentials_json, fake_pluggy, payment, tx};
use monip::account::{Account, AccountKind, AccountStore};
use monip::error::StoreError;
use monip::pluggy::PluggyCredentials;
use monip::sqlite::SqliteStore;
use monip::sync::{ImportSession, ImportStore, PluggyBalance, PluggySync, SyncError, SyncReport};
use monip::transaction::{NewTransaction, Transaction, TransactionStore};

async fn memory_store_with_wallet() -> (Arc<SqliteStore>, Account) {
    let store = Arc::new(
        SqliteStore::connect("sqlite::memory:")
            .await
            .expect("connect in-memory db"),
    );
    let wallet = store
        .create_account("Mercado Pago", AccountKind::Wallet, None)
        .await
        .unwrap();
    (store, wallet)
}

/// Three posted rows for one repeated counterparty, with ids under `prefix`.
fn repeated_counterparty_fake(prefix: &str) -> FakePluggy {
    let mut fake = fake_pluggy();
    fake.transactions = (1..=3)
        .map(|n| {
            tx(
                &format!("tx-{prefix}-{n}"),
                Some(&format!("prov-{prefix}-{n}")),
                -10.0,
                "Bakery run",
                Some(payment(None, Some("Padaria Pão Dourado"), None)),
            )
        })
        .collect();
    fake
}

async fn run_repeated_counterparty_sync(
    import_store: Arc<dyn ImportStore>,
    fake: FakePluggy,
    wallet_id: i64,
) -> Result<SyncReport, SyncError> {
    let sync = PluggySync::new(Arc::new(fake), import_store);
    let credentials: PluggyCredentials = serde_json::from_value(credentials_json()).unwrap();
    sync.sync(
        &credentials,
        wallet_id,
        MP_ACCOUNT,
        "2026-01-01",
        "2026-01-31",
    )
    .await
}

/// `ImportStore` wrapper that counts `list_accounts` calls on the import
/// session, delegating everything else to the wrapped store.
struct CountingStore {
    inner: Arc<SqliteStore>,
    list_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl ImportStore for CountingStore {
    async fn begin_import(&self) -> Result<Box<dyn ImportSession>, StoreError> {
        Ok(Box::new(CountingSession {
            inner: self.inner.begin_import().await?,
            list_calls: self.list_calls.clone(),
        }))
    }

    async fn pluggy_balances(&self) -> Result<Vec<PluggyBalance>, StoreError> {
        self.inner.pluggy_balances().await
    }
}

struct CountingSession {
    inner: Box<dyn ImportSession>,
    list_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl ImportSession for CountingSession {
    async fn list_accounts(&mut self) -> Result<Vec<Account>, StoreError> {
        self.list_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.list_accounts().await
    }
    async fn get_account(&mut self, id: i64) -> Result<Option<Account>, StoreError> {
        self.inner.get_account(id).await
    }
    async fn create_account(
        &mut self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError> {
        self.inner
            .create_account(name, kind, parent_account_id)
            .await
    }
    async fn create_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError> {
        self.inner
            .create_imported_transaction(source, external_id, new)
            .await
    }
    async fn account_balance(&mut self, account_id: i64) -> Result<i64, StoreError> {
        self.inner.account_balance(account_id).await
    }
    async fn earliest_transaction_date(
        &mut self,
        account_id: i64,
    ) -> Result<Option<String>, StoreError> {
        self.inner.earliest_transaction_date(account_id).await
    }
    async fn get_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
    ) -> Result<Option<Transaction>, StoreError> {
        self.inner
            .get_imported_transaction(source, external_id)
            .await
    }
    async fn set_pluggy_balance(
        &mut self,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        balance_cents: i64,
        updated_at: &str,
    ) -> Result<(), StoreError> {
        self.inner
            .set_pluggy_balance(
                wallet_account_id,
                pluggy_account_id,
                balance_cents,
                updated_at,
            )
            .await
    }
    async fn commit(self: Box<Self>) -> Result<(), StoreError> {
        self.inner.commit().await
    }
}

#[tokio::test]
async fn sync_lists_accounts_once_for_repeated_counterparties() {
    let (store, wallet) = memory_store_with_wallet().await;
    let list_calls = Arc::new(AtomicUsize::new(0));
    let counting: Arc<dyn ImportStore> = Arc::new(CountingStore {
        inner: store,
        list_calls: list_calls.clone(),
    });

    let report =
        run_repeated_counterparty_sync(counting, repeated_counterparty_fake("repeat"), wallet.id)
            .await
            .unwrap();

    assert_eq!(report.created, 3);
    assert_eq!(
        list_calls.load(Ordering::SeqCst),
        1,
        "sync must snapshot accounts once, not list them per transaction"
    );
}

/// `ImportStore` wrapper whose session fails the Nth imported insert,
/// delegating everything else to the wrapped store.
struct FailingStore {
    inner: Arc<SqliteStore>,
    imports: Arc<AtomicUsize>,
    fail_on: usize,
}

#[async_trait]
impl ImportStore for FailingStore {
    async fn begin_import(&self) -> Result<Box<dyn ImportSession>, StoreError> {
        Ok(Box::new(FailingSession {
            inner: self.inner.begin_import().await?,
            imports: self.imports.clone(),
            fail_on: self.fail_on,
        }))
    }

    async fn pluggy_balances(&self) -> Result<Vec<PluggyBalance>, StoreError> {
        self.inner.pluggy_balances().await
    }
}

struct FailingSession {
    inner: Box<dyn ImportSession>,
    imports: Arc<AtomicUsize>,
    fail_on: usize,
}

#[async_trait]
impl ImportSession for FailingSession {
    async fn list_accounts(&mut self) -> Result<Vec<Account>, StoreError> {
        self.inner.list_accounts().await
    }
    async fn get_account(&mut self, id: i64) -> Result<Option<Account>, StoreError> {
        self.inner.get_account(id).await
    }
    async fn create_account(
        &mut self,
        name: &str,
        kind: AccountKind,
        parent_account_id: Option<i64>,
    ) -> Result<Account, StoreError> {
        self.inner
            .create_account(name, kind, parent_account_id)
            .await
    }
    async fn create_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
        new: NewTransaction,
    ) -> Result<Option<Transaction>, StoreError> {
        let n = self.imports.fetch_add(1, Ordering::SeqCst) + 1;
        if n == self.fail_on {
            return Err(StoreError::Internal("injected import failure".to_string()));
        }
        self.inner
            .create_imported_transaction(source, external_id, new)
            .await
    }
    async fn account_balance(&mut self, account_id: i64) -> Result<i64, StoreError> {
        self.inner.account_balance(account_id).await
    }
    async fn earliest_transaction_date(
        &mut self,
        account_id: i64,
    ) -> Result<Option<String>, StoreError> {
        self.inner.earliest_transaction_date(account_id).await
    }
    async fn get_imported_transaction(
        &mut self,
        source: &str,
        external_id: &str,
    ) -> Result<Option<Transaction>, StoreError> {
        self.inner
            .get_imported_transaction(source, external_id)
            .await
    }
    async fn set_pluggy_balance(
        &mut self,
        wallet_account_id: i64,
        pluggy_account_id: &str,
        balance_cents: i64,
        updated_at: &str,
    ) -> Result<(), StoreError> {
        self.inner
            .set_pluggy_balance(
                wallet_account_id,
                pluggy_account_id,
                balance_cents,
                updated_at,
            )
            .await
    }
    async fn commit(self: Box<Self>) -> Result<(), StoreError> {
        self.inner.commit().await
    }
}

#[tokio::test]
async fn sync_rolls_back_everything_when_an_import_fails_midway() {
    let (store, wallet) = memory_store_with_wallet().await;
    let failing: Arc<dyn ImportStore> = Arc::new(FailingStore {
        inner: store.clone(),
        imports: Arc::new(AtomicUsize::new(0)),
        fail_on: 2,
    });

    let result =
        run_repeated_counterparty_sync(failing, repeated_counterparty_fake("rollback"), wallet.id)
            .await;
    assert!(
        result.is_err(),
        "mid-sync import failure must abort the sync"
    );

    let txs = store.list_transactions().await.unwrap();
    assert!(
        txs.is_empty(),
        "failed sync must import nothing, found {} transactions",
        txs.len()
    );
    let accounts = store.list_accounts().await.unwrap();
    assert_eq!(
        accounts.len(),
        1,
        "failed sync must leave no created external accounts: {accounts:?}"
    );
    assert_eq!(accounts[0].id, wallet.id);
}

#[tokio::test]
async fn import_session_blocks_other_writers_until_commit() {
    // A file database (pool of 5) so the writer really runs on another
    // connection; an in-memory database serializes on its single connection.
    let path = std::env::temp_dir().join(format!(
        "monip-session-writer-test-{}.db",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}", path.display());
    let store = Arc::new(SqliteStore::connect(&url).await.expect("connect file db"));
    let wallet = store
        .create_account("Mercado Pago", AccountKind::Wallet, None)
        .await
        .unwrap();
    let other = store
        .create_account("Old Name", AccountKind::Wallet, None)
        .await
        .unwrap();

    let session = store.begin_import().await.unwrap();
    let writer_store = store.clone();
    let other_id = other.id;
    let writer = tokio::spawn(async move {
        writer_store
            .update_account(other_id, "Renamed", AccountKind::External, None)
            .await
    });
    // Let the writer run until it reaches the database; it must still be
    // queued on the import transaction's write lock (busy_timeout is 5s,
    // and this loop runs far below that).
    for _ in 0..1000 {
        if writer.is_finished() {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(
        !writer.is_finished(),
        "writer must queue while an import session is open"
    );
    let during = store.list_accounts().await.unwrap();
    assert!(
        during
            .iter()
            .any(|a| a.id == wallet.id && a.name == "Mercado Pago")
            && during
                .iter()
                .any(|a| a.id == other.id && a.name == "Old Name"),
        "rename must not be visible while the import session is open: {during:?}"
    );

    session.commit().await.unwrap();
    let updated = writer
        .await
        .expect("writer task panicked")
        .expect("queued writer must succeed after commit");
    assert_eq!(updated.unwrap().name, "Renamed");
    let _ = std::fs::remove_file(&path);
}
