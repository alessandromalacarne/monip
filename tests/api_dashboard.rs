mod common;

use axum::http::StatusCode;
use common::{Api, categorized_transaction_body, transaction_body};
use serde_json::{Value, json};

struct DashboardAccounts {
    checking: i64,
    card: i64,
    payee: i64,
    opening: i64,
    food: i64,
}

async fn dashboard_accounts(api: &Api) -> DashboardAccounts {
    DashboardAccounts {
        checking: api.account("Checking", "wallet").await,
        card: api.account("Card", "wallet").await,
        payee: api.account("Padaria", "external").await,
        opening: api.account("Opening balances", "equity").await,
        food: api.category("Food").await,
    }
}

async fn seeded_dashboard_api() -> Api {
    let api = Api::new().await;
    let accounts = dashboard_accounts(&api).await;
    post_opening_balance(&api, accounts.checking, accounts.opening).await;
    post_card_expense(&api, accounts.card, accounts.payee, accounts.food).await;
    post_february_expense(&api, accounts.checking, accounts.payee).await;
    api
}

async fn post_opening_balance(api: &Api, checking: i64, opening: i64) {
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
}

async fn post_card_expense(api: &Api, card: i64, payee: i64, food: i64) {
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
}

async fn post_february_expense(api: &Api, checking: i64, payee: i64) {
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
}

#[tokio::test]
async fn dashboard_balances_and_net_worth() {
    let api = seeded_dashboard_api().await;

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
}

#[tokio::test]
async fn dashboard_accounts_carry_their_savings_parent() {
    let api = Api::new().await;
    let wallet = api.account("Checking", "wallet").await;
    let (status, savings) = api
        .post(
            "/api/accounts",
            json!({ "name": "Emergency fund", "kind": "savings", "parent_account_id": wallet }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{savings:?}");

    let (status, dashboard) = api.get("/api/dashboard").await;
    assert_eq!(status, StatusCode::OK);
    let accounts = dashboard.unwrap()["accounts"].as_array().unwrap().clone();
    let by_name = |name: &str| {
        accounts
            .iter()
            .find(|account| account["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(by_name("Checking")["parent_account_id"], Value::Null);
    assert_eq!(
        by_name("Emergency fund")["parent_account_id"],
        json!(wallet)
    );
}

#[tokio::test]
async fn dashboard_category_totals_and_date_range() {
    let api = seeded_dashboard_api().await;

    let (status, dashboard) = api.get("/api/dashboard").await;
    assert_eq!(status, StatusCode::OK);
    let dashboard = dashboard.unwrap();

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

fn category_total(totals: &[Value], name: &str) -> i64 {
    totals
        .iter()
        .find(|total| total["category"]["name"] == name)
        .unwrap()["amount_cents"]
        .as_i64()
        .unwrap()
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
    assert_eq!(category_total(&totals, "Food"), -6_000);
    assert_eq!(category_total(&totals, "Salary"), 300_000);
    assert_eq!(category_total(&totals, "Internal"), 0);
    assert_eq!(category_total(&totals, "External only"), 0);
}
