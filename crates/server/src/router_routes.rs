//! `/api/v1/router`: connect a router so SpiderRed can read its list of devices (ADR-035).
//!
//! Reading the state is open. Connecting and forgetting need a Windows administrator and the
//! background helper. The password goes in once and is never sent back, logged or shown.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use spiderred_core::api::{ConnectRouterRequest, ConnectorKind, RouterState, RouterStatus};
use spiderred_core::host::ServiceHost;
use spiderred_core::live::Resource;
use spiderred_core::model::MacAddress;
use spiderred_core::net_source::SecretBox;
use spiderred_core::router;
use spiderred_store::Store;

use crate::blocking::with_store;
use crate::caller::Caller;
use crate::error::{ApiError, ApiJson};
use crate::router::{Outcome, RouterRuntime, ask, find_gateway};
use crate::state::AppState;

/// The longest user name and password the routes take.
const MAX_USER_CHARS: usize = 64;
const MAX_PASSWORD_CHARS: usize = 128;

pub(crate) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/router", get(read).delete(forget))
        .route("/api/v1/router/connect", post(connect))
}

/// How the connector is doing. Never holds the password.
async fn read(
    State(state): State<AppState>,
    caller: Caller,
) -> Result<Json<RouterStatus>, ApiError> {
    status(&state, &caller).await.map(Json)
}

/// Tries the user name and password once, and keeps them only if the router accepted them.
async fn connect(
    State(state): State<AppState>,
    caller: Caller,
    ApiJson(request): ApiJson<ConnectRouterRequest>,
) -> Result<Json<RouterStatus>, ApiError> {
    let service = require_admin(&state, &caller)?;
    let ConnectRouterRequest {
        connector,
        user,
        password,
    } = request;
    let user = user.trim().to_owned();
    if user.is_empty()
        || user.chars().count() > MAX_USER_CHARS
        || user.chars().any(char::is_control)
    {
        return Err(ApiError::invalid_setting(
            "Please type the user name of the router.",
        ));
    }
    if password.is_empty()
        || password.chars().count() > MAX_PASSWORD_CHARS
        || password.chars().any(char::is_control)
    {
        return Err(ApiError::invalid_setting(
            "Please type the password of the router.",
        ));
    }

    let attempt = try_once(&state, &service.secrets, connector, user.clone(), password).await;
    let (mac, sealed, count) = match attempt {
        Attempt::Worked { mac, sealed, count } => (mac, sealed, count),
        Attempt::Failed(Outcome::Refused) => return Err(ApiError::router_refused()),
        Attempt::Failed(Outcome::NotWorking) => {
            return Err(ApiError::router_unreachable(
                "The router answered, but SpiderRed could not read the answer. Is this the right kind of router?",
            ));
        }
        Attempt::Failed(_) => {
            return Err(ApiError::router_unreachable(
                "SpiderRed could not reach the router. Many routers keep this closed, and some internet providers lock it.",
            ));
        }
        Attempt::CannotKeep => {
            return Err(ApiError::router_unreachable(
                "Windows would not let SpiderRed keep the password safe, so nothing was saved.",
            ));
        }
    };

    let now = state.clock.now();
    with_store(&state.store, move |store| {
        store.save_router_connection(connector, mac, &user, &sealed, now)
    })
    .await?;
    state.router.set(RouterRuntime {
        state: RouterState::Working,
        last_read_at: Some(now),
        device_count: count,
    });
    let _ = state.events.send(Resource::Router);
    // The poller reads again at once and hands the list to the monitor.
    state.router.wake.notify_one();
    status(&state, &caller).await.map(Json)
}

/// Forgets the router: the password and the names it gave.
async fn forget(State(state): State<AppState>, caller: Caller) -> Result<StatusCode, ApiError> {
    require_admin(&state, &caller)?;
    with_store(&state.store, Store::forget_router).await?;
    state.router.set(RouterRuntime {
        state: RouterState::NotConnected,
        last_read_at: None,
        device_count: 0,
    });
    let _ = state.events.send(Resource::Router);
    state.router.wake.notify_one();
    // The names the router gave are gone from the database: show the devices as they are now.
    state.refresh.notify_one();
    Ok(StatusCode::NO_CONTENT)
}

