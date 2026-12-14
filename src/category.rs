use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::api::ApiJson;
use crate::error::{AppError, StoreError};
use crate::validation::normalize_name;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
}

#[async_trait]
pub trait CategoryStore: Send + Sync {
    async fn list_categories(&self) -> Result<Vec<Category>, StoreError>;
    async fn get_category(&self, id: i64) -> Result<Option<Category>, StoreError>;
    async fn create_category(&self, name: &str) -> Result<Category, StoreError>;
    async fn update_category(&self, id: i64, name: &str) -> Result<Option<Category>, StoreError>;
    async fn delete_category(&self, id: i64) -> Result<bool, StoreError>;
}

pub fn router(categories: Arc<dyn CategoryStore>) -> Router {
    Router::new()
        .route("/categories", get(list_categories).post(create_category))
        .route(
            "/categories/{id}",
            get(get_category)
                .put(update_category)
                .delete(delete_category),
        )
        .with_state(categories)
}

#[derive(Deserialize)]
struct CategoryPayload {
    name: String,
}

async fn list_categories(
    State(categories): State<Arc<dyn CategoryStore>>,
) -> Result<Json<Vec<Category>>, AppError> {
    Ok(Json(categories.list_categories().await?))
}

async fn get_category(
    State(categories): State<Arc<dyn CategoryStore>>,
    Path(id): Path<i64>,
) -> Result<Json<Category>, AppError> {
    categories
        .get_category(id)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("category {id} not found")))
}

async fn create_category(
    State(categories): State<Arc<dyn CategoryStore>>,
    ApiJson(payload): ApiJson<CategoryPayload>,
) -> Result<(StatusCode, Json<Category>), AppError> {
    let name = normalize_name("name", &payload.name).map_err(AppError::validation)?;
    let category = categories.create_category(&name).await?;
    Ok((StatusCode::CREATED, Json(category)))
}

async fn update_category(
    State(categories): State<Arc<dyn CategoryStore>>,
    Path(id): Path<i64>,
    ApiJson(payload): ApiJson<CategoryPayload>,
) -> Result<Json<Category>, AppError> {
    let name = normalize_name("name", &payload.name).map_err(AppError::validation)?;
    categories
        .update_category(id, &name)
        .await?
        .map(Json)
        .ok_or_else(|| AppError::not_found(format!("category {id} not found")))
}

async fn delete_category(
    State(categories): State<Arc<dyn CategoryStore>>,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    if categories.delete_category(id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::not_found(format!("category {id} not found")))
    }
}
