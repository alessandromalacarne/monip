use async_trait::async_trait;
use sqlx::Row;
use sqlx::sqlite::SqliteRow;

use super::{SqliteStore, map_db, now};
use crate::category::{Category, CategoryStore};
use crate::error::StoreError;

fn category_from_row(row: &SqliteRow) -> Result<Category, StoreError> {
    Ok(Category {
        id: row.try_get("id").map_err(map_db)?,
        name: row.try_get("name").map_err(map_db)?,
    })
}

#[async_trait]
impl CategoryStore for SqliteStore {
    async fn list_categories(&self) -> Result<Vec<Category>, StoreError> {
        let rows = sqlx::query("SELECT id, name FROM categories ORDER BY name COLLATE NOCASE, id")
            .fetch_all(&self.pool)
            .await
            .map_err(map_db)?;
        rows.iter().map(category_from_row).collect()
    }

    async fn get_category(&self, id: i64) -> Result<Option<Category>, StoreError> {
        let row = sqlx::query("SELECT id, name FROM categories WHERE id = ?")
            .bind(id)
            .fetch_optional(&self.pool)
            .await
            .map_err(map_db)?;
        row.as_ref().map(category_from_row).transpose()
    }

    async fn create_category(&self, name: &str) -> Result<Category, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE name = ?")
            .bind(name)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count > 0 {
            return Err(StoreError::Conflict(
                "category name already exists".to_string(),
            ));
        }
        let result = sqlx::query("INSERT INTO categories (name, created_at) VALUES (?, ?)")
            .bind(name)
            .bind(now())
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Category {
            id: result.last_insert_rowid(),
            name: name.to_string(),
        })
    }

    async fn update_category(&self, id: i64, name: &str) -> Result<Option<Category>, StoreError> {
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .map_err(map_db)?;
        if count == 0 {
            return Ok(None);
        }
        let duplicate: i64 =
            sqlx::query_scalar("SELECT COUNT(*) FROM categories WHERE name = ? AND id <> ?")
                .bind(name)
                .bind(id)
                .fetch_one(&self.pool)
                .await
                .map_err(map_db)?;
        if duplicate > 0 {
            return Err(StoreError::Conflict(
                "category name already exists".to_string(),
            ));
        }
        sqlx::query("UPDATE categories SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(Some(Category {
            id,
            name: name.to_string(),
        }))
    }

    async fn delete_category(&self, id: i64) -> Result<bool, StoreError> {
        let result = sqlx::query("DELETE FROM categories WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await
            .map_err(map_db)?;
        Ok(result.rows_affected() > 0)
    }
}
