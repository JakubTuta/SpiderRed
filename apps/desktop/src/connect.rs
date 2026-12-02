//! Finding the backend service and talking to it over loopback HTTP (ADR-020).

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::Duration;

use spiderred_core::lan::http::{HttpUrl, Response, authorized_get_request, parse_response};
use spiderred_server::{ApiToken, ENDPOINT_FILE, Endpoint};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// How long the service gets to answer the "are you there" question.
const HEALTH_TIMEOUT: Duration = Duration::from_secs(1);

/// The most bytes read from one answer: the head plus the largest body we accept.
const MAX_ANSWER: u64 = 128 * 1024;

/// Where a backend listens and the token it expects.
#[derive(Clone)]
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

/// Where the service writes its `endpoint.json`: `%ProgramData%\SpiderRed`.
fn service_endpoint_path() -> Option<PathBuf> {
    let base = std::env::var_os("ProgramData")?;
    Some(PathBuf::from(base).join("SpiderRed").join(ENDPOINT_FILE))
}

/// The backend service, if it is installed and answering.
pub(crate) async fn find_service() -> Option<Connection> {
    let text = tokio::fs::read_to_string(service_endpoint_path()?)
        .await
        .ok()?;
    let connection = Connection::from(Endpoint::from_json(&text).ok()?);
    let answer = get(&connection, "/api/v1/health", HEALTH_TIMEOUT).await?;
    (answer.status == 200).then_some(connection)
}

/// Asks the backend for `path`. `None` when it does not answer in time or answers nonsense.
pub(crate) async fn get(connection: &Connection, path: &str, wait: Duration) -> Option<Response> {
    let url = HttpUrl {
        host: Ipv4Addr::LOCALHOST,
        port: connection.port,
        path: path.to_owned(),
    };
    let request = authorized_get_request(&url, connection.token.as_str());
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
