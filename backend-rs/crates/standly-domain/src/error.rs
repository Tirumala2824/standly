use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ErrorEnvelope {
    pub detail: String,
    pub code: String,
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
    pub fn status_code_and_name(&self) -> (u16, &'static str, String) {
        match self {
            AppError::BadRequest(m) => (400, "bad_request", m.clone()),
            AppError::Unauthorized(m) => (401, "unauthorized", m.clone()),
            AppError::Forbidden(m) => (403, "forbidden", m.clone()),
            AppError::NotFound(m) => (404, "not_found", m.clone()),
            AppError::Conflict(m) => (409, "conflict", m.clone()),
            AppError::Unprocessable(m) => (422, "validation_error", m.clone()),
            AppError::TooManyRequests(m) => (429, "rate_limited", m.clone()),
            AppError::BadGateway(m) => (502, "upstream_error", m.clone()),
            AppError::ServiceUnavailable(m) => (503, "service_unavailable", m.clone()),
            AppError::Internal(_) => (500, "internal_error", "Internal server error".to_string()),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_envelope_preserves_wire_format() {
        let env = ErrorEnvelope {
            detail: "not found".into(),
            code: "not_found".into(),
        };
        let v = serde_json::to_value(&env).unwrap();
        assert_eq!(v["detail"], "not found");
        assert_eq!(v["code"], "not_found");
    }

    #[test]
    fn internal_error_masks_detail() {
        let err = AppError::Internal("db password leak".into());
        let (status, code, detail) = err.status_code_and_name();
        assert_eq!(status, 500);
        assert_eq!(code, "internal_error");
        assert_eq!(detail, "Internal server error");
    }
}
