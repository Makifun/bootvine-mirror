use std::mem;

use bootvine_screen::{
    boot_model::{BootProgress, RootRequest, RunRequest, Scope},
    boot_view::console_palette::ConsoleLook,
    screen_components::watch_progress::{StatusRelease, WatchEnding, WatchProgress},
    screen_settings::{color_scheme::Colors, config_file::Timing},
};
use bootvine_service_manager::{
    boot_timeline::{BootTimeline, ManagerStageOf},
    console_session_error::ConsoleSessionError,
    service_manager::{BootFeed, ConsoleInteraction, ServiceManager},
};
use rustix::stdio::stdin;
use tracing::{info, info_span, warn};

use crate::{
    console_session::{
        console_takeover::StdinTerminal,
        live_runtime::{LiveRuntime, LiveSettings, StartedScreen},
        saved_console_state::console_runtime,
        screen_loop::run_screen,
    },
    monotonic_clock::monotonic_now,
    phases::{maintenance_shell::print_shell_summary, viewer_succession::record_finished_phases},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum DrawnFrames {
    NoneYet,
    Some,
}

pub struct Settings<Timeline: BootTimeline<Manager: ServiceManager>> {
    pub scope: Scope,
    pub request: RunRequest,
    pub target: RootRequest<Timeline::Manager>,
    pub timing: Timing,
    pub colors: Colors,
    pub hosted_look: ConsoleLook,
}

pub fn run<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: Timeline::Manager,
    settings: &Settings<Timeline>,
) -> Result<StatusRelease, <Timeline::Manager as BootFeed>::ManagerError> {
    let host = match StdinTerminal::try_from(stdin()) {
        Ok(StdinTerminal::VirtualConsole(_)) => "virtual-terminal",
        Ok(StdinTerminal::OtherTerminal) => "hosted-terminal",
        Ok(StdinTerminal::NotATerminal) | Err(_) => "no-terminal",
    };
    let _viewer = info_span!(
        "viewer",
        host,
        scope = ?settings.scope,
        run = ?settings.request,
    )
    .entered();
    console_runtime()?.block_on(watch_with(service_manager, settings))
}

async fn watch_with<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: Timeline::Manager,
    settings: &Settings<Timeline>,
) -> Result<StatusRelease, <Timeline::Manager as BootFeed>::ManagerError> {
    let request = settings.request;
    if settings.scope == Scope::System
        && request == RunRequest::Boot
        && service_manager.boot_progress().await? == BootProgress::Finished
    {
        info!("boot already finished, leaving the console alone");
        return Ok(StatusRelease::Immediately);
    }
    let stage = service_manager.manager_stage(settings.scope, request);
    watch_live_boot(service_manager, settings, stage).await
}

async fn watch_live_boot<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: Timeline::Manager,
    settings: &Settings<Timeline>,
    stage: ManagerStageOf<Timeline>,
) -> Result<StatusRelease, <Timeline::Manager as BootFeed>::ManagerError> {
    match settings.scope {
        Scope::System => {
            service_manager
                .clone()
                .quiet_status_output_during(watch_on_console(service_manager, settings, stage))
                .await
        }
        Scope::User => watch_on_console(service_manager, settings, stage).await,
    }
}

async fn watch_on_console<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: Timeline::Manager,
    settings: &Settings<Timeline>,
    stage: ManagerStageOf<Timeline>,
) -> Result<StatusRelease, <Timeline::Manager as BootFeed>::ManagerError> {
    let abandoning_manager = service_manager.clone();
    let StartedScreen {
        mut runtime,
        mut model,
    } = LiveRuntime::<Timeline>::start(
        service_manager,
        LiveSettings {
            scope: settings.scope,
            stage,
            target: settings.target.clone(),
            colors: settings.colors,
            timing: settings.timing,
            hosted_look: settings.hosted_look.clone(),
        },
    )?;
    let mut terminal = ratatui::try_init().map_err(ConsoleSessionError::from)?;
    let inputs = runtime.inputs()?;
    let mut forget_own_writes = runtime.own_writes_forgetter();
    let viewer_started = monotonic_now();
    let mut drawn_frames = DrawnFrames::NoneYet;
    let frame_drawn = || {
        if drawn_frames == DrawnFrames::NoneYet {
            drawn_frames = DrawnFrames::Some;
            info!(
                took_ms = u64::try_from(
                    monotonic_now()
                        .checked_sub(viewer_started)
                        .expect("the monotonic clock moves forward")
                        .as_millis()
                )
                .expect("a viewer draws its first frame within centuries"),
                "drew the first frame"
            );
        }
        forget_own_writes();
    };
    let outcome = run_screen(
        &mut model,
        inputs,
        |command| runtime.perform(command),
        |deadline, asker| abandoning_manager.password_abandoned(deadline, asker),
        monotonic_now,
        frame_drawn,
        &mut terminal,
    )
    .await;
    match (&outcome, &model.watch_progress) {
        (Ok(()), WatchProgress::Ended(WatchEnding::ViewerFollows)) => {
            record_finished_phases(&model.boot_screen.boot_tracker.finished_phases)?;
            return Ok(StatusRelease::ByFollowingViewer);
        }
        (Ok(()), WatchProgress::Ended(WatchEnding::ViewerRestarts)) => {
            record_finished_phases(&model.boot_screen.boot_tracker.finished_phases)?;
            return Ok(StatusRelease::ByRestartedViewer);
        }
        (Ok(()) | Err(_), _) => {}
    }
    let restored = ratatui::try_restore();
    match outcome {
        Err(cause) => {
            restored
                .inspect_err(|error| {
                    warn!(error = %error, "could not restore the terminal after the watch failed");
                })
                .ok();
            return Err(cause);
        }
        Ok(()) => restored.map_err(ConsoleSessionError::from)?,
    }
    print_shell_summary(&model, monotonic_now()).map_err(ConsoleSessionError::from)?;
    match mem::replace(&mut model.watch_progress, WatchProgress::Watching) {
        WatchProgress::Ended(WatchEnding::BootCompleted) => Ok(StatusRelease::AtShutdown),
        WatchProgress::Ended(WatchEnding::ViewerLeft | WatchEnding::ShellTookOver) => {
            Ok(StatusRelease::Immediately)
        }
        WatchProgress::Ended(WatchEnding::ViewerFollows) => Ok(StatusRelease::ByFollowingViewer),
        WatchProgress::Ended(WatchEnding::ViewerRestarts) => Ok(StatusRelease::ByRestartedViewer),
        WatchProgress::Watching
        | WatchProgress::HandingOver { .. }
        | WatchProgress::SettlingForShell { .. } => {
            unreachable!("the screen loop returns only once the watch has ended")
        }
    }
}
