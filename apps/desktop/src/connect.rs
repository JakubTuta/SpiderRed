//! Finding the backend service and talking to it over loopback HTTP (ADR-020).

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use reqwest::Method;
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint, data_dir_beside};

/// How long the service gets to answer the "are you there" question.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(1);

/// The most bytes read from the body of one answer.
const MAX_ANSWER: usize = 128 * 1024;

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

/// What a backend answered.
#[derive(Debug)]
pub(crate) struct Answer {
    /// The status code, for example 200.
    pub(crate) status: u16,
    /// The body, at most [`MAX_ANSWER`] bytes.
    pub(crate) body: Vec<u8>,
}

impl Answer {
    /// The body as text, with anything that is not UTF-8 replaced.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// The one HTTP client for talking to a backend. It sends the token, so it never uses a proxy
/// (whatever the PC's settings say) and never follows a redirect to another address.
fn client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .redirect(reqwest::redirect::Policy::none())
                .user_agent("SpiderRed")
                .build()
                .inspect_err(|error| tracing::error!(%error, "could not make an HTTP client"))
                .ok()
        })
        .as_ref()
}

/// Asks the backend for `path`. `None` when it does not answer in time or answers nonsense.
pub(crate) async fn get(connection: &Connection, path: &str, wait: Duration) -> Option<Answer> {
    exchange(connection, Method::GET, path, None, wait).await
}

/// Sends `json` to `path` with `method`. `None` when the backend does not answer in time or
/// answers nonsense.
pub(crate) async fn send(
    connection: &Connection,
    method: Method,
    path: &str,
    json: &str,
    wait: Duration,
) -> Option<Answer> {
    let body = Body {
        content_type: "application/json",
        bytes: json.as_bytes().to_vec(),
    };
    exchange(connection, method, path, Some(body), wait).await
}

/// Posts `text` to `path` as plain text, the way the copy of a block list goes to the service
/// (ADR-033). `None` when the backend does not answer in time or answers nonsense.
pub(crate) async fn send_text(
    connection: &Connection,
    path: &str,
    text: &[u8],
    wait: Duration,
) -> Option<Answer> {
    let body = Body {
        content_type: "text/plain; charset=utf-8",
        bytes: text.to_vec(),
    };
    exchange(connection, Method::POST, path, Some(body), wait).await
}

struct Body {
    content_type: &'static str,
    bytes: Vec<u8>,
}

/// Sends one request to the backend at `127.0.0.1` and reads the answer, all within `wait`. The
/// token goes only to the loopback address of the connection.
async fn exchange(
    connection: &Connection,
    method: Method,
    path: &str,
    body: Option<Body>,
    wait: Duration,
) -> Option<Answer> {
    let mut request = client()?
        .request(method, format!("{}{path}", connection.base_url()))
        .bearer_auth(connection.token.as_str())
        .header(reqwest::header::ACCEPT, "application/json")
        .timeout(wait);
    if let Some(body) = body {
        request = request
            .header(reqwest::header::CONTENT_TYPE, body.content_type)
            .body(body.bytes);
    }
    let mut response = request.send().await.ok()?;
    let status = response.status().as_u16();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if body.len() + chunk.len() > MAX_ANSWER {
            return None;
        }
        body.extend_from_slice(&chunk);
    }
    Some(Answer { status, body })
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use spiderred_core::fake::FakeNetSource;
    use spiderred_server::{App, ServerConfig};
    use spiderred_store::Store;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
            Method::PATCH,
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

    /// A server that answers every connection with `reply`, whatever it is asked, and counts
    /// the connections.
    async fn raw_server(reply: Vec<u8>) -> (u16, Arc<AtomicUsize>) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let connections = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&connections);
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                counted.fetch_add(1, Ordering::SeqCst);
                let reply = reply.clone();
                tokio::spawn(async move {
                    let mut request = [0u8; 4096];
                    let _ = stream.read(&mut request).await;
                    let _ = stream.write_all(&reply).await;
                    let _ = stream.shutdown().await;
                });
            }
        });
        (port, connections)
    }

    fn connection_to(port: u16) -> Connection {
        Connection {
            port,
            token: ApiToken::generate().unwrap(),
        }
    }

    #[tokio::test]
    async fn does_not_follow_a_redirect_with_the_token() {
        let (elsewhere, visits) =
            raw_server(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_vec()).await;
        let redirect = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{elsewhere}/\r\nContent-Length: 0\r\n\r\n"
        );
        let (port, _) = raw_server(redirect.into_bytes()).await;

        let answer = get(
            &connection_to(port),
            "/api/v1/health",
            Duration::from_secs(2),
        )
        .await
        .unwrap();

        assert_eq!(answer.status, 302);
        assert_eq!(
            visits.load(Ordering::SeqCst),
            0,
            "the redirect was followed"
        );
    }

    #[tokio::test]
    async fn gives_up_on_an_answer_that_is_too_big() {
        let body = "x".repeat(MAX_ANSWER + 1);
        let reply = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (port, _) = raw_server(reply.into_bytes()).await;

        assert!(
            get(
                &connection_to(port),
                "/api/v1/alerts",
                Duration::from_secs(2)
            )
            .await
            .is_none()
        );
    }

    #[tokio::test]
    async fn gives_up_on_an_answer_that_is_not_http() {
        let (port, _) = raw_server(b"hello".to_vec()).await;

        assert!(
            get(
                &connection_to(port),
                "/api/v1/health",
                Duration::from_secs(2)
            )
            .await
            .is_none()
        );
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
