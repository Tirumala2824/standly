use axum::{async_trait, extract::FromRequestParts, http::request::Parts};
use std::ops::Deref;

pub use standly_domain::{
    AuthUser, DirectoryResult, DirectoryUser, HiddenRoleSummary, PermissionDef, ResolvedRole,
    RoleCoverageRow,
};
pub use standly_storage::rbac::{
    build_directory, create_role, delete_role, list_permissions, parse_team, resolve_all_roles,
    resolve_role, seed_rbac_defaults, validate_role_creation, validate_role_deletion,
    DEFAULT_DEMO_ACCOUNTS, DEFAULT_PERMISSIONS, DEFAULT_ROLES, DEFAULT_ROLE_RULES,
};

use crate::auth::sessions;
use crate::error::{ApiError, AppError};
use crate::state::AppState;

#[derive(Debug, Clone)]
pub struct ApiAuthUser(pub AuthUser);

impl Deref for ApiAuthUser {
    type Target = AuthUser;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

#[async_trait]
impl FromRequestParts<AppState> for ApiAuthUser {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let raw_token = sessions::extract_cookie(&parts.headers, sessions::SESSION_COOKIE)
            .or_else(|| sessions::extract_bearer_token(&parts.headers))
            .ok_or_else(|| ApiError(AppError::Unauthorized("Authentication required".into())))?;

        let user = sessions::authenticate_token(&state.pool, &raw_token)
            .await
            .map_err(ApiError)?;
        Ok(ApiAuthUser(user))
    }
}
