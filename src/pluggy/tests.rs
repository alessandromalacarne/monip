use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};

use super::*;

struct MockState {
    auth_calls: AtomicUsize,
}

async fn auth(
    State(state): State<Arc<MockState>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    state.auth_calls.fetch_add(1, Ordering::SeqCst);
    assert_eq!(body["clientId"], "cid");
    assert_eq!(body["clientSecret"], "s3cr3t");
    Json(serde_json::json!({ "apiKey": "test-api-key" }))
}

fn require_key(headers: &HeaderMap) {
    assert_eq!(
        headers.get("x-api-key").and_then(|v| v.to_str().ok()),
        Some("test-api-key")
    );
}

async fn serve(app: Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

fn test_client(base_url: String) -> HttpPluggyClient {
    HttpPluggyClient::new(base_url).unwrap()
}

fn creds() -> PluggyCredentials {
    PluggyCredentials {
        client_id: "cid".to_string(),
        client_secret: "s3cr3t".to_string(),
        item_id: "item-1".to_string(),
    }
}

async fn accounts(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_key(&headers);
    assert_eq!(query["itemId"], "item-1");
    Json(serde_json::json!({
        "page": 1,
        "total": 1,
        "totalPages": 1,
        "results": [{
            "id": "acc-1",
            "type": "BANK",
            "subtype": "CHECKING_ACCOUNT",
            "name": "Conta Mercado Pago",
            "currencyCode": "BRL"
        }]
    }))
}

async fn transactions(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_key(&headers);
    assert_eq!(query["accountId"], "acc-1");
    if query.contains_key("after") {
        Json(serde_json::json!({
            "results": [{
                "id": "tx-2",
                "providerId": "prov-2",
                "description": "second page",
                "amount": -5.0,
                "date": "2026-01-11T15:00:00.000Z",
                "currencyCode": "BRL",
                "status": "POSTED",
                "accountId": "acc-1",
                "paymentData": { "payer": null, "receiver": { "name": "Padaria" }, "paymentMethod": "PIX" }
            }],
            "next": null
        }))
    } else {
        assert_eq!(query["dateFrom"], "2026-01-01");
        assert_eq!(query["dateTo"], "2026-01-31");
        Json(serde_json::json!({
            "results": [{
                "id": "tx-1",
                "providerId": "prov-1",
                "description": "first page",
                "amount": 100.0,
                "date": "2026-01-10T15:00:00.000Z",
                "currencyCode": "BRL",
                "status": "POSTED",
                "accountId": "acc-1",
                "paymentData": { "payer": { "name": "João Silva" }, "receiver": null, "paymentMethod": "PIX" }
            }],
            "next": "?accountId=acc-1&after=cursor-1"
        }))
    }
}

#[tokio::test]
async fn client_authenticates_caches_key_and_follows_cursor() {
    let state = Arc::new(MockState {
        auth_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth))
        .route("/accounts", get(accounts))
        .route("/v2/transactions", get(transactions))
        .with_state(state.clone());
    let client = test_client(serve(app).await);

    let accounts = client.accounts(&creds()).await.unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].account_type, "BANK");
    assert_eq!(accounts[0].currency_code.as_deref(), Some("BRL"));

    let txs = client
        .transactions(&creds(), "acc-1", "2026-01-01", "2026-01-31")
        .await
        .unwrap();
    assert_eq!(txs.len(), 2);
    assert_eq!(txs[0].provider_id.as_deref(), Some("prov-1"));
    assert_eq!(
        txs[1]
            .payment_data
            .as_ref()
            .unwrap()
            .receiver
            .as_ref()
            .unwrap()
            .name
            .as_deref(),
        Some("Padaria")
    );
    // One /auth call served both requests (2h key cached with margin).
    assert_eq!(state.auth_calls.load(Ordering::SeqCst), 1);
}

struct AlternatingState {
    auth_calls: AtomicUsize,
    seen_keys: Arc<std::sync::Mutex<Vec<String>>>,
}

async fn auth_per_client(
    State(state): State<Arc<AlternatingState>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    state.auth_calls.fetch_add(1, Ordering::SeqCst);
    Json(serde_json::json!({
        "apiKey": format!("key-for-{}", body["clientId"].as_str().unwrap())
    }))
}

async fn accounts_recording_key(
    headers: HeaderMap,
    State(state): State<Arc<AlternatingState>>,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    assert!(query.contains_key("itemId"));
    let key = headers
        .get("x-api-key")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    state.seen_keys.lock().unwrap().push(key);
    Json(serde_json::json!({
        "page": 1,
        "total": 1,
        "totalPages": 1,
        "results": [{
            "id": "acc-1",
            "type": "BANK",
            "subtype": "CHECKING_ACCOUNT",
            "name": "Conta",
            "currencyCode": "BRL"
        }]
    }))
}

