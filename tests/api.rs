use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use http_body_util::BodyExt;
use monip::account::AccountStore;
use monip::api::{AppState, router};
use monip::category::CategoryStore;
use monip::sqlite::SqliteStore;
use monip::transaction::TransactionStore;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "test-token";

struct Api {
    app: Router,
}

impl Api {
    async fn new() -> Self {
        Self::with_web_dir(None).await
    }

    async fn with_web_dir(web_dir: Option<&str>) -> Self {
        let store = Arc::new(
            SqliteStore::connect("sqlite::memory:")
                .await
                .expect("connect in-memory db"),
        );
        let accounts: Arc<dyn AccountStore> = store.clone();
        let categories: Arc<dyn CategoryStore> = store.clone();
        let transactions: Arc<dyn TransactionStore> = store;
        let mut state = AppState::new(accounts, categories, transactions, TOKEN.to_string());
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

    async fn send(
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
        let response = self
            .app
            .clone()
            .oneshot(builder.body(body).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        let value = if bytes.is_empty() {
            None
        } else {
            Some(serde_json::from_slice(&bytes).expect("json body"))
        };
        (status, value)
    }

    async fn get_raw(&self, uri: &str) -> (StatusCode, String) {
        let response = self
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri(uri)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("response");
        let status = response.status();
        let bytes = response
            .into_body()
            .collect()
            .await
            .expect("collect body")
            .to_bytes();
        (
            status,
            String::from_utf8(bytes.to_vec()).expect("utf8 body"),
        )
    }

    async fn get(&self, uri: &str) -> (StatusCode, Option<Value>) {
        self.send(Method::GET, uri, Some(TOKEN), None).await
    }

    async fn post(&self, uri: &str, body: Value) -> (StatusCode, Option<Value>) {
        self.send(Method::POST, uri, Some(TOKEN), Some(body)).await
    }

    async fn put(&self, uri: &str, body: Value) -> (StatusCode, Option<Value>) {
        self.send(Method::PUT, uri, Some(TOKEN), Some(body)).await
    }

    async fn delete(&self, uri: &str) -> (StatusCode, Option<Value>) {
        self.send(Method::DELETE, uri, Some(TOKEN), None).await
    }

    async fn account(&self, name: &str, kind: &str) -> i64 {
        let (status, body) = self
            .post("/api/accounts", json!({ "name": name, "kind": kind }))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        body.unwrap()["id"].as_i64().unwrap()
    }

    async fn category(&self, name: &str) -> i64 {
        let (status, body) = self.post("/api/categories", json!({ "name": name })).await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
        body.unwrap()["id"].as_i64().unwrap()
    }
}

fn transaction_body(date: &str, description: &str, legs: Vec<Value>) -> Value {
    categorized_transaction_body(date, description, legs, None)
}

fn categorized_transaction_body(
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

#[tokio::test]
async fn health_is_public() {
    let api = Api::new().await;
    let (status, body) = api.send(Method::GET, "/health", None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Some(json!({ "status": "ok" })));
}

#[tokio::test]
async fn api_requires_valid_bearer_token() {
    let api = Api::new().await;

    let (status, _) = api.send(Method::GET, "/api/accounts", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, _) = api
        .send(Method::GET, "/api/accounts", Some("wrong"), None)
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = api.get("/api/accounts").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Some(json!([])));
}

#[tokio::test]
async fn accounts_crud_and_conflicts() {
    let api = Api::new().await;

    let (status, created) = api
        .post(
            "/api/accounts",
            json!({ "name": "  Checking  ", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let created = created.unwrap();
    assert_eq!(created["name"], "Checking");
    assert_eq!(created["kind"], "wallet");
    let id = created["id"].as_i64().unwrap();

    let (status, body) = api
        .post(
            "/api/accounts",
            json!({ "name": "Checking", "kind": "cash" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body:?}");

    let (status, _) = api
        .post(
            "/api/accounts",
            json!({ "name": "Savings", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = api
        .post(
            "/api/accounts",
            json!({ "name": "Checking", "kind": "external" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, _) = api
        .put(
            &format!("/api/accounts/{id}"),
            json!({ "name": "Savings", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = api.get(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Checking");

    let (status, body) = api
        .put(
            &format!("/api/accounts/{id}"),
            json!({ "name": "Main checking", "kind": "wallet" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Main checking");

    let (status, _) = api.get("/api/accounts/9999").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = api.delete(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.delete(&format!("/api/accounts/{id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn account_in_use_cannot_be_deleted() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let (status, _) = api
        .post(
            "/api/transactions",
            transaction_body(
                "2026-01-10",
                "Bread",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = api.delete(&format!("/api/accounts/{wallet}")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body:?}");
}

#[tokio::test]
async fn categories_crud_and_transaction_tagging() {
    let api = Api::new().await;
    let (status, created) = api.post("/api/categories", json!({ "name": "Food" })).await;
    assert_eq!(status, StatusCode::CREATED);
    let category_id = created.unwrap()["id"].as_i64().unwrap();

    let (status, _) = api.post("/api/categories", json!({ "name": "Food" })).await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, body) = api
        .put(
            &format!("/api/categories/{category_id}"),
            json!({ "name": "Groceries" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["name"], "Groceries");

    api.category("Other").await;
    let (status, _) = api
        .put(
            &format!("/api/categories/{category_id}"),
            json!({ "name": "Other" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let legs = vec![
        json!({ "account_id": wallet, "amount_cents": -500 }),
        json!({ "account_id": payee, "amount_cents": 500 }),
    ];
    let (status, tx) = api
        .post(
            "/api/transactions",
            categorized_transaction_body("2026-01-10", "Bread", legs.clone(), Some(category_id)),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let tx = tx.unwrap();
    let tx_id = tx["id"].as_i64().unwrap();
    assert_eq!(tx["category_id"], category_id);
    assert!(tx["legs"][0].get("category_id").is_none());

    // The old per-leg tagging endpoint no longer exists.
    let leg_id = tx["legs"][0]["id"].as_i64().unwrap();
    let (status, _) = api
        .put(
            &format!("/api/legs/{leg_id}/category"),
            json!({ "category_id": category_id }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{status}");

    // Unknown category on update is rejected; null clears the tag.
    let (status, _) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body("2026-01-10", "Bread", legs.clone(), Some(9999)),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body("2026-01-10", "Bread", legs, None),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.unwrap()["category_id"].is_null());

    // Re-tag, then delete the category: the tag must be cleared, not block.
    let (status, _) = api
        .put(
            &format!("/api/transactions/{tx_id}"),
            categorized_transaction_body(
                "2026-01-10",
                "Bread",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
                Some(category_id),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = api.delete(&format!("/api/categories/{category_id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.unwrap()["category_id"].is_null());
}

#[tokio::test]
async fn transactions_crud_and_validation() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let third = api.account("Bank2", "external").await;

    let valid = transaction_body(
        "2026-01-10",
        "Bread",
        vec![
            json!({ "account_id": wallet, "amount_cents": -500 }),
            json!({ "account_id": payee, "amount_cents": 500 }),
        ],
    );
    let (status, created) = api.post("/api/transactions", valid.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    let created = created.unwrap();
    let tx_id = created["id"].as_i64().unwrap();
    assert_eq!(created["legs"].as_array().unwrap().len(), 2);
    assert_eq!(created["legs"][0]["transaction_id"], tx_id);

    let (status, list) = api.get("/api/transactions").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list.unwrap().as_array().unwrap().len(), 1);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["description"], "Bread");

    let updated = transaction_body(
        "2026-01-11",
        "Bread and milk",
        vec![
            json!({ "account_id": wallet, "amount_cents": -700 }),
            json!({ "account_id": payee, "amount_cents": 700 }),
        ],
    );
    let (status, body) = api
        .put(&format!("/api/transactions/{tx_id}"), updated)
        .await;
    assert_eq!(status, StatusCode::OK);
    let body = body.unwrap();
    assert_eq!(body["date"], "2026-01-11");
    assert_eq!(body["legs"][0]["amount_cents"], -700);

    let bad_update = categorized_transaction_body(
        "2026-01-12",
        "Bad",
        vec![
            json!({ "account_id": wallet, "amount_cents": -700 }),
            json!({ "account_id": payee, "amount_cents": 700 }),
        ],
        Some(9999),
    );
    let (status, _) = api
        .put(&format!("/api/transactions/{tx_id}"), bad_update)
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let (status, body) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.unwrap()["legs"][0]["amount_cents"], -700);

    let cases = [
        (
            "only one leg",
            transaction_body(
                "2026-01-10",
                "X",
                vec![json!({ "account_id": wallet, "amount_cents": -500 })],
            ),
        ),
        (
            "three legs",
            transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 300 }),
                    json!({ "account_id": third, "amount_cents": 200 }),
                ],
            ),
        ),
        (
            "same account twice",
            transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": wallet, "amount_cents": 500 }),
                ],
            ),
        ),
        (
            "unbalanced",
            transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 400 }),
                ],
            ),
        ),
        (
            "zero leg",
            transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": 0 }),
                    json!({ "account_id": payee, "amount_cents": 0 }),
                ],
            ),
        ),
        (
            "empty description",
            transaction_body(
                "2026-01-10",
                "  ",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
            ),
        ),
        (
            "invalid date",
            transaction_body(
                "10/01/2026",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
            ),
        ),
        (
            "unknown account",
            transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": 9999, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
            ),
        ),
        (
            "unknown category",
            categorized_transaction_body(
                "2026-01-10",
                "X",
                vec![
                    json!({ "account_id": wallet, "amount_cents": -500 }),
                    json!({ "account_id": payee, "amount_cents": 500 }),
                ],
                Some(9999),
            ),
        ),
    ];
    for (label, payload) in cases {
        let (status, body) = api.post("/api/transactions", payload).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{label}: {body:?}"
        );
    }

    let (status, _) = api.delete(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = api.get(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = api.delete(&format!("/api/transactions/{tx_id}")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn dashboard_balances_net_worth_and_category_totals() {
    let api = Api::new().await;
    let checking = api.account("Checking", "wallet").await;
    let card = api.account("Card", "wallet").await;
    let payee = api.account("Padaria", "external").await;
    let opening = api.account("Opening balances", "equity").await;
    let food = api.category("Food").await;

    // Opening balance: wallet +100_000, equity -100_000
    let (status, _) = api
        .post(
            "/api/transactions",
            transaction_body(
                "2026-01-01",
                "Opening",
                vec![
                    json!({ "account_id": checking, "amount_cents": 100_000 }),
                    json!({ "account_id": opening, "amount_cents": -100_000 }),
                ],
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    // Expense on credit card: card -4_000, payee +4_000, category on the transaction
    let (status, tx) = api
        .post(
            "/api/transactions",
            categorized_transaction_body(
                "2026-01-10",
                "Bread",
                vec![
                    json!({ "account_id": card, "amount_cents": -4_000 }),
                    json!({ "account_id": payee, "amount_cents": 4_000 }),
                ],
                Some(food),
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let tx = tx.unwrap();
    assert_eq!(tx["category_id"], food);
    assert!(tx["legs"][0].get("category_id").is_none());

    // Second expense in February without category
    let (status, _) = api
        .post(
            "/api/transactions",
            transaction_body(
                "2026-02-05",
                "Cash expense",
                vec![
                    json!({ "account_id": checking, "amount_cents": -1_000 }),
                    json!({ "account_id": payee, "amount_cents": 1_000 }),
                ],
            ),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, dashboard) = api.get("/api/dashboard").await;
    assert_eq!(status, StatusCode::OK);
    let dashboard = dashboard.unwrap();

    // Wallet balances: checking 99_000, card -4_000; net worth = 95_000
    let accounts = dashboard["accounts"].as_array().unwrap();
    let balance = |name: &str| {
        accounts
            .iter()
            .find(|account| account["name"] == name)
            .unwrap()["balance_cents"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(balance("Checking"), 99_000);
    assert_eq!(balance("Card"), -4_000);
    assert_eq!(balance("Padaria"), 5_000);
    assert_eq!(balance("Opening balances"), -100_000);
    assert_eq!(dashboard["net_worth_cents"], 95_000);

    let totals = dashboard["category_totals"].as_array().unwrap();
    assert_eq!(totals.len(), 1);
    assert_eq!(totals[0]["category"]["name"], "Food");
    assert_eq!(totals[0]["amount_cents"], -4_000);

    let (status, january) = api
        .get("/api/dashboard?from=2026-01-01&to=2026-01-31")
        .await;
    assert_eq!(status, StatusCode::OK);
    let totals = january.unwrap()["category_totals"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(totals.len(), 1);
    assert_eq!(totals[0]["amount_cents"], -4_000);

    let (status, december) = api
        .get("/api/dashboard?from=2025-12-01&to=2025-12-31")
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(december.unwrap()["category_totals"], json!([]));

    let (status, _) = api.get("/api/dashboard?from=not-a-date").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn dashboard_category_totals_use_wallet_impact() {
    let api = Api::new().await;
    let wallet = api.account("Wallet", "wallet").await;
    let other_wallet = api.account("Other wallet", "wallet").await;
    let padaria = api.account("Padaria", "external").await;
    let employer = api.account("Employer", "external").await;
    let food = api.category("Food").await;
    let salary = api.category("Salary").await;
    let internal = api.category("Internal").await;
    let external_cat = api.category("External only").await;

    let post =
        |description: &'static str, from: i64, to: i64, amount: i64, category: Option<i64>| {
            categorized_transaction_body(
                "2026-01-10",
                description,
                vec![
                    json!({ "account_id": from, "amount_cents": -amount }),
                    json!({ "account_id": to, "amount_cents": amount }),
                ],
                category,
            )
        };

    // Expense -10_000 and refund +4_000 on the wallet leg: Food nets -6_000.
    for payload in [
        post("Bread", wallet, padaria, 10_000, Some(food)),
        post("Refund", padaria, wallet, 4_000, Some(food)),
        post("Payday", employer, wallet, 300_000, Some(salary)),
        post("Move money", wallet, other_wallet, 5_000, Some(internal)),
        post(
            "External to external",
            employer,
            padaria,
            700,
            Some(external_cat),
        ),
    ] {
        let (status, body) = api.post("/api/transactions", payload).await;
        assert_eq!(status, StatusCode::CREATED, "{body:?}");
    }

    let (status, dashboard) = api.get("/api/dashboard").await;
    assert_eq!(status, StatusCode::OK);
    let totals = dashboard.unwrap()["category_totals"]
        .as_array()
        .unwrap()
        .clone();
    let total = |name: &str| {
        totals
            .iter()
            .find(|total| total["category"]["name"] == name)
            .unwrap()["amount_cents"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(total("Food"), -6_000);
    assert_eq!(total("Salary"), 300_000);
    assert_eq!(total("Internal"), 0);
    assert_eq!(total("External only"), 0);
}

fn web_dir_fixture(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("monip-web-test-{}-{name}", std::process::id()))
}

#[tokio::test]
async fn serves_web_ui_with_spa_fallback_without_shadowing_api() {
    let web_dir = web_dir_fixture("present");
    let _ = std::fs::remove_dir_all(&web_dir);
    std::fs::create_dir_all(&web_dir).expect("create web dir");
    std::fs::write(web_dir.join("index.html"), "monip-ui-shell").expect("write index.html");

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, body) = api.get_raw("/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let (status, body) = api.get_raw("/login").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let (status, _) = api.send(Method::GET, "/api/accounts", None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let _ = std::fs::remove_dir_all(&web_dir);
}

#[tokio::test]
async fn missing_web_dir_means_api_only_root_404() {
    let web_dir = web_dir_fixture("absent");
    let _ = std::fs::remove_dir_all(&web_dir);

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, _) = api.get_raw("/").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn unknown_api_route_returns_json_404_not_spa_shell() {
    // With a web build present, unknown /api/* must not fall through to the
    // SPA shell (issue #8): they get a JSON 404 instead.
    let web_dir = web_dir_fixture("present-unknown-api");
    let _ = std::fs::remove_dir_all(&web_dir);
    std::fs::create_dir_all(&web_dir).expect("create web dir");
    std::fs::write(web_dir.join("index.html"), "monip-ui-shell").expect("write index.html");

    let api = Api::with_web_dir(Some(web_dir.to_str().unwrap())).await;

    let (status, body) = api.get("/api/unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(
        body.unwrap()["error"].is_string(),
        "expected JSON error body, got non-JSON or wrong shape"
    );

    // Unknown paths need no auth decision: there is no route to protect,
    // and the fallback is not wrapped by the auth layer.
    let (status, body) = api
        .send(Method::GET, "/api/unknown", None, None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.unwrap()["error"].is_string());

    // The SPA fallback still serves non-API paths.
    let (status, body) = api.get_raw("/login").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("monip-ui-shell"), "{body}");

    let _ = std::fs::remove_dir_all(&web_dir);

    // API-only mode answers unknown /api paths the same way.
    let api = Api::new().await;
    let (status, body) = api.get("/api/unknown").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.unwrap()["error"].is_string());
}

#[tokio::test]
async fn transaction_payload_rejects_unknown_fields() {
    let api = Api::new().await;
    let wallet = api.account("Wallet", "wallet").await;
    let payee = api.account("Padaria", "external").await;

    // Legacy per-leg category_id must be rejected, not silently dropped.
    let legacy_leg = json!({
        "date": "2026-01-10",
        "description": "Bread",
        "legs": [
            { "account_id": wallet, "amount_cents": -500, "category_id": 1 },
            { "account_id": payee, "amount_cents": 500 },
        ],
    });
    let (status, _) = api.post("/api/transactions", legacy_leg).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let extra_top_level = json!({
        "date": "2026-01-10",
        "description": "Bread",
        "memo": "unknown field",
        "legs": [
            { "account_id": wallet, "amount_cents": -500 },
            { "account_id": payee, "amount_cents": 500 },
        ],
    });
    let (status, _) = api.post("/api/transactions", extra_top_level).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
