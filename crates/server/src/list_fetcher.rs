//! Downloads the copies of the block lists (ADR-033).
//!
//! The service calls only the fixed addresses of the catalog in `spiderred-core::blocklists`,
//! over HTTPS, without redirects, and takes no more than [`MAX_LIST_BYTES`]. A list that is
//! switched off is never downloaded. A download that fails changes nothing: the last good copy
//! stays.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use spiderred_core::api::{BlockListProblem, BlockListRefresh};
use spiderred_core::blocklists::{self, ListError, MAX_LIST_BYTES};
use spiderred_core::host::Host;
use spiderred_core::https_fetch::{FetchError, HttpsFetch};
use spiderred_core::live::Resource;
use spiderred_store::{CopyCounts, Store};
use tokio::sync::{Notify, broadcast};
use tokio_util::sync::CancellationToken;

use crate::blocking::with_store;
use crate::clock::Clock;
use crate::config::ServerConfig;
use crate::task::{TaskFailure, blocking};

const UNREACHABLE: &str =
    "We could not download the list. Your internet may be down. The last copy stays.";
const BAD_ANSWER: &str = "The website of the list did not give us the list. The last copy stays.";
const TOO_BIG: &str = "The list is bigger than SpiderRed takes, so it was left alone.";
const NOT_SAVED: &str = "The list could not be saved. The last copy stays.";

/// What the routes need from the fetcher: how it is doing, and a way to wake it.
#[derive(Clone)]
pub(crate) struct ListsHandle {
    shared: Arc<Shared>,
    /// Whether this backend can download at all. The backend inside the desktop app cannot.
    available: bool,
}

struct Shared {
    status: Mutex<BlockListRefresh>,
    wake: Notify,
    /// The next look downloads every list that is switched on again.
    force: AtomicBool,
}

impl ListsHandle {
    fn lock(&self) -> MutexGuard<'_, BlockListRefresh> {
        // A panic while holding the lock leaves plain data behind, so carry on.
        self.shared
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether lists can be downloaded by this backend.
    pub(crate) fn available(&self) -> bool {
        self.available
    }

    /// How the download is going.
    pub(crate) fn status(&self) -> BlockListRefresh {
        self.lock().clone()
    }

    /// Asks for a look at the lists now. With `force`, every list that is switched on is
    /// downloaded again. Does nothing when this backend cannot download.
    pub(crate) fn look_now(&self, force: bool) {
        if !self.available {
            return;
        }
        if force {
            self.shared.force.store(true, Ordering::SeqCst);
        }
        // Said before the task wakes up, so the answer to the request that asked already shows
        // the work.
        self.lock().working = true;
        self.shared.wake.notify_one();
    }
}

/// Downloads the lists that are switched on: after the start, then every few hours, and when
/// asked.
pub(crate) struct ListFetcher {
    handle: ListsHandle,
    fetch: Option<Arc<dyn HttpsFetch>>,
    store: Arc<Store>,
    events: broadcast::Sender<Resource>,
    /// Wakes the Blocker when a copy arrived.
    blocking_wake: Arc<Notify>,
    clock: Clock,
    first_look: Duration,
    look_every: Duration,
}

impl ListFetcher {
    /// Without a `fetch` the handle says so and nothing is downloaded.
    pub(crate) fn new(
        host: &Host,
        store: Arc<Store>,
        events: broadcast::Sender<Resource>,
        blocking_wake: Arc<Notify>,
        config: &ServerConfig,
    ) -> (Self, ListsHandle) {
        let fetch = host
            .service
            .as_ref()
            .and_then(|service| service.list_fetch.clone());
        let handle = ListsHandle {
            shared: Arc::new(Shared {
                status: Mutex::new(BlockListRefresh::default()),
                wake: Notify::new(),
                force: AtomicBool::new(false),
            }),
            available: fetch.is_some(),
        };
        let fetcher = Self {
            handle: handle.clone(),
            fetch,
            store,
            events,
            blocking_wake,
            clock: config.clock.clone(),
            first_look: config.list_first_look,
            look_every: config.list_look_every,
        };
        (fetcher, handle)
    }

