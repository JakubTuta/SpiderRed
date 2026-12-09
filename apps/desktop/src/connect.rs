//! Finding the backend service and talking to it over loopback HTTP (ADR-020).

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use spiderred_core::lan::http::{
    HttpUrl, JsonMethod, Response, authorized_get_request, authorized_json_request,
    authorized_text_request, parse_response,
};
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint, data_dir_beside};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// How long the service gets to answer the "are you there" question.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(1);

/// The most bytes read from one answer: the head plus the largest body we accept.
const MAX_ANSWER: u64 = 128 * 1024;

/// Where a backend listens and the token it expects. `Debug` hides the token.
#[derive(Debug, Clone)]
pub(crate) struct Connection {
    pub(crate) port: u16,
    pub(crate) token: ApiToken,
}

impl Connection {
    /// The address of the API, for example `http://127.0.0.1:51234`.
    pub(crate) fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }
}

impl From<Endpoint> for Connection {
    fn from(endpoint: Endpoint) -> Self {
        Self {
            port: endpoint.port,
            token: endpoint.token,
        }
    }
}

/// Where the service writes its `endpoint.json`: in the `data` folder beside this program, because
/// the service is installed in the same folder (ADR-037).
fn service_endpoint_path() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    Some(data_dir_beside(&executable)?.join(ENDPOINT_FILE))
}

/// The backend service, if it is installed and answering.
///
/// `endpoint.json` says where to connect and gives the token. The token is only sent after the
/// program that listens on that port is shown to be the service itself: a file left behind by a
/// crashed service, and a port that another program took since, must never receive it.
pub(crate) async fn find_service() -> Option<Connection> {
    let text = tokio::fs::read_to_string(service_endpoint_path()?)
        .await
        .ok()?;
    let connection = Connection::from(Endpoint::from_json(&text).ok()?);
    if !listener_is_the_service(connection.port).await {
        tracing::warn!("endpoint.json does not lead to the SpiderRed service, so it is not used");
        return None;
    }
    let answer = get(&connection, "/api/v1/health", HEALTH_TIMEOUT).await?;
    (answer.status == 200).then_some(connection)
}

/// Whether the program that listens on `port` is the running `SpiderRed` service.
async fn listener_is_the_service(port: u16) -> bool {
    // These are Windows calls, so they stay off the async threads.
    tokio::task::spawn_blocking(move || {
        let service = spiderred_winnet::service::process_id().ok().flatten();
        let listeners = spiderred_winnet::service::loopback_listener_pids(port);
        is_the_service(&listeners, service)
    })
    .await
    .unwrap_or(false)
}

/// The listeners of a port are the service when there is at least one, and every one of them
/// is the service's own process. Anything else, including a port nobody listens on yet, is not.
fn is_the_service(listeners: &[u32], service: Option<u32>) -> bool {
    service.is_some_and(|service| {
        !listeners.is_empty() && listeners.iter().all(|listener| *listener == service)
    })
}

/// Asks the backend for `path`. `None` when it does not answer in time or answers nonsense.
pub(crate) async fn get(connection: &Connection, path: &str, wait: Duration) -> Option<Response> {
    let url = local_url(connection, path);
    let request = authorized_get_request(&url, connection.token.as_str());
    exchange(&url, request, wait).await
}

/// Sends `json` to `path` with `method`. `None` when the backend does not answer in time or
/// answers nonsense. The token goes only to the loopback address, in one request of ours: no
/// HTTP library, no proxy settings.
pub(crate) async fn send(
    connection: &Connection,
    method: JsonMethod,
    path: &str,
    json: &str,
    wait: Duration,
) -> Option<Response> {
    let url = local_url(connection, path);
    let request = authorized_json_request(method, &url, connection.token.as_str(), json);
    exchange(&url, request, wait).await
}

