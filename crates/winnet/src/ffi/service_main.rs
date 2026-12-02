//! The entry point the Windows Service Control Manager calls.
//!
//! `define_windows_service!` expands to an `extern "system"` function with `unsafe` code in
//! it, which is why this lives in the FFI module (ADR-012).

use std::ffi::OsString;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use windows_service::define_windows_service;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::service_dispatcher;

use crate::service::{SERVICE_NAME, ServiceMain, StopSignal};

/// The program to run once the Service Control Manager has started us. The dispatcher calls a
/// plain function that cannot capture anything, so the program waits here.
static PROGRAM: Mutex<Option<ServiceMain>> = Mutex::new(None);

/// How long the system should wait for a stop to finish before it assumes we are stuck.
const STOP_WAIT_HINT: Duration = Duration::from_secs(15);

define_windows_service!(ffi_service_main, service_main);

/// Hands the program to the Service Control Manager and blocks until the service has stopped.
pub(crate) fn run(program: ServiceMain) -> Result<(), windows_service::Error> {
    *PROGRAM.lock().unwrap_or_else(PoisonError::into_inner) = Some(program);
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
}

fn service_main(_arguments: Vec<OsString>) {
    let program = PROGRAM
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let Some(program) = program else {
        return;
    };

    let stop = StopSignal::new();
    // The control handler needs the status handle to report "stopping", and it only exists
    // after the handler is registered.
    let status_handle: Arc<OnceLock<ServiceStatusHandle>> = Arc::new(OnceLock::new());
    let handler = {
        let stop = stop.clone();
        let status_handle = Arc::clone(&status_handle);
        move |control: ServiceControl| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                stop.trigger();
                if let Some(handle) = status_handle.get() {
                    let _ = handle.set_service_status(status(
                        ServiceState::StopPending,
                        ServiceExitCode::NO_ERROR,
                    ));
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        }
    };
    let handle = match service_control_handler::register(SERVICE_NAME, handler) {
        Ok(handle) => handle,
        Err(error) => {
            tracing::error!(%error, "could not register with the service manager");
            return;
        }
    };
    let _ = status_handle.set(handle);
    if let Err(error) =
        handle.set_service_status(status(ServiceState::Running, ServiceExitCode::NO_ERROR))
    {
        tracing::error!(%error, "could not report that the service is running");
    }

    let outcome = program(stop);

    let exit_code = match &outcome {
        Ok(()) => ServiceExitCode::NO_ERROR,
        Err(message) => {
            tracing::error!(%message, "the service stopped with an error");
            ServiceExitCode::ServiceSpecific(1)
        }
    };
    if let Err(error) = handle.set_service_status(status(ServiceState::Stopped, exit_code)) {
        tracing::error!(%error, "could not report that the service stopped");
    }
}

/// The status to report for `state`.
fn status(state: ServiceState, exit_code: ServiceExitCode) -> ServiceStatus {
    let pending = state == ServiceState::StopPending;
    ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code,
        checkpoint: u32::from(pending),
        wait_hint: if pending {
            STOP_WAIT_HINT
        } else {
            Duration::ZERO
        },
        process_id: None,
    }
}
