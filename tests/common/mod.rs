#![allow(dead_code)]

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::payment_method::PaymentMethodStore;
use monip::sqlite::SqliteStore;
use monip::transaction::TransactionStore;
use serde_json::{Value, json};
use tower::ServiceExt;

pub const TOKEN: &str = "test-token";

pub struct Api {
    app: Router,
}

impl Api {
    pub async fn new() -> Self {
        Self::with_web_dir(None).await
    }

    pub async fn with_web_dir(web_dir: Option<&str>) -> Self {
        let store = Arc::new(
            SqliteStore::connect("sqlite::memory:")
                .await
                .expect("connect in-memory db"),
        );
        let accounts: Arc<dyn AccountStore> = store.clone();
        let categories: Arc<dyn CategoryStore> = store.clone();
        let payment_methods: Arc<dyn PaymentMethodStore> = store.clone();
        let transactions: Arc<dyn TransactionStore> = store;
        let mut state = AppState::new(
            accounts,
            categories,
            transactions,
            payment_methods,
            TOKEN.to_string(),
        );
        match web_dir {
            Some(web_dir) => state = state.with_web_dir(web_dir.to_string()),
            // Point at a guaranteed-absent dir so API-only mode never depends
            // on whether a real web/dist happens to exist at the CWD.
            None => {
                let absent = web_dir_fixture("absent-default");
                let _ = std::fs::remove_dir_all(&absent);
                state = state.with_web_dir(absent.to_str().unwrap().to_string());
            }
        }
        Self { app: router(state) }
    }

    async fn execute(&self, request: Request<Body>) -> (StatusCode, Bytes) {
        let (status, _, bytes) = self.execute_parts(request).await;
        (status, bytes)
    }

    async fn execute_parts(
        &self,
        request: Request<Body>,
    ) -> (StatusCode, axum::http::HeaderMap, Bytes) {
        let response = self.app.clone().oneshot(request).await.expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        (status, headers, bytes)
    }

    pub async fn send(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Option<Value>) {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header("authorization", format!("Bearer {token}"));
        }
        let body = match body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let (status, bytes) = self.execute(builder.body(body).expect("request")).await;
        let value = if bytes.is_empty() {
            None
        } else {
            Some(serde_json::from_slice(&bytes).expect("json body"))
        };
        (status, value)
    }

    pub async fn get_raw(&self, uri: &str) -> (StatusCode, String) {
        let request = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .body(Body::empty())
            .expect("request");
        let (status, bytes) = self.execute(request).await;
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf8 body"),
        )
    }

    pub async fn get_parts(&self, uri: &str) -> (StatusCode, axum::http::HeaderMap, String) {
        let request = Request::builder()
            .method(Method::GET)
            .uri(uri)
            .body(Body::empty())
            .expect("request");
        let (status, headers, bytes) = self.execute_parts(request).await;
        (
            status,
            headers,
            String::from_utf8(bytes.to_vec()).expect("utf8 body"),
        )
    }

    pub async fn get(&self, uri: &str) -> (StatusCode, Option<Value>) {
        self.send(Method::GET, uri, Some(TOKEN), None).await
    }

    pub async fn post(&self, uri: &str, body: Value) -> (StatusCode, Option<Value>) {
        self.send(Method::POST, uri, Some(TOKEN), Some(body)).await
    }

    pub async fn put(&self, uri: &str, body: Value) -> (StatusCode, Option<Value>) {
        self.send(Method::PUT, uri, Some(TOKEN), Some(body)).await
    }

    pub async fn delete(&self, uri: &str) -> (StatusCode, Option<Value>) {
        self.send(Method::DELETE, uri, Some(TOKEN), None).await
    }

    pub async fn account(&self, name: &str, kind: &str) -> i64 {
        let (status, body) = self
            .post("/api/accounts", json!({ "name": name, "kind": kind }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        body.unwrap()["id"].as_i64().unwrap()
    }

    pub async fn category(&self, name: &str) -> i64 {
        let (status, body) = self.post("/api/categories", json!({ "name": name })).await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        body.unwrap()["id"].as_i64().unwrap()
    }
}

pub fn transaction_body(date: &str, description: &str, legs: Vec<Value>) -> Value {
    categorized_transaction_body(date, description, legs, None)
}

pub fn categorized_transaction_body(
    date: &str,
    description: &str,
    legs: Vec<Value>,
    category_id: Option<i64>,
) -> Value {
    json!({
        "date": date,
        "description": description,
        "category_id": category_id,
        "legs": legs,
    })
}

pub fn web_dir_fixture(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("monip-web-test-{}-{name}", std::process::id()))
}

pub fn legs_json(pairs: &[(i64, i64)]) -> Vec<Value> {
    pairs
        .iter()
        .map(|(account_id, amount_cents)| {
            json!({ "account_id": account_id, "amount_cents": amount_cents })
        })
        .collect()
}

#[cfg(feature = "pluggy")]
pub mod pluggy;
