//! Downloading the block lists and handing them to the background service (ADR-033).
//!
//! Only this app makes the call, as the signed-in user, and only to the addresses of the fixed
//! catalog in `spiderred-core::blocklists`. The service never calls out (ADR-028). A list that is
//! switched off is never downloaded. A download that fails changes nothing: the service keeps
//! the last good copy.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use jiff::Timestamp;
use spiderred_core::api::{
    BlockList, BlockListList, BlockListProblem, BlockListRefresh, BlockingState, BlockingStatus,
    Problem,
};
use spiderred_core::blocklists::{self, MAX_LIST_BYTES};
use tauri::{AppHandle, Manager};
use tokio_util::sync::CancellationToken;

use crate::backend::Backend;
use crate::connect::{self, Connection};

/// How long after the app starts the first look happens.
const FIRST_LOOK_AFTER: Duration = Duration::from_mins(5);

/// How long to leave between two looks. A download that failed is tried again at the next one.
const LOOK_EVERY: Duration = Duration::from_hours(6);

/// A copy of a list is replaced when it is this many days old.
const REFRESH_AFTER_DAYS: i64 = 7;

/// How long the whole download of one list may take.
const DOWNLOAD_WITHIN: Duration = Duration::from_secs(60);

/// How long the service gets to answer a question.
const ASK_WITHIN: Duration = Duration::from_secs(5);

/// How long the service gets to take a list and read it.
const HAND_OVER_WITHIN: Duration = Duration::from_secs(60);

const NO_HELPER: &str = "Lists need SpiderRed's background helper. It is not running right now.";
const NOT_ADMIN: &str =
    "Lists can only be updated while SpiderRed runs for a Windows administrator.";
const HELPER_SILENT: &str =
    "SpiderRed's background helper did not answer, so the lists were not updated.";
const UNREACHABLE: &str =
    "We could not download the list. Your internet may be down. The last copy stays.";
const BAD_ANSWER: &str = "The website of the list did not give us the list. The last copy stays.";
const TOO_BIG: &str = "The list is bigger than SpiderRed takes, so it was left alone.";
const NOT_TAKEN: &str =
    "The list could not be handed to SpiderRed's background helper. The last copy stays.";

/// What the app knows about the block lists. Kept in Tauri's managed state.
#[derive(Default)]
pub(crate) struct BlockLists {
    inner: Mutex<BlockListRefresh>,
}

impl BlockLists {
    fn lock(&self) -> MutexGuard<'_, BlockListRefresh> {
        // A panic while holding the lock leaves plain data behind, so carry on.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to show the user.
    pub(crate) fn status(&self) -> BlockListRefresh {
        self.lock().clone()
    }

    /// Starts a look. `false` when one is already running.
    fn begin(&self) -> bool {
        let mut inner = self.lock();
        if inner.working {
            return false;
        }
        inner.working = true;
        true
    }

    fn finish(&self, problems: Vec<BlockListProblem>) {
        let mut inner = self.lock();
        inner.working = false;
        inner.last_looked_at = Some(Timestamp::now());
        inner.problems = problems;
    }
}

/// Starts the look every few hours. Stops when the app quits.
pub(crate) fn watch(app: AppHandle, shutdown: CancellationToken) {
    tauri::async_runtime::spawn(async move {
        let mut wait = FIRST_LOOK_AFTER;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => break,
                () = tokio::time::sleep(wait) => {}
            }
            wait = LOOK_EVERY;
            refresh(&app, false).await;
        }
    });
}

/// Updates the lists that are switched on. With `force`, every one of them is downloaded again,
/// because the person pressed **Update now** or just switched a list on. Without it, only the
/// ones that have no copy or whose copy is a week old. Does nothing when a look is running.
pub(crate) async fn refresh(app: &AppHandle, force: bool) -> BlockListRefresh {
    let lists = app.state::<BlockLists>();
    if !lists.begin() {
        return lists.status();
    }
    let problems = match app.state::<Backend>().connection().await {
        Ok(connection) => match download_client(true) {
            Ok(client) => update(&connection, &client, &catalog_url, force, Timestamp::now()).await,
            Err(error) => {
                tracing::warn!(%error, "could not prepare the download of the block lists");
                vec![problem(None, UNREACHABLE)]
            }
        },
        Err(error) => {
            tracing::debug!(error = %format!("{error:#}"), "no backend for the block lists");
            vec![problem(None, NO_HELPER)]
        }
    };
    lists.finish(problems);
    lists.status()
}

