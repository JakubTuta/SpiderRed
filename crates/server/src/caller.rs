//! Who sent a request, and may they change what is blocked (ADR-030).
//!
//! The token (ADR-019) says the sender is a program of the signed-in user. It does not say that
//! the user is an administrator. For that the service asks Windows about the connection itself.

use std::convert::Infallible;
use std::net::SocketAddr;

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use spiderred_core::host::ServiceHost;
use spiderred_core::net_source::CallerRights;

use crate::error::ApiError;
use crate::state::AppState;

/// The rights of whoever sent the request. Never refuses a request: a handler that changes
/// something asks [`Caller::require_admin`].
pub(crate) struct Caller {
    rights: CallerRights,
}

impl Caller {
    /// The sender is a Windows administrator.
    pub(crate) fn can_change(&self) -> bool {
        self.rights == CallerRights::Administrator
    }

    /// Lets a change through only when blocking works here and the sender is an administrator.
    /// Refusing never cuts anyone's internet, so every doubt is a refusal. Hands back what only
    /// the service has.
    pub(crate) fn require_admin<'a>(
        &self,
        state: &'a AppState,
    ) -> Result<&'a ServiceHost, ApiError> {
        let Some(service) = &state.service else {
            return Err(ApiError::blocking_needs_service());
        };
        if self.can_change() {
            Ok(service)
        } else {
            Err(ApiError::needs_admin())
        }
    }
}

impl FromRequestParts<AppState> for Caller {
    type Rejection = Infallible;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(Self {
            rights: rights_of(parts, state).await,
        })
    }
}

async fn rights_of(parts: &mut Parts, state: &AppState) -> CallerRights {
    // Only the service can tell: the app's own backend runs as the user and blocks nothing.
    let Some(service) = &state.service else {
        return CallerRights::Unknown;
    };
    // The address the connection came from. Without it nobody is trusted. The extractor also
    // finds the address a test layer sets (`MockConnectInfo`).
    let Ok(ConnectInfo(peer)) = ConnectInfo::<SocketAddr>::from_request_parts(parts, &()).await
    else {
        return CallerRights::Unknown;
    };
    let callers = std::sync::Arc::clone(&service.callers);
    let server = state.local_addr;
    match tokio::task::spawn_blocking(move || callers.caller_rights(peer, server)).await {
        Ok(Ok(rights)) => rights,
        Ok(Err(error)) => {
            tracing::warn!(%error, "could not tell who sent a request");
            CallerRights::Unknown
        }
        Err(error) => {
            tracing::warn!(%error, "the check of a request's sender failed");
            CallerRights::Unknown
        }
    }
}