fn creds_for(client_id: &str, client_secret: &str, item_id: &str) -> PluggyCredentials {
    PluggyCredentials {
        client_id: client_id.to_string(),
        client_secret: client_secret.to_string(),
        item_id: item_id.to_string(),
    }
}

#[tokio::test]
async fn alternating_credentials_evict_cached_api_key() {
    let state = Arc::new(AlternatingState {
        auth_calls: AtomicUsize::new(0),
        seen_keys: Arc::new(std::sync::Mutex::new(Vec::new())),
    });
    let app = Router::new()
        .route("/auth", post(auth_per_client))
        .route("/accounts", get(accounts_recording_key))
        .with_state(state.clone());
    let client = test_client(serve(app).await);

    let creds_a = creds_for("cid-a", "secret-a", "item-a");
    let creds_b = creds_for("cid-b", "secret-b", "item-b");

    client.accounts(&creds_a).await.unwrap();
    client.accounts(&creds_a).await.unwrap();
    client.accounts(&creds_b).await.unwrap();
    client.accounts(&creds_a).await.unwrap();

    // Same credentials reuse the cached key; each switch re-authenticates.
    assert_eq!(state.auth_calls.load(Ordering::SeqCst), 3);
    assert_eq!(
        state.seen_keys.lock().unwrap().as_slice(),
        [
            "key-for-cid-a",
            "key-for-cid-a",
            "key-for-cid-b",
            "key-for-cid-a"
        ]
    );
}

async fn transactions_error(headers: HeaderMap) -> (StatusCode, Json<serde_json::Value>) {
    require_key(&headers);
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(serde_json::json!({
            "codeDescription": "connector unavailable",
            "detail": "do-not-leak"
        })),
    )
}

#[tokio::test]
async fn client_surfaces_status_and_code_description_without_body() {
    let state = Arc::new(MockState {
        auth_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth))
        .route("/v2/transactions", get(transactions_error))
        .with_state(state);
    let client = test_client(serve(app).await);

    let err = client
        .transactions(&creds(), "acc-1", "2026-01-01", "2026-01-31")
        .await
        .expect_err("500 from Pluggy must surface as an error");
    let message = err.to_string();
    assert!(message.contains("500"), "{message}");
    assert!(message.contains("connector unavailable"), "{message}");
    assert!(!message.contains("do-not-leak"), "{message}");
}

async fn auth_rejecting() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "codeDescription": "invalid credentials" })),
    )
}

#[tokio::test]
async fn auth_rejection_surfaces_as_credentials_rejected() {
    let app = Router::new()
        .route("/auth", post(auth_rejecting))
        .route("/accounts", get(accounts));
    let client = test_client(serve(app).await);

    let err = client
        .accounts(&creds())
        .await
        .expect_err("401 from /auth must surface as credentials rejected");
    assert!(matches!(err, PluggyError::CredentialsRejected), "{err:?}");
    assert!(
        err.to_string().contains("rejected the credentials"),
        "{err}"
    );
}

struct RotatingState {
    auth_calls: AtomicUsize,
}

async fn auth_rotating(
    State(state): State<Arc<RotatingState>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    assert_eq!(body["clientId"], "cid");
    assert_eq!(body["clientSecret"], "s3cr3t");
    let n = state.auth_calls.fetch_add(1, Ordering::SeqCst) + 1;
    Json(serde_json::json!({ "apiKey": format!("key-{n}") }))
}

async fn transactions_reject_first_key(
    headers: HeaderMap,
) -> (StatusCode, Json<serde_json::Value>) {
    let key = headers.get("x-api-key").and_then(|v| v.to_str().ok());
    match key {
        Some("key-1") => (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "codeDescription": "api key expired" })),
        ),
        Some("key-2") => (
            StatusCode::OK,
            Json(serde_json::json!({
                "results": [{
                    "id": "tx-1",
                    "amount": -5.0,
                    "date": "2026-01-10T15:00:00.000Z",
                    "status": "POSTED",
                    "accountId": "acc-1"
                }],
                "next": null
            })),
        ),
        other => panic!("unexpected api key: {other:?}"),
    }
}

#[tokio::test]
async fn expired_key_is_refreshed_and_request_retried_once() {
    let state = Arc::new(RotatingState {
        auth_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth_rotating))
        .route("/v2/transactions", get(transactions_reject_first_key))
        .with_state(state.clone());
    let client = test_client(serve(app).await);

    let txs = client
        .transactions(&creds(), "acc-1", "2026-01-01", "2026-01-31")
        .await
        .expect("401 with the cached key must refresh and retry");
    assert_eq!(txs.len(), 1);
    assert_eq!(state.auth_calls.load(Ordering::SeqCst), 2);
}

async fn transactions_always_401() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "codeDescription": "api key expired" })),
    )
}