/// The address of a list of the catalog. `None` for anything else: the app calls no other
/// address (ADR-033).
fn catalog_url(id: &str) -> Option<String> {
    blocklists::source(id).map(|source| source.url.to_owned())
}

fn problem(id: Option<&str>, message: &str) -> BlockListProblem {
    BlockListProblem {
        id: id.map(str::to_owned),
        message: message.to_owned(),
    }
}

/// Whether a list that is switched on needs a new copy: it has none, or it is a week old.
fn is_due(updated: Option<Timestamp>, now: Timestamp) -> bool {
    updated.is_none_or(|updated| {
        now.as_millisecond()
            .saturating_sub(updated.as_millisecond())
            >= REFRESH_AFTER_DAYS * 86_400_000
    })
}

/// One look: asks the service which lists are on, downloads the ones that are due and hands
/// them over. `url_of` says where a list is. Answers what did not work.
async fn update(
    connection: &Connection,
    client: &reqwest::Client,
    url_of: &(dyn Fn(&str) -> Option<String> + Sync),
    force: bool,
    now: Timestamp,
) -> Vec<BlockListProblem> {
    let Some(lists) = ask::<BlockListList>(connection, "/api/v1/block-lists").await else {
        return vec![problem(None, HELPER_SILENT)];
    };
    let wanted: Vec<&BlockList> = lists
        .items
        .iter()
        .filter(|list| list.enabled && (force || is_due(list.updated_at, now)))
        .collect();
    if wanted.is_empty() {
        return Vec::new();
    }
    // The upload comes from this app, so what the service says about this app decides. Asking
    // first saves a download that could not be kept.
    match ask::<BlockingStatus>(connection, "/api/v1/blocking").await {
        None => return vec![problem(None, HELPER_SILENT)],
        Some(status) if status.state == BlockingState::NeedsService => {
            return vec![problem(None, NO_HELPER)];
        }
        Some(status) if !status.can_change => return vec![problem(None, NOT_ADMIN)],
        Some(_) => {}
    }
    let mut problems = Vec::new();
    for list in wanted {
        if let Err(message) = fetch_and_hand_over(connection, client, url_of, &list.id).await {
            problems.push(problem(Some(&list.id), &message));
        }
    }
    problems
}

/// Downloads one list and gives it to the service. `Err` has what to tell the person.
async fn fetch_and_hand_over(
    connection: &Connection,
    client: &reqwest::Client,
    url_of: &(dyn Fn(&str) -> Option<String> + Sync),
    id: &str,
) -> Result<(), String> {
    let Some(url) = url_of(id) else {
        return Err(BAD_ANSWER.to_owned());
    };
    let text = match download(client, &url, MAX_LIST_BYTES).await {
        Ok(text) => text,
        Err(error) => {
            tracing::warn!(list = id, ?error, "could not download a block list");
            return Err(match error {
                DownloadError::Unreachable => UNREACHABLE,
                DownloadError::BadAnswer => BAD_ANSWER,
                DownloadError::TooBig => TOO_BIG,
            }
            .to_owned());
        }
    };
    let path = format!("/api/v1/block-lists/{id}/upload");
    let Some(answer) = connect::send_text(connection, &path, &text, HAND_OVER_WITHIN).await else {
        tracing::warn!(list = id, "the service did not take a block list");
        return Err(NOT_TAKEN.to_owned());
    };
    match answer.status {
        200 => {
            tracing::info!(list = id, "a block list was updated");
            Ok(())
        }
        403 => Err(NOT_ADMIN.to_owned()),
        413 => Err(TOO_BIG.to_owned()),
        422 => {
            // The service says in plain words why it cannot use the text.
            let detail = serde_json::from_slice::<Problem>(&answer.body)
                .ok()
                .filter(|problem| problem.kind.ends_with("list-unusable"))
                .map(|problem| problem.detail);
            tracing::warn!(list = id, "the service refused a block list");
            Err(detail.unwrap_or_else(|| NO_HELPER.to_owned()))
        }
        status => {
            tracing::warn!(list = id, status, "the service did not take a block list");
            Err(NOT_TAKEN.to_owned())
        }
    }
}

