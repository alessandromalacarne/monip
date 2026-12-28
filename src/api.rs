use std::path::Path;
use std::sync::Arc;

use axum::extract::{FromRequest, Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use serde::de::DeserializeOwned;
use tower_http::services::{ServeDir, ServeFile};

use crate::account::AccountStore;
use crate::category::CategoryStore;
use crate::dashboard::{DashboardState, router as dashboard_router};
use crate::error::AppError;
use crate::payment_method::{
    PaymentMethodState, PaymentMethodStore, router as payment_method_router,
};
#[cfg(feature = "pluggy")]
use crate::sync::{PluggySync, router as sync_router};
use crate::transaction::TransactionStore;
use crate::{account, category, transaction};

#[derive(Clone)]
pub struct AppState {
    accounts: Arc<dyn AccountStore>,
    categories: Arc<dyn CategoryStore>,
    transactions: Arc<dyn TransactionStore>,
    payment_methods: Arc<dyn PaymentMethodStore>,
    token: Arc<String>,
    web_dir: String,
    #[cfg(feature = "pluggy")]
    pluggy_sync: Option<Arc<PluggySync>>,
}

impl AppState {
    pub fn new(
        accounts: Arc<dyn AccountStore>,
        categories: Arc<dyn CategoryStore>,
        transactions: Arc<dyn TransactionStore>,
        payment_methods: Arc<dyn PaymentMethodStore>,
        token: String,
    ) -> Self {
        Self {
            accounts,
            categories,
            transactions,
            payment_methods,
            token: Arc::new(token),
            web_dir: "web/dist".to_string(),
            #[cfg(feature = "pluggy")]
            pluggy_sync: None,
        }
    }

    pub fn with_web_dir(mut self, web_dir: String) -> Self {
        self.web_dir = web_dir;
        self
    }

    #[cfg(feature = "pluggy")]
    pub fn with_pluggy_sync(mut self, pluggy_sync: Option<Arc<PluggySync>>) -> Self {
        self.pluggy_sync = pluggy_sync;
        self
    }
}

pub(crate) struct ApiJson<T>(pub(crate) T);

impl<T, S> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let Json(value) = Json::<T>::from_request(request, state)
            .await
            .map_err(|rejection| AppError::validation(rejection.body_text()))?;
        Ok(Self(value))
    }
}

/// A fetched record as JSON, or the resource's 404.
pub(crate) fn found<T>(value: Option<T>, message: String) -> Result<Json<T>, AppError> {
    value.map(Json).ok_or_else(|| AppError::not_found(message))
}

/// A deletion's 204, or the resource's 404 when nothing was deleted.
pub(crate) fn deleted(was_deleted: bool, message: String) -> Result<StatusCode, AppError> {
    if was_deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found(message))
    }
}

pub fn router(state: AppState) -> Router {
    let web_dir = state.web_dir.clone();
    #[allow(unused_mut)] // only mutated when the pluggy feature merges its routes below
    let mut api_routes = Router::new()
        .merge(account::router(state.accounts.clone()))
        .merge(category::router(state.categories.clone()))
        .merge(transaction::router(state.transactions.clone()))
        .merge(payment_method_router(PaymentMethodState {
            payment_methods: state.payment_methods.clone(),
            accounts: state.accounts.clone(),
        }))
        .merge(dashboard_router(DashboardState {
            accounts: state.accounts.clone(),
            categories: state.categories.clone(),
            transactions: state.transactions.clone(),
        }))
        .route("/features", get(features));
    #[cfg(feature = "pluggy")]
    {
        api_routes = api_routes.merge(sync_router(state.pluggy_sync.clone()));
    }
    let api_routes = api_routes
        // Unknown /api/* paths get a JSON 404 here instead of falling
        // through to the SPA shell below (issue #8). The fallback is not
        // wrapped by the auth layer added next: unknown paths have no
        // route to protect and always answer 404, while known routes
        // still require the token.
        .fallback(api_not_found)
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    let mut app = Router::new()
        .route("/health", get(health))
        .nest("/api", api_routes);

    let index = Path::new(&web_dir).join("index.html");
    if index.is_file() {
        let serve = ServeDir::new(web_dir).fallback(ServeFile::new(index));
        app = app.fallback_service(serve);
    }

    app
}

async fn require_auth(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let provided = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        // Case-sensitive on purpose: only the exact "Bearer " scheme is accepted.
        .and_then(|value| value.strip_prefix("Bearer "));
    match provided {
        Some(token) if token == state.token.as_str() => Ok(next.run(request).await),
        _ => Err(AppError::Unauthorized),
    }
}

async fn api_not_found() -> Result<(), AppError> {
    Err(AppError::not_found("route not found"))
}

async fn features() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "pluggy": cfg!(feature = "pluggy") }))
}

async fn health() -> Json<serde_json::Value> {
    Json(serde_json::json!({ "status": "ok" }))
}
