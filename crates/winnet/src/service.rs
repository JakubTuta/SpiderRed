//! `SpiderRed` as a Windows Service (ADR-020): running as one, and installing or removing it.

use std::error::Error as _;
use std::ffi::OsString;
use std::net::IpAddr;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use spiderred_core::net_source::TcpState;
use windows_service::service::{
    ServiceAccess, ServiceAction, ServiceActionType, ServiceErrorControl, ServiceFailureActions,
    ServiceFailureResetPeriod, ServiceInfo, ServiceStartType, ServiceState, ServiceType,
};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};

use crate::ffi::{service_config, service_main};

/// The name Windows knows the service by (`sc query SpiderRed`).
pub(crate) const SERVICE_NAME: &str = "SpiderRed";

/// The name shown in the Services list.
const DISPLAY_NAME: &str = "SpiderRed";

/// What the Services list says the service does.
const DESCRIPTION: &str =
    "Watches your home network for SpiderRed and shows how much data each program uses.";

/// The only privilege the service keeps. The rest are removed from its token.
const KEPT_PRIVILEGES: &[&str] = &["SeChangeNotifyPrivilege"];

/// The Windows error numbers this module treats as "fine".
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;
const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
const ERROR_SERVICE_NOT_ACTIVE: i32 = 1062;

/// How long to wait for the service to stop before giving up.
const STOP_TIMEOUT: Duration = Duration::from_secs(20);

/// What the program of a service is: it runs until the stop signal comes, then returns. An
/// `Err` is reported to Windows as a failure, which makes it restart the service.
pub(crate) type ServiceMain = Box<dyn FnOnce(StopSignal) -> Result<(), String> + Send + 'static>;

/// Why a service call failed.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// A Windows call failed.
    #[error("{operation} failed: {message}")]
    Failed {
        /// What was being done.
        operation: &'static str,
        /// What Windows said.
        message: String,
    },
    /// The service did not stop in time.
    #[error("the service did not stop in time")]
    StopTimedOut,
}

impl ServiceError {
    fn failed(operation: &'static str, error: &windows_service::Error) -> Self {
        // Keep the whole chain: the top message alone often only says "winapi error".
        let mut message = error.to_string();
        let mut cause = error.source();
        while let Some(inner) = cause {
            message.push_str(": ");
            message.push_str(&inner.to_string());
            cause = inner.source();
        }
        Self::Failed { operation, message }
    }
}

/// Tells the program of a service that Windows asked it to stop. Cloning shares the signal.
#[derive(Clone)]
pub struct StopSignal {
    state: Arc<(Mutex<bool>, Condvar)>,
}

