mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common::pluggy::{Api, CARD_ACCOUNT, MP_ACCOUNT, fake_pluggy, payment, tx};
use monip::account::{Account, AccountKind, AccountStore};
use monip::error::StoreError;
use monip::pluggy::Merchant;
use monip::sqlite::SqliteStore;
use monip::sync::{ImportSession, ImportStore, PluggySync};
use monip::transaction::{NewTransaction, Transaction, TransactionStore};
use serde_json::json;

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
    ) -> Result<Account, StoreError> {
        self.inner.create_account(name, kind).await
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
    async fn commit(self: Box<Self>) -> Result<(), StoreError> {
        self.inner.commit().await
    }
}

#[tokio::test]
async fn sync_imports_posted_transactions_and_skips_the_rest() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 1 + 1);
    assert_eq!(body["duplicates"], 0);
    assert_eq!(body["skipped_pending"], 1);
    assert_eq!(body["skipped_no_counterparty"], 1);
    assert_eq!(body["skipped_unsupported"], 0);
}

#[tokio::test]
async fn sync_resync_dedups_on_provider_id() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    // Re-syncing the same window dedups on providerId.
    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body["created"], 0);
    assert_eq!(body["duplicates"], 2);
}

#[tokio::test]
async fn sync_creates_external_accounts_and_balanced_legs() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");

    // Ledger state: external accounts created per counterparty, legs sum to zero.
    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let find = |name: &str| {
        accounts
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["name"] == name)
            .unwrap_or_else(|| panic!("account {name} missing in {accounts}"))
            .clone()
    };
    let joao = find("João Silva");
    let padaria = find("Padaria Pão Dourado");
    assert_eq!(joao["kind"], "external");
    assert_eq!(padaria["kind"], "external");

    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    let txs = txs.unwrap();
    assert_eq!(txs.as_array().unwrap().len(), 2);
    for tx in txs.as_array().unwrap() {
        let legs = tx["legs"].as_array().unwrap();
        let sum: i64 = legs
            .iter()
            .map(|l| l["amount_cents"].as_i64().unwrap())
            .sum();
        assert_eq!(sum, 0, "{tx}");
    }
    let credit = txs
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["description"] == "Pix recebido")
        .unwrap();
    assert_eq!(credit["date"], "2026-01-10");
    let wallet_leg = credit["legs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_id"] == wallet_id)
        .unwrap();
    assert_eq!(wallet_leg["amount_cents"], 10000);
    let external_leg = credit["legs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["account_id"] == joao["id"])
        .unwrap();
    assert_eq!(external_leg["amount_cents"], -10000);
}

#[tokio::test]
async fn sync_defaults_to_a_90_day_window() {
    let fake = fake_pluggy();
    let seen = fake.seen_windows.clone();
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let (_, from, to) = &seen[0];
    let from = chrono::NaiveDate::parse_from_str(from, "%Y-%m-%d").unwrap();
    let to = chrono::NaiveDate::parse_from_str(to, "%Y-%m-%d").unwrap();
    // Inclusive span [from, to] is exactly 90 calendar days.
    assert_eq!(to.signed_duration_since(from).num_days() + 1, 90);
}

#[tokio::test]
async fn sync_rejects_credit_accounts_unknown_wallets_and_bad_windows() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api.sync(wallet_id, CARD_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(9999, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api.sync(wallet_id, "no-such-account").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
                "date_from": "2026-02-01",
                "date_to": "2026-01-01",
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn pluggy_accounts_endpoint_lists_item_accounts() {
    let api = Api::new(Some(fake_pluggy())).await;
    let (status, body) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    let body = body.unwrap();
    assert_eq!(body.as_array().unwrap().len(), 2);
    assert_eq!(body[0]["id"], MP_ACCOUNT);
    assert_eq!(body[0]["type"], "BANK");
}

#[tokio::test]
async fn pluggy_endpoints_require_configuration() {
    let api = Api::new(None).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, _) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn merchant_name_wins_for_debits_without_receiver() {
    let mut fake = fake_pluggy();
    let mut merchant_tx = tx("tx-5", Some("prov-5"), -42.50, "Compra", None);
    merchant_tx.merchant = Some(Merchant {
        name: Some("Livraria Cultura".to_string()),
    });
    fake.transactions = vec![merchant_tx];
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["created"], 1);

    let (status, accounts) = api.send(Method::GET, "/api/accounts", None).await;
    assert_eq!(status, StatusCode::OK);
    let accounts = accounts.unwrap();
    let names: Vec<&str> = accounts
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"Livraria Cultura"), "{names:?}");
}

