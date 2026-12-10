//! API errors, rendered as RFC 9457 `application/problem+json`.

use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{FromRequest, Request};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use spiderred_core::api::Problem;
use spiderred_core::control::rules::RuleError;
use spiderred_core::model::DeviceNameError;
use spiderred_store::StoreError;

/// An error that becomes an HTTP problem response.
#[derive(Debug)]
pub(crate) struct ApiError {
    status: StatusCode,
    kind: &'static str,
    title: &'static str,
    detail: String,
}

impl ApiError {
    pub(crate) fn not_found(detail: &str) -> Self {
        Self::new(StatusCode::NOT_FOUND, "about:blank", "Not found", detail)
    }

    pub(crate) fn method_not_allowed() -> Self {
        Self::new(
            StatusCode::METHOD_NOT_ALLOWED,
            "about:blank",
            "Method not allowed",
            "This address does not support that action.",
        )
    }

    /// The request has no token, or the wrong one (ADR-019).
    pub(crate) fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "about:blank",
            "Not signed in",
            "SpiderRed could not confirm this request. Please restart SpiderRed.",
        )
    }

    pub(crate) fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "about:blank",
            "Forbidden",
            "This request is not allowed.",
        )
    }

    pub(crate) fn bad_request(detail: &str) -> Self {
        Self::new(
            StatusCode::BAD_REQUEST,
            "about:blank",
            "Bad request",
            detail,
        )
    }

    /// The request is well formed but asks for something that cannot be done.
    pub(crate) fn cannot_merge(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:cannot-merge",
            "These devices cannot be merged",
            detail,
        )
    }

    /// A search cannot start now, for a reason the person can change (ADR-044).
    pub(crate) fn cannot_search(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:cannot-search",
            "SpiderRed cannot search now",
            detail,
        )
    }

    /// A search was asked for less than a minute ago (ADR-044).
    pub(crate) fn searched_just_now(seconds: i64) -> Self {
        Self::new(
            StatusCode::TOO_MANY_REQUESTS,
            "urn:spiderred:problem:too-soon",
            "A search just started",
            &format!(
                "A search was started a moment ago. You can search again in {seconds} seconds."
            ),
        )
    }

    /// The DNS sensor needs the background helper, and this backend is not it (ADR-027).
    pub(crate) fn needs_service() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:needs-service",
            "The background helper is needed",
            "The home name server only works while the SpiderRed background helper runs. \
             Install SpiderRed with its installer to use it.",
        )
    }

    /// Blocking needs the background helper, and this backend is not it (ADR-030).
    pub(crate) fn blocking_needs_service() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:needs-service",
            "The background helper is needed",
            "Blocking only works while the SpiderRed background helper runs. Install SpiderRed with its installer to use it.",
        )
    }

    /// The router connector needs the background helper, and this backend is not it (ADR-035).
    pub(crate) fn router_needs_service() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:needs-service",
            "The background helper is needed",
            "Reading your router only works while the SpiderRed background helper runs. Install SpiderRed with its installer to use it.",
        )
    }

    /// The router did not answer, or answered with something SpiderRed cannot read.
    pub(crate) fn router_unreachable(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:router-unreachable",
            "SpiderRed could not read the router",
            detail,
        )
    }

    /// The router of this network did not answer, so SpiderRed cannot tell which network it is.
    pub(crate) fn network_unknown() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:network-unknown",
            "SpiderRed cannot tell which network this is",
            "Your router did not answer. Check that this PC is connected, then try again.",
        )
    }

    /// The router said no to the user name or the password.
    pub(crate) fn router_refused() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:router-refused",
            "The router said no",
            "The router did not accept that user name and password. Nothing was saved.",
        )
    }

    /// Only a Windows administrator may change what is blocked.
    pub(crate) fn needs_admin() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "urn:spiderred:problem:needs-admin",
            "An administrator is needed",
            "Only a Windows administrator can change what SpiderRed blocks. Sign in with an administrator account, or ask one to do it.",
        )
    }

    /// The program or the name must never be blocked.
    pub(crate) fn protected(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:protected",
            "SpiderRed will not block this",
            detail,
        )
    }

    /// A rule that cannot be made as asked.
    pub(crate) fn invalid_rule(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:invalid-rule",
            "That rule cannot be made",
            detail,
        )
    }

    /// There are as many rules as are allowed.
    pub(crate) fn too_many_rules(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:too-many-rules",
            "There are too many rules",
            detail,
        )
    }

    /// A change that cannot be taken back.
    pub(crate) fn cannot_undo() -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:cannot-undo",
            "That cannot be undone",
            "This change cannot be undone, because the rule it touched has changed since. Make the rule again by hand.",
        )
    }

    /// The body of a request is bigger than the route takes.
    pub(crate) fn payload_too_large(detail: &str) -> Self {
        Self::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "about:blank",
            "Too big",
            detail,
        )
    }

    /// A setting was given a value that is not one of its choices.
    pub(crate) fn invalid_setting(detail: &str) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:invalid-setting",
            "That choice cannot be used",
            detail,
        )
    }

    pub(crate) fn internal() -> Self {
        Self::new(
            StatusCode::INTERNAL_SERVER_ERROR,
            "about:blank",
            "Something went wrong",
            "SpiderRed hit a problem. Please try again.",
        )
    }

    fn new(status: StatusCode, kind: &'static str, title: &'static str, detail: &str) -> Self {
        Self {
            status,
            kind,
            title,
            detail: detail.to_owned(),
        }
    }
}