/// Posts `text` to `path` as plain text, the way the copy of a block list goes to the service
/// (ADR-033). `None` when the backend does not answer in time or answers nonsense. As with
/// [`send`], the token goes only to the loopback address.
pub(crate) async fn send_text(
    connection: &Connection,
    path: &str,
    text: &[u8],
    wait: Duration,
) -> Option<Response> {
    let url = local_url(connection, path);
    let request = authorized_text_request(&url, connection.token.as_str(), text);
    exchange(&url, request, wait).await
}

fn local_url(connection: &Connection, path: &str) -> HttpUrl {
    HttpUrl {
        host: Ipv4Addr::LOCALHOST,
        port: connection.port,
        path: path.to_owned(),
    }
}

/// Sends one request and reads the answer to the end of the connection.
async fn exchange(url: &HttpUrl, request: Vec<u8>, wait: Duration) -> Option<Response> {
    tokio::time::timeout(wait, async {
        let mut stream = TcpStream::connect(url.address()).await.ok()?;
        stream.write_all(&request).await.ok()?;
        // The request asks the server to close the connection, so the answer ends at the close.
        let mut bytes = Vec::new();
        stream.take(MAX_ANSWER).read_to_end(&mut bytes).await.ok()?;
        parse_response(&bytes)
    })
    .await
    .ok()
    .flatten()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use spiderred_core::fake::FakeNetSource;
    use spiderred_server::{App, ServerConfig};
    use spiderred_store::Store;
    use tokio::net::TcpListener;
    use tokio_util::sync::CancellationToken;

    use super::*;

    /// Starts a real server on a free port and returns how to reach it.
    async fn server() -> (Connection, CancellationToken) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token = ApiToken::generate().unwrap();
        let shutdown = CancellationToken::new();
        let app = App::new(
            addr,
            ServerConfig::new(token.clone()),
            Arc::new(FakeNetSource::new()),
            Arc::new(Store::open_in_memory().unwrap()),
            shutdown.clone(),
        )
        .await
        .unwrap();
        tokio::spawn(app.serve(listener));
        let connection = Connection {
            port: addr.port(),
            token,
        };
        (connection, shutdown)
    }

    #[test]
    fn accepts_a_port_that_only_the_service_listens_on() {
        assert!(is_the_service(&[4120], Some(4120)));
    }

    #[test]
    fn refuses_a_port_that_another_program_listens_on() {
        assert!(!is_the_service(&[9001], Some(4120)));
        assert!(!is_the_service(&[4120, 9001], Some(4120)));
    }

    #[test]
    fn refuses_when_nothing_listens_or_the_service_is_not_running() {
        assert!(!is_the_service(&[], Some(4120)));
        assert!(!is_the_service(&[4120], None));
        assert!(!is_the_service(&[], None));
    }

    #[tokio::test]
    async fn reads_an_answer_from_a_real_backend() {
        let (connection, shutdown) = server().await;
        let answer = get(&connection, "/api/v1/alerts", Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(answer.text(), r#"{"items":[]}"#);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn changes_something_with_a_json_body() {
        let (connection, shutdown) = server().await;
        let answer = send(
            &connection,
            JsonMethod::Patch,
            "/api/v1/blocking",
            r#"{"pause":"oneHour"}"#,
            Duration::from_secs(2),
        )
        .await
        .unwrap();
        // The in-process backend cannot block, and says so. The body arrived and was understood.
        assert_eq!(answer.status, 422, "{}", answer.text());
        shutdown.cancel();
    }

    #[tokio::test]
    async fn is_turned_away_with_the_wrong_token() {
        let (connection, shutdown) = server().await;
        let wrong = Connection {
            port: connection.port,
            token: ApiToken::generate().unwrap(),
        };
        let answer = get(&wrong, "/api/v1/health", Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(answer.status, 401);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn gives_up_when_nothing_listens() {
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let connection = Connection {
            port,
            token: ApiToken::generate().unwrap(),
        };
        assert!(
            get(&connection, "/api/v1/health", Duration::from_millis(500))
                .await
                .is_none()
        );
    }
}