/// Asks the service for `path` and reads the answer as `T`.
async fn ask<T: serde::de::DeserializeOwned>(connection: &Connection, path: &str) -> Option<T> {
    let answer = connect::get(connection, path, ASK_WITHIN).await?;
    if answer.status != 200 {
        return None;
    }
    serde_json::from_slice(&answer.body).ok()
}

/// Why a download did not work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DownloadError {
    /// No answer: no internet, a name that does not resolve, a connection that broke, too slow.
    Unreachable,
    /// An answer that is not the list: an error page, or a redirect.
    BadAnswer,
    /// The list is bigger than `max`.
    TooBig,
}

/// The client that downloads. HTTPS only, no redirects, no cookies, and the whole download has
/// 60 seconds (ADR-033). `https_only` is off only in tests, which talk to a server on this PC.
fn download_client(https_only: bool) -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .https_only(https_only)
        .redirect(reqwest::redirect::Policy::none())
        .timeout(DOWNLOAD_WITHIN)
        .user_agent("SpiderRed")
        .build()
}

/// Downloads `url`. The body is read in pieces and refused as soon as it passes `max` bytes, so
/// a list that is too big never sits in memory.
async fn download(
    client: &reqwest::Client,
    url: &str,
    max: usize,
) -> Result<Vec<u8>, DownloadError> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|_| DownloadError::Unreachable)?;
    if !response.status().is_success() {
        return Err(DownloadError::BadAnswer);
    }
    let max_bytes = u64::try_from(max).unwrap_or(u64::MAX);
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        return Err(DownloadError::TooBig);
    }
    let mut text = Vec::new();
    while let Some(piece) = response
        .chunk()
        .await
        .map_err(|_| DownloadError::Unreachable)?
    {
        if text.len().saturating_add(piece.len()) > max {
            return Err(DownloadError::TooBig);
        }
        text.extend_from_slice(&piece);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use spiderred_core::api::BackendMode;
    use spiderred_core::fake::FakeNetSource;
    use spiderred_core::net_source::CallerRights;
    use spiderred_server::{ApiToken, App, ServerConfig};
    use spiderred_store::Store;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    const LIST: &str = "0.0.0.0 ads.example.com\n||tracker.example.net^\n";

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    /// A web server on this PC that answers fixed paths and counts the requests. A body without
    /// a length is sent as it is and ends when the connection closes.
    struct Host {
        port: u16,
        requests: Arc<AtomicUsize>,
    }

    struct Reply {
        path: &'static str,
        status: u16,
        body: Vec<u8>,
        length: bool,
    }

    fn reply(path: &'static str, status: u16, body: &[u8]) -> Reply {
        Reply {
            path,
            status,
            body: body.to_vec(),
            length: true,
        }
    }

    impl Host {
        async fn start(replies: Vec<Reply>) -> Self {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let requests = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&requests);
            let replies = Arc::new(replies);
            tokio::spawn(async move {
                loop {
                    let Ok((mut stream, _)) = listener.accept().await else {
                        continue;
                    };
                    let counted = Arc::clone(&counted);
                    let replies = Arc::clone(&replies);
                    tokio::spawn(async move {
                        let mut head = Vec::new();
                        let mut buffer = [0_u8; 1024];
                        while !head.windows(4).any(|window| window == b"\r\n\r\n") {
                            match stream.read(&mut buffer).await {
                                Ok(0) | Err(_) => return,
                                Ok(read) => head.extend_from_slice(&buffer[..read]),
                            }
                        }
                        counted.fetch_add(1, Ordering::SeqCst);
                        let head = String::from_utf8_lossy(&head).into_owned();
                        let path = head.split_whitespace().nth(1).unwrap_or("/");
                        let found = replies.iter().find(|reply| reply.path == path);
                        let (status, body, length) = found
                            .map_or((404, Vec::new(), true), |reply| {
                                (reply.status, reply.body.clone(), reply.length)
                            });
                        let location = if status == 302 {
                            "Location: http://127.0.0.1:1/elsewhere\r\n"
                        } else {
                            ""
                        };
                        let size = if length {
                            format!("Content-Length: {}\r\n", body.len())
                        } else {
                            String::new()
                        };
                        let answer = format!(
                            "HTTP/1.1 {status} X\r\nConnection: close\r\n{location}{size}\r\n"
                        );
                        let _ = stream.write_all(answer.as_bytes()).await;
                        let _ = stream.write_all(&body).await;
                        let _ = stream.shutdown().await;
                    });
                }
            });
            Self { port, requests }
        }

        fn url(&self, path: &str) -> String {
            format!("http://127.0.0.1:{}{path}", self.port)
        }

        fn requests(&self) -> usize {
            self.requests.load(Ordering::SeqCst)
        }
    }

    /// A real backend on this PC. As a service it answers as the installed one would: blocking
    /// works, and the sender is an administrator unless a test says otherwise.
    async fn backend(
        mode: BackendMode,
        store: Arc<Store>,
    ) -> (Connection, Arc<FakeNetSource>, CancellationToken) {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let token = ApiToken::generate().unwrap();
        let shutdown = CancellationToken::new();
        let source = Arc::new(FakeNetSource::new());
        let mut config = ServerConfig::new(token.clone());
        config.mode = mode;
        let app = App::new(
            addr,
            config,
            Arc::clone(&source) as _,
            store,
            shutdown.clone(),
        )
        .await
        .unwrap();
        tokio::spawn(app.serve(listener));
        let connection = Connection {
            port: addr.port(),
            token,
        };
        (connection, source, shutdown)
    }

    async fn service() -> (Connection, Arc<FakeNetSource>, CancellationToken) {
        backend(
            BackendMode::Service,
            Arc::new(Store::open_in_memory().unwrap()),
        )
        .await
    }

    async fn lists_of(connection: &Connection) -> BlockListList {
        ask(connection, "/api/v1/block-lists").await.unwrap()
    }

    async fn switch_on(connection: &Connection, id: &str) {
        let body = r#"{"enabled":true}"#;
        let answer = connect::send(
            connection,
            spiderred_core::lan::http::JsonMethod::Patch,
            &format!("/api/v1/block-lists/{id}"),
            body,
            Duration::from_secs(3),
        )
        .await
        .unwrap();
        assert_eq!(answer.status, 200, "{}", answer.text());
    }

    fn list<'a>(lists: &'a BlockListList, id: &str) -> &'a BlockList {
        lists.items.iter().find(|list| list.id == id).unwrap()
    }

    #[test]
    fn is_due_without_a_copy_and_after_a_week() {
        let now = at("2026-12-10T10:00:00Z");
        assert!(is_due(None, now));
        assert!(!is_due(Some(at("2026-12-03T10:00:01Z")), now));
        assert!(is_due(Some(at("2026-12-03T10:00:00Z")), now));
        assert!(!is_due(Some(at("2026-12-09T10:00:00Z")), now));
        // A copy from the future is not due either.
        assert!(!is_due(Some(at("2026-12-11T10:00:00Z")), now));
    }

    #[test]
    fn knows_the_address_of_the_lists_of_the_catalog_and_no_other() {
        for source in blocklists::SOURCES {
            let url = catalog_url(source.id).unwrap();
            assert_eq!(url, source.url);
            assert!(url.starts_with("https://"), "{url}");
        }
        assert_eq!(catalog_url("my-own-list"), None);
        assert_eq!(catalog_url("https://example.com/list.txt"), None);
        assert_eq!(catalog_url(""), None);
    }

    #[tokio::test]
    async fn downloads_a_list_in_pieces() {
        let host = Host::start(vec![reply("/list.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        let text = download(&client, &host.url("/list.txt"), 1024)
            .await
            .unwrap();
        assert_eq!(text, LIST.as_bytes());
    }

    #[tokio::test]
    async fn refuses_a_list_that_says_it_is_too_big() {
        let host = Host::start(vec![reply("/big.txt", 200, &[b'a'; 200])]).await;
        let client = download_client(false).unwrap();
        let error = download(&client, &host.url("/big.txt"), 100)
            .await
            .unwrap_err();
        assert_eq!(error, DownloadError::TooBig);
    }

    #[tokio::test]
    async fn stops_reading_a_list_that_has_no_length_and_passes_the_limit() {
        let host = Host::start(vec![Reply {
            path: "/endless.txt",
            status: 200,
            body: vec![b'a'; 5000],
            length: false,
        }])
        .await;
        let client = download_client(false).unwrap();
        let error = download(&client, &host.url("/endless.txt"), 1000)
            .await
            .unwrap_err();
        assert_eq!(error, DownloadError::TooBig);
        // The same body is fine under a bigger limit.
        let text = download(&client, &host.url("/endless.txt"), 5000)
            .await
            .unwrap();
        assert_eq!(text.len(), 5000);
    }

    #[tokio::test]
    async fn does_not_take_an_error_page_or_follow_a_redirect() {
        let host = Host::start(vec![reply("/moved.txt", 302, b"")]).await;
        let client = download_client(false).unwrap();
        assert_eq!(
            download(&client, &host.url("/missing.txt"), 1000)
                .await
                .unwrap_err(),
            DownloadError::BadAnswer
        );
        assert_eq!(
            download(&client, &host.url("/moved.txt"), 1000)
                .await
                .unwrap_err(),
            DownloadError::BadAnswer
        );
        assert_eq!(host.requests(), 2, "the redirect was not followed");
    }

    #[tokio::test]
    async fn says_unreachable_when_nobody_answers() {
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let client = download_client(false).unwrap();
        let error = download(&client, &format!("http://127.0.0.1:{port}/list.txt"), 1000)
            .await
            .unwrap_err();
        assert_eq!(error, DownloadError::Unreachable);
    }

    #[tokio::test]
    async fn downloads_nothing_over_plain_http_when_https_is_required() {
        let host = Host::start(vec![reply("/list.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(true).unwrap();
        let error = download(&client, &host.url("/list.txt"), 1000)
            .await
            .unwrap_err();
        assert_eq!(error, DownloadError::Unreachable);
        assert_eq!(host.requests(), 0, "nothing was sent");
    }

    #[tokio::test]
    async fn updates_a_list_that_is_on_and_has_no_copy() {
        let (connection, _source, shutdown) = service().await;
        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        switch_on(&connection, "stevenblack").await;

        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));
        let problems = update(&connection, &client, &url_of, false, Timestamp::now()).await;
        assert_eq!(problems, Vec::new());

        let lists = lists_of(&connection).await;
        let list = list(&lists, "stevenblack");
        assert_eq!(list.name_count, 2);
        assert!(list.updated_at.is_some());
        shutdown.cancel();
    }

    #[tokio::test]
    async fn downloads_nothing_for_a_list_that_is_off() {
        let (connection, _source, shutdown) = service().await;
        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();

        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));
        let problems = update(&connection, &client, &url_of, true, Timestamp::now()).await;
        assert_eq!(problems, Vec::new());
        assert_eq!(host.requests(), 0, "a list that is off is never downloaded");
        shutdown.cancel();
    }

    #[tokio::test]
    async fn leaves_a_fresh_copy_alone_unless_the_person_asks() {
        let (connection, _source, shutdown) = service().await;
        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        switch_on(&connection, "stevenblack").await;
        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));

        update(&connection, &client, &url_of, false, Timestamp::now()).await;
        assert_eq!(host.requests(), 1);
        update(&connection, &client, &url_of, false, Timestamp::now()).await;
        assert_eq!(host.requests(), 1, "the copy is fresh");
        update(&connection, &client, &url_of, true, Timestamp::now()).await;
        assert_eq!(host.requests(), 2, "Update now downloads again");

        // A week later the copy is due again.
        let later = Timestamp::now()
            .checked_add(jiff::SignedDuration::from_hours(24 * 8))
            .unwrap();
        update(&connection, &client, &url_of, false, later).await;
        assert_eq!(host.requests(), 3);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn keeps_the_last_copy_and_says_so_when_a_download_fails() {
        let (connection, _source, shutdown) = service().await;
        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        switch_on(&connection, "stevenblack").await;
        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));
        update(&connection, &client, &url_of, false, Timestamp::now()).await;

        let broken = |id: &str| Some(host.url(&format!("/gone-{id}.txt")));
        let problems = update(&connection, &client, &broken, true, Timestamp::now()).await;
        assert_eq!(problems, vec![problem(Some("stevenblack"), BAD_ANSWER)]);
        let lists = lists_of(&connection).await;
        assert_eq!(list(&lists, "stevenblack").name_count, 2);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn tells_in_plain_words_when_the_service_cannot_use_the_text() {
        let (connection, _source, shutdown) = service().await;
        let host = Host::start(vec![reply(
            "/stevenblack.txt",
            200,
            b"<html><body>Not found</body></html>\n",
        )])
        .await;
        let client = download_client(false).unwrap();
        switch_on(&connection, "stevenblack").await;
        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));

        let problems = update(&connection, &client, &url_of, false, Timestamp::now()).await;
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert_eq!(problems[0].id.as_deref(), Some("stevenblack"));
        assert!(!problems[0].message.is_empty());
        let lists = lists_of(&connection).await;
        assert_eq!(
            list(&lists, "stevenblack").state,
            spiderred_core::api::BlockListState::WaitingForDownload
        );
        shutdown.cancel();
    }

    #[tokio::test]
    async fn does_not_download_when_the_sender_is_not_an_administrator() {
        let (connection, source, shutdown) = service().await;
        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        switch_on(&connection, "stevenblack").await;
        source.set_caller_rights(CallerRights::Standard);
        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));

        let problems = update(&connection, &client, &url_of, true, Timestamp::now()).await;
        assert_eq!(problems, vec![problem(None, NOT_ADMIN)]);
        assert_eq!(host.requests(), 0);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn says_the_helper_is_needed_when_the_backend_runs_inside_the_app() {
        // A list was switched on while the service ran. Later the app has no service and runs
        // its own backend on the same data, which cannot take a list.
        let store = Arc::new(Store::open_in_memory().unwrap());
        let (first, _source, stop_first) = backend(BackendMode::Service, Arc::clone(&store)).await;
        switch_on(&first, "stevenblack").await;
        stop_first.cancel();
        let (connection, _source, shutdown) = backend(BackendMode::InProcess, store).await;

        let host = Host::start(vec![reply("/stevenblack.txt", 200, LIST.as_bytes())]).await;
        let client = download_client(false).unwrap();
        let url_of = |id: &str| Some(host.url(&format!("/{id}.txt")));
        let problems = update(&connection, &client, &url_of, true, Timestamp::now()).await;
        assert_eq!(problems, vec![problem(None, NO_HELPER)]);
        assert_eq!(host.requests(), 0);
        shutdown.cancel();
    }

    #[tokio::test]
    async fn says_nothing_is_answering_when_the_service_is_gone() {
        let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = free.local_addr().unwrap().port();
        drop(free);
        let connection = Connection {
            port,
            token: ApiToken::generate().unwrap(),
        };
        let client = download_client(false).unwrap();
        let problems = update(&connection, &client, &catalog_url, true, Timestamp::now()).await;
        assert_eq!(problems, vec![problem(None, HELPER_SILENT)]);
    }

    #[test]
    fn counts_a_look_and_lets_only_one_run_at_a_time() {
        let lists = BlockLists::default();
        assert!(!lists.status().working);
        assert_eq!(lists.status().last_looked_at, None);
        assert!(lists.begin());
        assert!(lists.status().working);
        assert!(!lists.begin(), "a second look waits for the first");
        lists.finish(vec![problem(None, NO_HELPER)]);
        let status = lists.status();
        assert!(!status.working);
        assert!(status.last_looked_at.is_some());
        assert_eq!(status.problems.len(), 1);
        assert!(lists.begin());
    }
}