#[tokio::test]
async fn sqlite_migrations_are_idempotent_on_reopen() {
    let path = std::env::temp_dir().join(format!("monip-pluggy-test-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let url = format!("sqlite://{}", path.display());

    let store = SqliteStore::connect(&url).await.expect("first connect");
    store
        .create_account("Mercado Pago", monip::account::AccountKind::Wallet)
        .await
        .expect("create account");
    drop(store);

    let store = SqliteStore::connect(&url).await.expect("second connect");
    let accounts = store.list_accounts().await.expect("list accounts");
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].name, "Mercado Pago");
    let _ = std::fs::remove_file(&path);
}

#[tokio::test]
async fn pluggy_upstream_errors_return_500_without_leaking_details() {
    let mut fake = fake_pluggy();
    fake.transactions_error = true;
    let api = Api::new(Some(fake)).await;
    let wallet_id = api.wallet().await;

    let (status, body) = api.sync(wallet_id, MP_ACCOUNT).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body:?}");
    assert_eq!(body.unwrap()["error"], "internal server error");

    let mut fake = fake_pluggy();
    fake.accounts_error = true;
    let api = Api::new(Some(fake)).await;
    let (status, _) = api.send(Method::GET, "/api/pluggy/accounts", None).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
}

#[tokio::test]
async fn sync_rejects_unknown_payload_fields() {
    let api = Api::new(Some(fake_pluggy())).await;
    let wallet_id = api.wallet().await;

    let (status, _) = api
        .send(
            Method::POST,
            "/api/pluggy/sync",
            Some(json!({
                "wallet_account_id": wallet_id,
                "pluggy_account_id": MP_ACCOUNT,
                "date_from": "2026-01-01",
                "date_to": "2026-01-31",
                "dateFrom": "2026-01-01",
                "dry_run": true
            })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Rejected before the handler ran: nothing was imported.
    let (status, txs) = api.send(Method::GET, "/api/transactions", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(txs.unwrap().as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn sync_lists_accounts_once_for_repeated_counterparties() {
    let store = Arc::new(
        SqliteStore::connect("sqlite::memory:")
            .await
            .expect("connect in-memory db"),
    );
    let wallet = store
        .create_account("Mercado Pago", AccountKind::Wallet)
        .await
        .unwrap();

    let list_calls = Arc::new(AtomicUsize::new(0));
    let counting: Arc<dyn ImportStore> = Arc::new(CountingStore {
        inner: store.clone(),
        list_calls: list_calls.clone(),
    });

    let mut fake = fake_pluggy();
    fake.transactions = (1..=3)
        .map(|n| {
            tx(
                &format!("tx-repeat-{n}"),
                Some(&format!("prov-repeat-{n}")),
                -10.0,
                "Bakery run",
                Some(payment(None, Some("Padaria Pão Dourado"), None)),
            )
        })
        .collect();

    let sync = PluggySync::new(Arc::new(fake), "item-1".to_string(), counting);
    let report = sync
        .sync(wallet.id, MP_ACCOUNT, "2026-01-01", "2026-01-31")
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
    ) -> Result<Account, StoreError> {
        self.inner.create_account(name, kind).await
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
    async fn commit(self: Box<Self>) -> Result<(), StoreError> {
        self.inner.commit().await
    }
}

#[tokio::test]
async fn sync_rolls_back_everything_when_an_import_fails_midway() {
    let store = Arc::new(
        SqliteStore::connect("sqlite::memory:")
            .await
            .expect("connect in-memory db"),
    );
    let wallet = store
        .create_account("Mercado Pago", AccountKind::Wallet)
        .await
        .unwrap();

    let failing: Arc<dyn ImportStore> = Arc::new(FailingStore {
        inner: store.clone(),
        imports: Arc::new(AtomicUsize::new(0)),
        fail_on: 2,
    });

    let mut fake = fake_pluggy();
    fake.transactions = (1..=3)
        .map(|n| {
            tx(
                &format!("tx-rollback-{n}"),
                Some(&format!("prov-rollback-{n}")),
                -10.0,
                "Bakery run",
                Some(payment(None, Some("Padaria Pão Dourado"), None)),
            )
        })
        .collect();

    let sync = PluggySync::new(Arc::new(fake), "item-1".to_string(), failing);
    let result = sync
        .sync(wallet.id, MP_ACCOUNT, "2026-01-01", "2026-01-31")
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
        .create_account("Mercado Pago", AccountKind::Wallet)
        .await
        .unwrap();
    let other = store
        .create_account("Old Name", AccountKind::Wallet)
        .await
        .unwrap();

    let session = store.begin_import().await.unwrap();
    let writer_store = store.clone();
    let other_id = other.id;
    let writer = tokio::spawn(async move {
        writer_store
            .update_account(other_id, "Renamed", AccountKind::External)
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
