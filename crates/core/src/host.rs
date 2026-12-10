//! What a backend can do on this PC.
//!
//! Every backend reads the network and probes the local subnet. Only the Windows Service
//! (ADR-020) can also run the home name server, block programs, seal secrets, tell who is
//! calling the API and download block lists. A part that needs those takes them from
//! [`Host::service`]: when it is `None` the part says "needs the helper", with no flag to keep in
//! step.

use std::sync::Arc;

use crate::api::BackendMode;
use crate::https_fetch::HttpsFetch;
use crate::net_source::{
    CallerCheck, DnsHost, EchoProbe, LanProbe, NetReader, ProgramBlocker, SecretBox,
};

/// The parts of the PC a backend can use. Cloning shares them.
#[derive(Clone)]
pub struct Host {
    /// Reads the network, connections and traffic of this PC.
    pub reader: Arc<dyn NetReader>,
    /// Asks the local subnet questions.
    pub probe: Arc<dyn LanProbe>,
    /// Sends the echo requests of the connection quality check.
    pub echo: Arc<dyn EchoProbe>,
    /// What only the Windows Service has, or `None` for a backend that runs as the signed-in
    /// user.
    pub service: Option<ServiceHost>,
}

/// What only the Windows Service can do.
#[derive(Clone)]
pub struct ServiceHost {
    /// Ports 53, the firewall rule for them and the facts the sensor warns about.
    pub dns: Arc<dyn DnsHost>,
    /// Seals the router password.
    pub secrets: Arc<dyn SecretBox>,
    /// Blocks programs by their files.
    pub blocker: Arc<dyn ProgramBlocker>,
    /// Tells whether the sender of an API request is a Windows administrator.
    pub callers: Arc<dyn CallerCheck>,
    /// Downloads the block lists, or `None` where nothing may be downloaded (ADR-033).
    pub list_fetch: Option<Arc<dyn HttpsFetch>>,
}

impl Host {
    /// A backend that runs as the signed-in user: it can look, and nothing else.
    #[must_use]
    pub fn in_process<S>(source: Arc<S>) -> Self
    where
        S: NetReader + LanProbe + EchoProbe + 'static,
    {
        Self {
            reader: Arc::clone(&source) as Arc<dyn NetReader>,
            probe: Arc::clone(&source) as Arc<dyn LanProbe>,
            echo: source,
            service: None,
        }
    }

    /// The Windows Service, with every part taken from one `source`. Downloads are off until
    /// [`Host::with_list_fetch`].
    #[must_use]
    pub fn service<S>(source: Arc<S>) -> Self
    where
        S: NetReader
            + LanProbe
            + EchoProbe
            + DnsHost
            + SecretBox
            + ProgramBlocker
            + CallerCheck
            + 'static,
    {
        Self {
            reader: Arc::clone(&source) as Arc<dyn NetReader>,
            probe: Arc::clone(&source) as Arc<dyn LanProbe>,
            echo: Arc::clone(&source) as Arc<dyn EchoProbe>,
            service: Some(ServiceHost {
                dns: Arc::clone(&source) as Arc<dyn DnsHost>,
                secrets: Arc::clone(&source) as Arc<dyn SecretBox>,
                blocker: Arc::clone(&source) as Arc<dyn ProgramBlocker>,
                callers: source,
                list_fetch: None,
            }),
        }
    }

    /// Lets the service download block lists with `fetch`. Does nothing for a backend that is
    /// not the service.
    #[must_use]
    pub fn with_list_fetch(mut self, fetch: Arc<dyn HttpsFetch>) -> Self {
        if let Some(service) = &mut self.service {
            service.list_fetch = Some(fetch);
        }
        self
    }

    /// Where this backend runs, for the health answer.
    #[must_use]
    pub const fn mode(&self) -> BackendMode {
        if self.service.is_some() {
            BackendMode::Service
        } else {
            BackendMode::InProcess
        }
    }
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("mode", &self.mode())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{FakeHttpsFetch, FakeNetSource};

    #[test]
    fn has_no_service_parts_when_it_runs_as_the_signed_in_user() {
        let host = Host::in_process(Arc::new(FakeNetSource::new()));

        assert!(host.service.is_none());
        assert_eq!(host.mode(), BackendMode::InProcess);
    }

    #[test]
    fn has_every_service_part_when_it_is_the_service() {
        let host = Host::service(Arc::new(FakeNetSource::new()));

        assert!(host.service.is_some());
        assert_eq!(host.mode(), BackendMode::Service);
    }

    #[test]
    fn downloads_only_after_a_fetcher_was_given_to_the_service() {
        let source = Arc::new(FakeNetSource::new());
        let fetch: Arc<dyn HttpsFetch> = Arc::new(FakeHttpsFetch::new());

        let without = Host::service(Arc::clone(&source));
        let with = Host::service(Arc::clone(&source)).with_list_fetch(Arc::clone(&fetch));

        assert!(without.service.is_some_and(|s| s.list_fetch.is_none()));
        assert!(with.service.is_some_and(|s| s.list_fetch.is_some()));
    }

    #[test]
    fn ignores_a_fetcher_when_it_is_not_the_service() {
        let host = Host::in_process(Arc::new(FakeNetSource::new()))
            .with_list_fetch(Arc::new(FakeHttpsFetch::new()));

        assert!(host.service.is_none());
    }
}
