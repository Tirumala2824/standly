use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct ErrorEnvelope {
    pub detail: String,
    pub code: &'static str,
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Unauthorized(String),
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    Conflict(String),
    #[error("{0}")]
    Unprocessable(String),
    #[error("{0}")]
    TooManyRequests(String),
    #[error("{0}")]
    BadGateway(String),
    #[error("{0}")]
    ServiceUnavailable(String),
    #[error("internal server error")]
    Internal(String),
}

impl AppError {
    pub fn status_and_code(&self) -> (StatusCode, &'static str, String) {
        match self {
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", m.clone()),
            AppError::Unauthorized(m) => (StatusCode::UNAUTHORIZED, "unauthorized", m.clone()),
            AppError::Forbidden(m) => (StatusCode::FORBIDDEN, "forbidden", m.clone()),
            AppError::NotFound(m) => (StatusCode::NOT_FOUND, "not_found", m.clone()),
            AppError::Conflict(m) => (StatusCode::CONFLICT, "conflict", m.clone()),
            AppError::Unprocessable(m) => (
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                m.clone(),
            ),
            AppError::TooManyRequests(m) => {
                (StatusCode::TOO_MANY_REQUESTS, "rate_limited", m.clone())
            }
            AppError::BadGateway(m) => (StatusCode::BAD_GATEWAY, "upstream_error", m.clone()),
            AppError::ServiceUnavailable(m) => (
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                m.clone(),
            ),
            AppError::Internal(internal_msg) => {
                tracing::error!(error = %internal_msg, "internal server error");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "Internal server error".to_string(),
                )
            }
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, detail) = self.status_and_code();
        (status, Json(ErrorEnvelope { detail, code })).into_response()
    }
}

impl From<sqlx::Error> for AppError {
    fn from(err: sqlx::Error) -> Self {
        match &err {
            sqlx::Error::RowNotFound => AppError::NotFound("record not found".into()),
            sqlx::Error::Database(db_err) if db_err.is_unique_violation() => {
                AppError::Conflict("record already exists".into())
            }
            _ => AppError::Internal(err.to_string()),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[test]
    fn status_and_code_maps_all_variants() {
        let cases = vec![
            (
                AppError::BadRequest("bad".into()),
                StatusCode::BAD_REQUEST,
                "bad_request",
                "bad",
            ),
            (
                AppError::Unauthorized("unauth".into()),
                StatusCode::UNAUTHORIZED,
                "unauthorized",
                "unauth",
            ),
            (
                AppError::Forbidden("forbid".into()),
                StatusCode::FORBIDDEN,
                "forbidden",
                "forbid",
            ),
            (
                AppError::NotFound("missing".into()),
                StatusCode::NOT_FOUND,
                "not_found",
                "missing",
            ),
            (
                AppError::Conflict("dup".into()),
                StatusCode::CONFLICT,
                "conflict",
                "dup",
            ),
            (
                AppError::Unprocessable("invalid".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "validation_error",
                "invalid",
            ),
            (
                AppError::TooManyRequests("slow down".into()),
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "slow down",
            ),
            (
                AppError::BadGateway("upstream".into()),
                StatusCode::BAD_GATEWAY,
                "upstream_error",
                "upstream",
            ),
            (
                AppError::ServiceUnavailable("down".into()),
                StatusCode::SERVICE_UNAVAILABLE,
                "service_unavailable",
                "down",
            ),
            (
                AppError::Internal("sensitive sqlite detail".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal_error",
                "Internal server error",
            ),
        ];

        for (err, expected_status, expected_code, expected_detail) in cases {
            let (status, code, detail) = err.status_and_code();
            assert_eq!(status, expected_status);
            assert_eq!(code, expected_code);
            assert_eq!(detail, expected_detail);
        }
    }

    #[tokio::test]
    async fn into_response_serializes_error_envelope_and_redacts_internal() {
        let resp = AppError::Internal("db password leak".into()).into_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "internal_error");
        assert_eq!(body["detail"], "Internal server error");
        assert!(!body.to_string().contains("db password leak"));
    }

    #[test]
    fn sqlx_row_not_found_maps_to_not_found() {
        let err: AppError = sqlx::Error::RowNotFound.into();
        let (status, code, _) = err.status_and_code();
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(code, "not_found");
    }
}
