use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

pub use standly_domain::{AppError, ErrorEnvelope};

#[derive(Debug)]
pub struct ApiError(pub AppError);

impl From<AppError> for ApiError {
    fn from(err: AppError) -> Self {
        Self(err)
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(err: sqlx::Error) -> Self {
        Self(standly_storage::map_sqlx_err(err))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        if let AppError::Internal(ref internal_msg) = self.0 {
            tracing::error!(error = %internal_msg, "internal server error");
        }
        let (status_u16, code, detail) = self.0.status_code_and_name();
        let status = StatusCode::from_u16(status_u16).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (
            status,
            Json(ErrorEnvelope {
                detail,
                code: code.to_string(),
            }),
        )
            .into_response()
    }
}

pub type AppResult<T> = Result<T, ApiError>;
