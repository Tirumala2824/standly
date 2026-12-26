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

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::BodyExt;

    #[test]
    fn status_code_and_name_maps_all_variants() {
        let cases = vec![
            (
                AppError::BadRequest("bad".into()),
                400,
                "bad_request",
                "bad",
            ),
            (
                AppError::Unauthorized("unauth".into()),
                401,
                "unauthorized",
                "unauth",
            ),
            (
                AppError::Forbidden("forbid".into()),
                403,
                "forbidden",
                "forbid",
            ),
            (
                AppError::NotFound("missing".into()),
                404,
                "not_found",
                "missing",
            ),
            (AppError::Conflict("dup".into()), 409, "conflict", "dup"),
            (
                AppError::Unprocessable("invalid".into()),
                422,
                "validation_error",
                "invalid",
            ),
            (
                AppError::TooManyRequests("slow down".into()),
                429,
                "rate_limited",
                "slow down",
            ),
            (
                AppError::BadGateway("upstream".into()),
                502,
                "upstream_error",
                "upstream",
            ),
            (
                AppError::ServiceUnavailable("down".into()),
                503,
                "service_unavailable",
                "down",
            ),
            (
                AppError::Internal("sensitive sqlite detail".into()),
                500,
                "internal_error",
                "Internal server error",
            ),
        ];

        for (err, expected_status, expected_code, expected_detail) in cases {
            let (status, code, detail) = err.status_code_and_name();
            assert_eq!(status, expected_status);
            assert_eq!(code, expected_code);
            assert_eq!(detail, expected_detail);
        }
    }

    #[tokio::test]
    async fn into_response_serializes_error_envelope_and_redacts_internal() {
        let resp = ApiError(AppError::Internal("db password leak".into())).into_response();
        assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["code"], "internal_error");
        assert_eq!(body["detail"], "Internal server error");
        assert!(!body.to_string().contains("db password leak"));
    }

    #[test]
    fn sqlx_row_not_found_maps_to_not_found() {
        let err: ApiError = sqlx::Error::RowNotFound.into();
        let (status, code, _) = err.0.status_code_and_name();
        assert_eq!(status, 404);
        assert_eq!(code, "not_found");
    }
}
