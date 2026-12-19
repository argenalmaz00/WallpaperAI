//! Windows Service Control Manager integration.

use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

define_windows_service!(ffi_service_main, service_main);

pub fn run_service() -> windows_service::Result<()> {
    service_dispatcher::start(wallpaper_core::SERVICE_NAME, ffi_service_main)
}

fn service_main(_arguments: Vec<OsString>) {
    let stop = Arc::new(AtomicBool::new(false));
    let status_handle = match service_control_handler::register(
        wallpaper_core::SERVICE_NAME,
        {
            let stop = stop.clone();
            move |control_event| -> ServiceControlHandlerResult {
                match control_event {
                    ServiceControl::Stop | ServiceControl::Shutdown => {
                        stop.store(true, Ordering::SeqCst);
                        ServiceControlHandlerResult::NoError
                    }
                    ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
                    _ => ServiceControlHandlerResult::NotImplemented,
                }
            }
        },
    ) {
        Ok(h) => h,
        Err(e) => {
            let _ = e;
            return;
        }
    };

    let ok_status = |state: ServiceState, accepted: ServiceControlAccept, exit: ServiceExitCode| ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: accepted,
        exit_code: exit,
        checkpoint: 0,
        wait_hint: Duration::default(),
        process_id: None,
    };

    let _ = status_handle.set_service_status(ok_status(
        ServiceState::StartPending,
        ServiceControlAccept::empty(),
        ServiceExitCode::Win32(0),
    ));

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(3)
        .thread_name("wallpaper-service")
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("Failed to build async runtime: {e}");
            let _ = status_handle.set_service_status(ok_status(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                ServiceExitCode::ServiceSpecific(1),
            ));
            return;
        }
    };

    let _ = status_handle.set_service_status(ok_status(
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        ServiceExitCode::Win32(0),
    ));

    let exit_code = runtime.block_on(crate::run_core(stop.clone()));
    match exit_code {
        Ok(()) => {
            let _ = status_handle.set_service_status(ok_status(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                ServiceExitCode::Win32(0),
            ));
        }
        Err(e) => {
            tracing::error!("Service core failed: {e}");
            let _ = status_handle.set_service_status(ok_status(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                ServiceExitCode::ServiceSpecific(1),
            ));
        }
    }
}