#[tokio::test]
async fn persistent_401_is_not_retried_forever() {
    let state = Arc::new(RotatingState {
        auth_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth_rotating))
        .route("/accounts", get(transactions_always_401))
        .with_state(state.clone());
    let client = test_client(serve(app).await);

    let err = client
        .accounts(&creds())
        .await
        .expect_err("persistent 401 must surface as an error");
    let message = err.to_string();
    assert!(message.contains("401"), "{message}");
    // Initial key plus exactly one refresh: the retry is bounded.
    assert_eq!(state.auth_calls.load(Ordering::SeqCst), 2);
}

async fn transactions_query_encoding(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_key(&headers);
    assert_eq!(query["accountId"], "acc&1");
    assert_eq!(query["dateFrom"], "2026-01-01");
    Json(serde_json::json!({ "results": [], "next": null }))
}

#[tokio::test]
async fn transactions_query_values_are_url_encoded() {
    let state = Arc::new(MockState {
        auth_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth))
        .route("/v2/transactions", get(transactions_query_encoding))
        .with_state(state);
    let client = test_client(serve(app).await);

    let txs = client
        .transactions(&creds(), "acc&1", "2026-01-01", "2026-01-31")
        .await
        .expect("query values must be encoded, not interpolated");
    assert!(txs.is_empty());
}

struct PagedState {
    account_calls: AtomicUsize,
}

async fn auth_paged(
    _state: State<Arc<PagedState>>,
    Json(body): Json<serde_json::Value>,
) -> Json<serde_json::Value> {
    assert_eq!(body["clientId"], "cid");
    assert_eq!(body["clientSecret"], "s3cr3t");
    Json(serde_json::json!({ "apiKey": "test-api-key" }))
}

fn account_json(id: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "type": "BANK",
        "subtype": "CHECKING_ACCOUNT",
        "name": format!("Conta {id}"),
        "currencyCode": "BRL"
    })
}

fn require_paged(headers: &HeaderMap, query: &HashMap<String, String>) {
    require_key(headers);
    assert_eq!(query["itemId"], "item-1");
    assert_eq!(query["pageSize"], "500");
}

async fn accounts_paged(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_paged(&headers, &query);
    let (id, page) = match query["page"].as_str() {
        "1" => ("acc-1", 1),
        "2" => ("acc-2", 2),
        "3" => ("acc-3", 3),
        other => panic!("unexpected page {other}"),
    };
    Json(serde_json::json!({
        "page": page,
        "total": 3,
        "totalPages": 3,
        "results": [account_json(id)]
    }))
}

async fn accounts_empty_midpage(
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_paged(&headers, &query);
    match query["page"].as_str() {
        "1" => Json(serde_json::json!({
            "page": 1, "total": 3, "totalPages": 3,
            "results": [account_json("acc-1")]
        })),
        "2" => Json(serde_json::json!({
            "page": 2, "total": 3, "totalPages": 3, "results": []
        })),
        other => panic!("unexpected page {other}"),
    }
}

async fn accounts_never_ending(
    State(state): State<Arc<PagedState>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Json<serde_json::Value> {
    require_paged(&headers, &query);
    state.account_calls.fetch_add(1, Ordering::SeqCst);
    Json(serde_json::json!({
        "page": 1, "total": 1000, "totalPages": 1000,
        "results": [account_json("acc-1")]
    }))
}

#[tokio::test]
async fn accounts_paginates_until_last_page() {
    let state = Arc::new(PagedState {
        account_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth_paged))
        .route("/accounts", get(accounts_paged))
        .with_state(state);
    let client = test_client(serve(app).await);

    let accounts = client.accounts(&creds()).await.unwrap();
    let ids: Vec<&str> = accounts.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec!["acc-1", "acc-2", "acc-3"]);
}

#[tokio::test]
async fn accounts_stops_on_empty_page() {
    let state = Arc::new(PagedState {
        account_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth_paged))
        .route("/accounts", get(accounts_empty_midpage))
        .with_state(state);
    let client = test_client(serve(app).await);

    let accounts = client.accounts(&creds()).await.unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].id, "acc-1");
}

#[tokio::test]
async fn accounts_pagination_limit_errors() {
    let state = Arc::new(PagedState {
        account_calls: AtomicUsize::new(0),
    });
    let app = Router::new()
        .route("/auth", post(auth_paged))
        .route("/accounts", get(accounts_never_ending))
        .with_state(state.clone());
    let client = test_client(serve(app).await);

    let err = client
        .accounts(&creds())
        .await
        .expect_err("never-ending pagination must hit the safety limit");
    assert!(
        err.to_string().contains("pagination exceeded safety limit"),
        "{err}"
    );
    assert_eq!(state.account_calls.load(Ordering::SeqCst), 100);
}
