//! The live feed in the server (ADR-043): the pure feed of `spiderred-core` behind a lock, and
//! a "feed changed" event that is sent at most twice a second.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use jiff::{SignedDuration, Timestamp};
use spiderred_core::api::{Connection, Device, FeedEntry, OpenConnection};
use spiderred_core::feed::{Feed, Remote};
use spiderred_core::live::Resource;
use tokio::sync::broadcast;

use crate::clock::Clock;

/// The window is told that lines were added at most this often.
const ANNOUNCE_EVERY: SignedDuration = SignedDuration::from_millis(500);

struct Inner {
    feed: Feed,
    /// When the window was last told.
    told_at: Option<Timestamp>,
    /// Lines were added since the window was told.
    waiting: bool,
}

/// What happens on the network, as lines, kept in memory only. Shared by the monitor, the name
/// server and the routes.
pub(crate) struct FeedLog {
    inner: Mutex<Inner>,
    events: broadcast::Sender<Resource>,
    clock: Clock,
}

impl FeedLog {
    pub(crate) fn new(events: broadcast::Sender<Resource>, clock: Clock) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Inner {
                feed: Feed::new(),
                told_at: None,
                waiting: false,
            }),
            events,
            clock,
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while holding the lock leaves plain data behind, so carry on.
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells the window that lines were added, unless it was told a moment ago. A line that
    /// has to wait is announced by the next call, so [`FeedLog::settle`] is called regularly.
    fn announce(&self, inner: &mut Inner, added: bool, now: Timestamp) {
        inner.waiting |= added;
        if !inner.waiting {
            return;
        }
        let soon = inner.told_at.is_some_and(|told| {
            let passed = now.duration_since(told);
            !passed.is_negative() && passed < ANNOUNCE_EVERY
        });
        if !soon {
            // Nobody watching is normal.
            let _ = self.events.send(Resource::Feed);
            inner.told_at = Some(now);
            inner.waiting = false;
        }
    }

    /// Looks at the network as it is now: new connections, and devices that came or went.
    /// `connections` is `None` while they have not been read yet.
    pub(crate) fn observe(&self, connections: Option<&[Connection]>, devices: &[Device]) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let added = inner.feed.observe(now, connections, devices) > 0;
        self.announce(&mut inner, added, now);
    }

    /// Names that programs on this PC looked up, with the program that asked.
    pub(crate) fn program_lookups(&self, lookups: &[(String, String)]) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let mut added = false;
        for (program, name) in lookups {
            added |= inner.feed.program_lookup(now, program, name);
        }
        self.announce(&mut inner, added, now);
    }

    /// A device at home looked up `name` through the home name server.
    pub(crate) fn device_lookup(&self, client: IpAddr, name: &str, blocked: bool) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let added = inner.feed.device_lookup(now, client, name, blocked);
        self.announce(&mut inner, added, now);
    }

    /// A program moved data with a place.
    pub(crate) fn moved(&self, program: &str, remote: Remote, received: u64, sent: u64) {
        let now = self.clock.now();
        self.lock().feed.moved(now, program, remote, received, sent);
    }

    /// Makes lines of the data that was added up, when it is time, and tells the window about
    /// lines that were waiting.
    pub(crate) fn settle(&self) {
        let now = self.clock.now();
        let mut inner = self.lock();
        let added = inner.feed.settle(now) > 0;
        self.announce(&mut inner, added, now);
    }

    /// The connections that are open now (ADR-048).
    pub(crate) fn open_connections(&self, usage_measured: bool) -> Vec<OpenConnection> {
        self.lock().feed.open_connections(usage_measured)
    }

    /// Forgets every line, because the history was deleted.
    pub(crate) fn clear(&self) {
        let now = self.clock.now();
        let mut inner = self.lock();
        inner.feed.clear();
        self.announce(&mut inner, true, now);
    }

    /// The newest lines after `after`, and the id of the newest line there is.
    pub(crate) fn read(&self, after: u64, devices: &[Device]) -> (Vec<FeedEntry>, u64) {
        let inner = self.lock();
        (inner.feed.entries(after, devices), inner.feed.latest_id())
    }
}
