pub mod accounts;
pub mod actions;
pub mod calls;
pub mod commitments;
pub mod db;
pub mod employees;
pub mod insights;
pub mod insights_builder;
pub mod maintenance;
pub mod me;
pub mod password;
pub mod promises;
pub mod rbac;
pub mod rbac_defaults;
pub mod rbac_directory;
pub mod reports;
pub mod seed;
pub mod sessions;
pub mod updates;
pub mod webhooks;

use standly_domain::AppError;

pub fn map_sqlx_err(err: sqlx::Error) -> AppError {
    match &err {
        sqlx::Error::RowNotFound => AppError::NotFound("record not found".into()),
        sqlx::Error::Database(db_err) if db_err.is_unique_violation() => {
            AppError::Conflict("record already exists".into())
        }
        _ => AppError::Internal(err.to_string()),
    }
}
