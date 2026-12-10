//! The link between the Blocker, which builds the name filter, and the name server, which asks
//! it for every lookup (ADR-032).
//!
//! The filter is a snapshot that is swapped in whole. The name server never waits for the
//! Blocker and never builds anything: it reads the newest snapshot and answers.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};

use spiderred_core::filter::{DnsFilter, Hit, HitCount, HitTally, Verdict};
use tokio::sync::watch;

/// The name server's side: asks the filter and counts what it did.
#[derive(Clone)]
pub(crate) struct FilterLink {
    filter: watch::Receiver<Arc<DnsFilter>>,
    hits: Arc<Mutex<HitTally>>,
}

impl FilterLink {
    /// What to do with a lookup of `name` that `client` sent. Nothing is counted yet: the caller
    /// counts the verdict with [`FilterLink::count`] once it knows what it did with it.
    pub(crate) fn judge(&self, client: IpAddr, name: &str) -> Verdict {
        let filter = Arc::clone(&self.filter.borrow());
        filter.judge(client, name)
    }

    /// What to do with an answer for `name` whose aliases lead to `targets` (see
    /// [`DnsFilter::judge_aliases`]).
    pub(crate) fn judge_aliases(&self, client: IpAddr, name: &str, targets: &[String]) -> Verdict {
        let filter = Arc::clone(&self.filter.borrow());
        filter.judge_aliases(client, name, targets)
    }

    /// Whether `name` is a canary that the filter answers for `client` (see
    /// [`DnsFilter::answers_canary`]).
    pub(crate) fn answers_canary(&self, client: IpAddr, name: &str) -> bool {
        let filter = Arc::clone(&self.filter.borrow());
        filter.answers_canary(client, name)
    }

    /// Whether the filter has nothing to ask, so that no lookup is judged.
    pub(crate) fn is_idle(&self) -> bool {
        self.filter.borrow().is_empty()
    }

    /// The filter as it is now, for a question about it (what does it do with this name?).
    pub(crate) fn current(&self) -> Arc<DnsFilter> {
        Arc::clone(&self.filter.borrow())
    }

    /// Counts what a verdict did, for the rule or list it names.
    pub(crate) fn count(&self, verdict: &Verdict) {
        if verdict.block.is_none() && verdict.would_block.is_empty() {
            return;
        }
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record(verdict);
    }
}

/// The Blocker's side: puts a new filter in place and takes what was counted.
pub(crate) struct FilterPublisher {
    filter: watch::Sender<Arc<DnsFilter>>,
    hits: Arc<Mutex<HitTally>>,
}

impl FilterPublisher {
    /// Puts `filter` in place of the old one. `false` when it is the same, and nothing changed.
    pub(crate) fn publish(&self, filter: DnsFilter) -> bool {
        self.filter.send_if_modified(|current| {
            if **current == filter {
                return false;
            }
            *current = Arc::new(filter);
            true
        })
    }

    /// Hands over what the name server counted and starts again from zero.
    pub(crate) fn take_hits(&self) -> Vec<(Hit, HitCount)> {
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

/// Makes a filter that starts empty: every lookup goes on.
pub(crate) fn channel() -> (FilterPublisher, FilterLink) {
    let (sender, receiver) = watch::channel(Arc::new(DnsFilter::default()));
    let hits = Arc::new(Mutex::new(HitTally::default()));
    (
        FilterPublisher {
            filter: sender,
            hits: Arc::clone(&hits),
        },
        FilterLink {
            filter: receiver,
            hits,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use spiderred_core::filter::NameRule;
    use spiderred_core::model::{DeviceId, RuleId};
    use std::collections::HashMap;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    fn blocking(names: &[&str]) -> DnsFilter {
        DnsFilter::new(
            HashMap::from([(ip("192.168.1.20"), DeviceId(1))]),
            vec![NameRule {
                id: RuleId(7),
                device: None,
                allow: false,
                watch_only: false,
                names: spiderred_core::filter::NameSet::new(names).unwrap(),
            }],
            vec![],
        )
    }

    #[test]
    fn lets_everything_through_until_a_filter_is_published() {
        let (_publisher, link) = channel();
        assert!(
            !link
                .judge(ip("192.168.1.20"), "ads.example.com")
                .is_blocked()
        );
    }

    #[test]
    fn follows_the_newest_filter_and_says_whether_it_changed() {
        let (publisher, link) = channel();
        assert!(publisher.publish(blocking(&["ads.example.com"])));
        assert!(
            link.judge(ip("192.168.1.20"), "ads.example.com")
                .is_blocked()
        );
        assert!(
            !publisher.publish(blocking(&["ads.example.com"])),
            "same filter"
        );
        assert!(publisher.publish(DnsFilter::default()));
        assert!(
            !link
                .judge(ip("192.168.1.20"), "ads.example.com")
                .is_blocked()
        );
    }

    #[test]
    fn counts_only_verdicts_that_did_something_and_hands_the_counts_over_once() {
        let (publisher, link) = channel();
        publisher.publish(blocking(&["ads.example.com"]));
        let verdict = link.judge(ip("192.168.1.20"), "ads.example.com");
        link.count(&verdict);
        link.count(&verdict);
        link.count(&link.judge(ip("192.168.1.20"), "example.com"));
        let hits = publisher.take_hits();
        assert_eq!(
            hits,
            vec![(
                Hit::Rule(RuleId(7)),
                HitCount {
                    blocked: 2,
                    would_block: 0
                }
            )]
        );
        assert!(publisher.take_hits().is_empty());
    }
}