impl StopSignal {
    pub(crate) fn new() -> Self {
        Self {
            state: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }

    pub(crate) fn trigger(&self) {
        let (stopped, changed) = &*self.state;
        *stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        changed.notify_all();
    }

    /// Whether Windows has asked the service to stop.
    #[cfg(test)]
    pub(crate) fn is_stopped(&self) -> bool {
        *self.state.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Blocks until Windows asks the service to stop.
    pub fn wait(&self) {
        let (stopped, changed) = &*self.state;
        let mut stopped = stopped.lock().unwrap_or_else(PoisonError::into_inner);
        while !*stopped {
            stopped = changed
                .wait(stopped)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Runs `program` as the Windows Service. Blocks until the service has stopped.
///
/// Only works when Windows started this process as the service. From a console it fails at once.
pub fn run(program: ServiceMain) -> Result<(), ServiceError> {
    service_main::run(program).map_err(|error| ServiceError::failed("starting the service", &error))
}

/// Registers the service (or updates it when it exists) and starts it. It starts with
/// Windows, restarts itself after a crash and keeps few privileges. Needs administrator rights.
///
/// `executable` is the full path of `spiderred-service.exe`.
pub fn install(executable: &Path) -> Result<(), ServiceError> {
    let manager = ServiceManager::local_computer(
        None::<&str>,
        ServiceManagerAccess::CONNECT | ServiceManagerAccess::CREATE_SERVICE,
    )
    .map_err(|error| ServiceError::failed("connecting to the service manager", &error))?;
    let info = ServiceInfo {
        name: OsString::from(SERVICE_NAME),
        display_name: OsString::from(DISPLAY_NAME),
        service_type: ServiceType::OWN_PROCESS,
        start_type: ServiceStartType::AutoStart,
        error_control: ServiceErrorControl::Normal,
        executable_path: executable.to_path_buf(),
        launch_arguments: vec![OsString::from("service")],
        dependencies: Vec::new(),
        // `None` is LocalSystem.
        account_name: None,
        account_password: None,
    };
    let access = ServiceAccess::START
        | ServiceAccess::QUERY_STATUS
        | ServiceAccess::CHANGE_CONFIG
        | ServiceAccess::STOP;
    let service = match manager.open_service(SERVICE_NAME, access) {
        Ok(existing) => {
            existing
                .change_config(&info)
                .map_err(|error| ServiceError::failed("updating the service", &error))?;
            existing
        }
        Err(error) if is_missing(&error) => manager
            .create_service(&info, access)
            .map_err(|error| ServiceError::failed("creating the service", &error))?,
        Err(error) => return Err(ServiceError::failed("opening the service", &error)),
    };

    service
        .set_description(DESCRIPTION)
        .map_err(|error| ServiceError::failed("describing the service", &error))?;
    service
        .set_delayed_auto_start(true)
        .map_err(|error| ServiceError::failed("delaying the start", &error))?;
    let restart = |seconds| ServiceAction {
        action_type: ServiceActionType::Restart,
        delay: Duration::from_secs(seconds),
    };
    service
        .update_failure_actions(ServiceFailureActions {
            reset_period: ServiceFailureResetPeriod::After(Duration::from_hours(24)),
            reboot_msg: None,
            command: None,
            actions: Some(vec![restart(5), restart(15), restart(60)]),
        })
        .map_err(|error| ServiceError::failed("setting the restart rules", &error))?;
    service
        .set_failure_actions_on_non_crash_failures(true)
        .map_err(|error| ServiceError::failed("setting the restart rules", &error))?;
    service_config::set_required_privileges(service.raw_handle().cast(), KEPT_PRIVILEGES).map_err(
        |code| ServiceError::Failed {
            operation: "limiting the service's privileges",
            message: format!("error {code}"),
        },
    )?;

    match service.start::<&str>(&[]) {
        Ok(()) => Ok(()),
        Err(error) if has_code(&error, ERROR_SERVICE_ALREADY_RUNNING) => Ok(()),
        Err(error) => Err(ServiceError::failed("starting the service", &error)),
    }
}

/// Stops the service if it is running. Does nothing when it is not installed.
pub fn stop() -> Result<(), ServiceError> {
    let Some(service) = open(ServiceAccess::STOP | ServiceAccess::QUERY_STATUS)? else {
        return Ok(());
    };
    match service.stop() {
        Ok(_) => {}
        Err(error) if has_code(&error, ERROR_SERVICE_NOT_ACTIVE) => return Ok(()),
        Err(error) => return Err(ServiceError::failed("stopping the service", &error)),
    }
    let deadline = Instant::now() + STOP_TIMEOUT;
    loop {
        let status = service
            .query_status()
            .map_err(|error| ServiceError::failed("asking for the service's state", &error))?;
        if status.current_state == ServiceState::Stopped {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(ServiceError::StopTimedOut);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// The process id of the running service, or `None` when it is not installed or not running.
/// Any signed-in user may ask.
pub fn process_id() -> Result<Option<u32>, ServiceError> {
    let Some(service) = open(ServiceAccess::QUERY_STATUS)? else {
        return Ok(None);
    };
    let status = service
        .query_status()
        .map_err(|error| ServiceError::failed("asking for the service's state", &error))?;
    // A stopped service has no process: Windows reports 0 for it.
    Ok(status.process_id.filter(|id| *id != 0))
}

/// Whether the service is installed, running or not. Any signed-in user may ask.
pub fn is_installed() -> Result<bool, ServiceError> {
    Ok(open(ServiceAccess::QUERY_STATUS)?.is_some())
}

/// The ids of the processes that listen on `port` of this PC's own address (`127.0.0.1`) or on
/// every address. Empty when nothing listens or the table cannot be read.
///
/// The desktop app uses this to check that the program behind `endpoint.json` is the service
/// and not something else that took the port.
#[must_use]
pub fn loopback_listener_pids(port: u16) -> Vec<u32> {
    let connections = match crate::ffi::tcp::list() {
        Ok(connections) => connections,
        Err(error) => {
            tracing::debug!(%error, "could not read the list of listening programs");
            return Vec::new();
        }
    };
    let mut pids: Vec<u32> = connections
        .iter()
        .filter(|row| row.state == TcpState::Listen && row.local_port == port)
        .filter(|row| match row.local_ip {
            IpAddr::V4(address) => address.is_loopback() || address.is_unspecified(),
            IpAddr::V6(address) => address.is_unspecified(),
        })
        .map(|row| row.pid)
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

/// Stops the service and removes it. Does nothing when it is not installed.
pub fn uninstall() -> Result<(), ServiceError> {
    stop()?;
    let Some(service) = open(ServiceAccess::DELETE)? else {
        return Ok(());
    };
    service
        .delete()
        .map_err(|error| ServiceError::failed("removing the service", &error))
}

/// Opens the service, or `None` when it is not installed.
fn open(access: ServiceAccess) -> Result<Option<windows_service::service::Service>, ServiceError> {
    let manager = ServiceManager::local_computer(None::<&str>, ServiceManagerAccess::CONNECT)
        .map_err(|error| ServiceError::failed("connecting to the service manager", &error))?;
    match manager.open_service(SERVICE_NAME, access) {
        Ok(service) => Ok(Some(service)),
        Err(error) if is_missing(&error) => Ok(None),
        Err(error) => Err(ServiceError::failed("opening the service", &error)),
    }
}

fn is_missing(error: &windows_service::Error) -> bool {
    has_code(error, ERROR_SERVICE_DOES_NOT_EXIST)
}

fn has_code(error: &windows_service::Error, code: i32) -> bool {
    matches!(error, windows_service::Error::Winapi(io) if io.raw_os_error() == Some(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_signal_wakes_a_waiting_thread() {
        let signal = StopSignal::new();
        assert!(!signal.is_stopped());
        let waiter = {
            let signal = signal.clone();
            std::thread::spawn(move || signal.wait())
        };
        std::thread::sleep(Duration::from_millis(20));
        signal.trigger();
        waiter.join().unwrap();
        assert!(signal.is_stopped());
    }

    #[test]
    fn finds_this_process_as_the_listener_of_its_own_port() {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert_eq!(loopback_listener_pids(port), vec![std::process::id()]);
        drop(listener);
        assert!(loopback_listener_pids(port).is_empty());
    }

    #[test]
    fn can_ask_for_the_process_of_the_service_without_rights() {
        // Whether the service is installed on this PC is not known here, only that asking works.
        assert!(process_id().is_ok());
    }

    #[test]
    fn says_the_service_is_installed_whenever_it_runs() {
        // Whether the service is installed on this PC is not known here. A running one is.
        let installed = is_installed().unwrap();
        if process_id().unwrap().is_some() {
            assert!(installed);
        }
    }

    #[test]
    fn stop_signal_does_not_block_when_already_stopped() {
        let signal = StopSignal::new();
        signal.trigger();
        signal.wait();
    }
}
