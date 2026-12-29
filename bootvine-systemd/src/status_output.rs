use std::{
    future::{Future, ready},
    pin::pin,
};

use bootvine_screen::{
    boot_model::{BootProgress, Scope},
    screen_components::watch_progress::StatusRelease,
};
use futures::{FutureExt, TryStreamExt, future::select};
use tokio::signal::unix::{Signal as OsSignal, SignalKind, signal};
use tracing::{info, warn};

use crate::{
    link_error::{LinkError, LinkFailure},
    systemd_bus::{BusConnection, Signal, StatusOutput},
};

async fn boot_finish_or_lost_connection() -> Result<(), LinkFailure> {
    let mut connection = BusConnection::open(Scope::System).await?;
    connection.subscribe().await?;
    if connection.boot_progress().await? == BootProgress::InProgress {
        connection
            .into_signal_batches()
            .try_any(|signals| {
                ready(
                    signals
                        .iter()
                        .any(|signal| matches!(signal, Signal::BootFinished)),
                )
            })
            .await?;
    }
    Ok(())
}

enum StatusWatchEnding {
    Terminated,
    BootFollowed(Result<(), LinkFailure>),
}

async fn termination_or_boot_finish(terminated: &mut OsSignal) -> Result<(), LinkFailure> {
    info!("the watch ended, staying until systemd reports the boot as finished");
    let (ending, _) = select(
        pin!(terminated.recv().map(|_| StatusWatchEnding::Terminated)),
        pin!(boot_finish_or_lost_connection().map(StatusWatchEnding::BootFollowed)),
    )
    .await
    .factor_first();
    match ending {
        StatusWatchEnding::BootFollowed(followed) => {
            info!("the boot finished, leaving the status output of systemd quiet until shutdown");
            followed
        }
        StatusWatchEnding::Terminated => {
            info!("terminated while waiting for the boot to finish");
            Ok(())
        }
    }
}

pub(crate) async fn restore_status_after_watch<Failure: From<LinkError>>(
    watch: impl Future<Output = Result<StatusRelease, Failure>>,
) -> Result<StatusRelease, Failure> {
    let mut terminated = signal(SignalKind::terminate())
        .map_err(|source| LinkError::from(LinkFailure::TerminationSignal(source)))?;
    let watched = watch.await;
    match watched {
        Ok(StatusRelease::Immediately) => change_status_output(StatusOutput::Configured)
            .await
            .map_err(LinkError::from)?,
        Ok(StatusRelease::AtShutdown) => termination_or_boot_finish(&mut terminated)
            .await
            .map_err(LinkError::from)?,
        Ok(StatusRelease::ByFollowingViewer | StatusRelease::ByRestartedViewer) => {}
        Err(watch_error) => {
            async {
                termination_or_boot_finish(&mut terminated).await?;
                change_status_output(StatusOutput::Configured).await
            }
            .await
            .inspect_err(|error| {
                warn!(error = %error, "could not restore the status output of systemd after the watch failed");
            })
            .ok();
            return Err(watch_error);
        }
    }
    watched
}

pub(crate) async fn change_status_output(output: StatusOutput) -> Result<(), LinkFailure> {
    BusConnection::open(Scope::System)
        .await?
        .change_status_output(output)
        .await
}