impl From<RuleError> for ApiError {
    fn from(error: RuleError) -> Self {
        let detail = error.detail();
        match error {
            RuleError::Protected(_) | RuleError::NeverBlocked(_) => Self::protected(&detail),
            RuleError::TooManyRules
            | RuleError::TooManyProgramRules
            | RuleError::TooManyDeviceRules => Self::too_many_rules(&detail),
            _ => Self::invalid_rule(&detail),
        }
    }
}

impl From<DeviceNameError> for ApiError {
    fn from(error: DeviceNameError) -> Self {
        let detail = match error {
            DeviceNameError::Empty => "Please type a name.",
            DeviceNameError::TooLong => "Please use 64 characters or fewer.",
            DeviceNameError::InvalidCharacters => {
                "Please use letters, numbers and punctuation only."
            }
        };
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "urn:spiderred:problem:invalid-device-name",
            "That name cannot be used",
            detail,
        )
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        // The cause is logged for the developer and never sent to the client.
        tracing::error!(%error, "database error while serving a request");
        Self::internal()
    }
}

impl From<PathRejection> for ApiError {
    fn from(_: PathRejection) -> Self {
        Self::bad_request("The address contains an invalid id.")
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let problem = Problem {
            kind: self.kind.to_owned(),
            title: self.title.to_owned(),
            status: self.status.as_u16(),
            detail: self.detail,
        };
        let body = serde_json::to_vec(&problem).unwrap_or_default();
        let mut response = (self.status, body).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/problem+json"),
        );
        response
    }
}

/// `Json` extractor whose failures are problem responses instead of plain text.
pub(crate) struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    axum::Json<T>: FromRequest<S, Rejection = JsonRejection>,
{
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(request, state).await {
            Ok(axum::Json(value)) => Ok(Self(value)),
            Err(JsonRejection::MissingJsonContentType(_)) => Err(ApiError::new(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "about:blank",
                "Unsupported media type",
                "Send the request as JSON.",
            )),
            Err(JsonRejection::JsonDataError(_)) => Err(ApiError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "about:blank",
                "Invalid request",
                "The request does not have the expected fields.",
            )),
            Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(
                ApiError::payload_too_large("The request is bigger than this route takes."),
            ),
            Err(_) => Err(ApiError::bad_request("The request is not valid JSON.")),
        }
    }
}
