use std::{
    fs::OpenOptions,
    io,
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
};

use bootvine_screen::boot_model::{RootRequest, RunRequest, Scope};
use bootvine_service_manager::{
    console_session_error::ConsoleSessionError, service_manager::ServiceManager,
};
use futures::{
    StreamExt, TryStreamExt,
    future::{ready, try_join},
    stream::select,
};
use rustix::{fs::OFlags, io::Errno, stdio::stdin};
use tracing::{debug, info};

use crate::{
    console_session::{
        console_takeover::{BOOTVINE_TERMINAL_NUMBER, StdinTerminal, VIRTUAL_TERMINAL_PREFIX},
        saved_console_state::{console_runtime, save_console_state},
        stream_sources::foreground_terminal_switches,
        virtual_console_ioctls::{
            activate_virtual_console, active_virtual_console, leave_drawing_to_display_server,
        },
    },
    monotonic_clock::monotonic_now,
};

enum ForegroundEvent {
    TerminalActivated(u16),
    JobsChanged,
}

fn console_errno(errno: Errno) -> ConsoleSessionError {
    ConsoleSessionError::from(io::Error::from(errno))
}

pub fn take_shutdown_console<Manager: ServiceManager>(
    service_manager: &Manager,
) -> Result<(), Manager::ManagerError> {
    save_console_state()?;
    let silenced_status_output = async {
        let asked_at = monotonic_now();
        service_manager.silence_status_output().await?;
        debug!(
            took_ms = u64::try_from(
                monotonic_now()
                    .checked_sub(asked_at)
                    .expect("the monotonic clock moves forward")
                    .as_millis()
            )
            .expect("the service manager answers within centuries"),
            "silenced the status output of the service manager"
        );
        Ok(())
    };
    let console_in_front = async {
        let stdin_terminal = StdinTerminal::try_from(stdin()).map_err(console_errno)?;
        let own = match stdin_terminal {
            StdinTerminal::VirtualConsole(own) => own,
            StdinTerminal::NotATerminal => BOOTVINE_TERMINAL_NUMBER,
            StdinTerminal::OtherTerminal => return Ok(()),
        };
        let own_terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOCTTY.bits().cast_signed())
            .open(format!("{VIRTUAL_TERMINAL_PREFIX}{own}"))
            .map_err(ConsoleSessionError::from)?;
        let Some(terminal_switches) =
            foreground_terminal_switches().map_err(ConsoleSessionError::from)?
        else {
            return Ok(());
        };
        let phase = service_manager.starting_phase(Scope::System, RunRequest::Shutdown);
        let job_changes = service_manager
            .boot_changes(phase, Scope::System, RootRequest::ManagerDefault)
            .map(|changed| changed.map(|_| ForegroundEvent::JobsChanged));
        let activations = terminal_switches.map(|switched| {
            switched
                .map(ForegroundEvent::TerminalActivated)
                .map_err(|error| Manager::ManagerError::from(ConsoleSessionError::from(error)))
        });
        let in_front = active_virtual_console(own_terminal.as_fd()).map_err(console_errno)?;
        if in_front == own {
            debug!(
                vt = own,
                "the own console is already in front for the shutdown"
            );
            return Ok(());
        }
        info!(
            vt = own,
            from = in_front,
            "taking the console for the shutdown"
        );
        if stdin_terminal == StdinTerminal::NotATerminal {
            leave_drawing_to_display_server(own_terminal.as_fd()).map_err(console_errno)?;
            info!(
                vt = own,
                "left the frame of the earlier terminal on screen for the hosting terminal"
            );
        }
        activate_virtual_console(own_terminal.as_fd(), own).map_err(console_errno)?;
        select(activations, job_changes)
            .try_take_while(|foreground_event| {
                ready(Ok(!matches!(
                    foreground_event,
                    ForegroundEvent::TerminalActivated(active) if *active == own
                )))
            })
            .try_for_each(|_| {
                ready(
                    activate_virtual_console(own_terminal.as_fd(), own)
                        .map_err(|errno| console_errno(errno).into()),
                )
            })
            .await
    };
    console_runtime()?
        .block_on(try_join(silenced_status_output, console_in_front))
        .map(|((), ())| ())
}