    /// Looks at the lists until `shutdown` is cancelled.
    pub(crate) async fn run(self, shutdown: CancellationToken) {
        if self.fetch.is_none() {
            return;
        }
        let mut wait = self.first_look;
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                () = tokio::time::sleep(wait) => {}
                () = self.handle.shared.wake.notified() => {}
            }
            wait = self.look_every;
            let force = self.handle.shared.force.swap(false, Ordering::SeqCst);
            self.look(force, &shutdown).await;
        }
    }

    /// One look: downloads the lists that are switched on and due, and keeps what arrived.
    pub(crate) async fn look(&self, force: bool, shutdown: &CancellationToken) {
        let Some(fetch) = self.fetch.clone() else {
            return;
        };
        self.handle.lock().working = true;
        self.announce();

        let now = self.clock.now();
        let due = match with_store(&self.store, Store::block_lists).await {
            Ok(rows) => rows
                .into_iter()
                .filter(|row| row.enabled && (force || blocklists::is_due(row.updated, now)))
                .map(|row| row.id)
                .collect(),
            Err(error) => {
                tracing::warn!(%error, "could not read the block lists");
                Vec::new()
            }
        };
        let mut problems = Vec::new();
        for id in due {
            if shutdown.is_cancelled() {
                break;
            }
            let kept = tokio::select! {
                () = shutdown.cancelled() => break,
                kept = self.fetch_and_keep(&fetch, &id) => kept,
            };
            if let Err(message) = kept {
                problems.push(BlockListProblem {
                    id: Some(id),
                    message: message.to_owned(),
                });
            }
        }

        *self.handle.lock() = BlockListRefresh {
            working: false,
            last_looked_at: Some(self.clock.now()),
            problems,
        };
        self.announce();
    }

    /// Downloads one list and keeps it. `Err` has what to tell the person.
    async fn fetch_and_keep(
        &self,
        fetch: &Arc<dyn HttpsFetch>,
        id: &str,
    ) -> Result<(), &'static str> {
        let source = blocklists::source(id).ok_or(BAD_ANSWER)?;
        let fetch = Arc::clone(fetch);
        let (text, counts) = blocking(move || download(fetch.as_ref(), source.url))
            .await
            .map_err(|failure| {
                tracing::warn!(list = id, ?failure, "could not take a block list");
                failure.message()
            })?;

        let now = self.clock.now();
        let saved = with_store(&self.store, {
            let id = id.to_owned();
            move |store| store.save_block_list(&id, &text, counts, now)
        })
        .await;
        match saved {
            Ok(Some(_)) => {
                tracing::info!(list = id, "a block list was updated");
                self.blocking_wake.notify_one();
                self.announce();
                Ok(())
            }
            Ok(None) => Err(BAD_ANSWER),
            Err(error) => {
                tracing::warn!(list = id, %error, "could not keep a block list");
                Err(NOT_SAVED)
            }
        }
    }

    fn announce(&self) {
        let _ = self.events.send(Resource::Blocking);
    }
}

/// Why a list could not be taken.
#[derive(Debug)]
enum Failure {
    Fetch(FetchError),
    Unusable(ListError),
    /// The thread that did the work died.
    TaskFailed,
}

impl Failure {
    /// What to tell the person, in plain words.
    fn message(&self) -> &'static str {
        match self {
            Self::Fetch(FetchError::Unreachable) | Self::TaskFailed => UNREACHABLE,
            Self::Fetch(FetchError::Status(_) | FetchError::NotHttps) => BAD_ANSWER,
            Self::Fetch(FetchError::TooBig) => TOO_BIG,
            Self::Unusable(error) => error.detail(),
        }
    }
}

impl TaskFailure for Failure {
    fn task_failed() -> Self {
        Self::TaskFailed
    }
}

/// Downloads `url` and cleans the text: what to keep, and the counts. Blocks.
fn download(fetch: &dyn HttpsFetch, url: &str) -> Result<(String, CopyCounts), Failure> {
    let bytes = fetch.get(url, MAX_LIST_BYTES).map_err(Failure::Fetch)?;
    let parsed = blocklists::parse(&bytes).map_err(Failure::Unusable)?;
    let counts = CopyCounts {
        names: count(parsed.blocked.len()),
        exceptions: count(parsed.exceptions.len()),
        skipped: count(parsed.skipped_lines),
    };
    Ok((parsed.to_text(), counts))
}

fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}
