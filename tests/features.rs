mod common;

use axum::http::{Method, StatusCode};
#[cfg(not(feature = "pluggy"))]
use serde_json::json;

use common::{Api, TOKEN};

#[tokio::test]
async fn features_endpoint_reports_the_compiled_pluggy_flag() {
    let api = Api::new().await;

    let (status, body) = api
        .send(Method::GET, "/api/features", Some(TOKEN), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body:?}");
    assert_eq!(body.unwrap()["pluggy"], cfg!(feature = "pluggy"));

    #[cfg(not(feature = "pluggy"))]
    {
        let credentials = json!({
            "client_id": "cid",
            "client_secret": "secret",
            "item_id": "item-1",
        });
        let (status, body) = api
            .send(
                Method::POST,
                "/api/pluggy/accounts",
                Some(TOKEN),
                Some(json!({ "credentials": credentials.clone() })),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body:?}");

        let (status, body) = api
            .send(
                Method::POST,
                "/api/pluggy/sync",
                Some(TOKEN),
                Some(json!({
                    "credentials": credentials,
                    "wallet_account_id": 1,
                    "pluggy_account_id": "acc-1",
                })),
            )
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{body:?}");
    }
}