fn require_admin<'a>(state: &'a AppState, caller: &Caller) -> Result<&'a ServiceHost, ApiError> {
    if state.service.is_none() {
        return Err(ApiError::router_needs_service());
    }
    caller.require_admin(state)
}

/// What came of the one try that connecting makes.
enum Attempt {
    /// The router accepted it. The password is sealed and ready to keep.
    Worked {
        mac: MacAddress,
        sealed: Vec<u8>,
        count: u32,
    },
    /// The router did not give its list.
    Failed(Outcome),
    /// The router accepted it, but Windows would not seal the password.
    CannotKeep,
}

async fn try_once(
    state: &AppState,
    secrets: &Arc<dyn SecretBox>,
    connector: ConnectorKind,
    user: String,
    password: String,
) -> Attempt {
    let reader = Arc::clone(&state.reader);
    let probe = Arc::clone(&state.probe);
    let secrets = Arc::clone(secrets);
    let result = tokio::task::spawn_blocking(move || {
        let Some(gateway) = find_gateway(reader.as_ref(), probe.as_ref()) else {
            return Attempt::Failed(Outcome::Unreachable);
        };
        match ask(probe.as_ref(), &gateway, connector, &user, &password) {
            Outcome::Hosts(hosts) => match secrets.protect_secret(password.as_bytes()) {
                Ok(sealed) => Attempt::Worked {
                    mac: gateway.mac,
                    sealed,
                    count: u32::try_from(hosts.len()).unwrap_or(u32::MAX),
                },
                Err(error) => {
                    tracing::warn!(%error, "could not seal the password of the router");
                    Attempt::CannotKeep
                }
            },
            other => Attempt::Failed(other),
        }
    })
    .await;
    result.unwrap_or(Attempt::Failed(Outcome::NotWorking))
}

async fn status(state: &AppState, caller: &Caller) -> Result<RouterStatus, ApiError> {
    let connection = with_store(&state.store, Store::router_connection).await?;
    let runtime = state.router.current();
    let live = state.live.borrow().clone();
    let router_in_list = live
        .devices
        .iter()
        .find(|device| device.is_router)
        .and_then(|device| device.mac.parse::<MacAddress>().ok());
    let mac = connection
        .as_ref()
        .map(|connection| connection.router_mac)
        .or(router_in_list);
    let maker = mac.and_then(router::maker);
    let suggested = router::suggest(maker.as_deref());

    let in_service = state.service.is_some();
    let current = match &connection {
        _ if !in_service => RouterState::NeedsService,
        None => RouterState::NotConnected,
        Some(connection) if connection.refused => RouterState::WrongPassword,
        // Connected, and the poller has not read yet.
        Some(_) if runtime.state == RouterState::NotConnected => RouterState::Unreachable,
        Some(_) => runtime.state,
    };
    let reading = connection.is_some() && in_service;
    // A router that works has its password. Its answer then holds nothing that could be it.
    let can_change = in_service && caller.can_change();
    // The usual login is offered to the person who can connect, and to nobody else.
    let wants_login = can_change
        && matches!(
            current,
            RouterState::NotConnected | RouterState::WrongPassword | RouterState::SecretUnreadable
        );
    Ok(RouterStatus {
        maker,
        suggested,
        connector: connection.as_ref().map(|connection| connection.connector),
        state: current,
        last_read_at: runtime.last_read_at.filter(|_| reading),
        device_count: if reading { runtime.device_count } else { 0 },
        user_hint: suggested
            .filter(|_| wants_login)
            .map(|kind| router::default_user(kind).to_owned()),
        password_hint: suggested
            .zip(mac)
            .filter(|_| wants_login)
            .and_then(|(kind, mac)| router::password_hint(kind, mac)),
        can_change,
    })
}
