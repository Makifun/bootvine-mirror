use bootvine_screen::{
    boot_model::{JobType, Scope},
    phases::viewer_succession::ConsoleSuccessor,
};

use crate::{
    link_error::LinkFailure, phases::maintenance_shell::SHELL_UNITS, systemd_bus::BusConnection,
};

const VIEWER_UNIT: &str = "bootvine.service";

pub(crate) async fn queried_console_successor() -> Result<ConsoleSuccessor, LinkFailure> {
    let jobs = BusConnection::open(Scope::System)
        .await?
        .list_jobs()
        .await?;
    let shell_starting = jobs.iter().any(|job| {
        matches!(job.kind, JobType::Start | JobType::Restart)
            && SHELL_UNITS.contains(&job.unit.as_str())
    });
    let viewer_starting = jobs.iter().any(|job| {
        matches!(job.kind, JobType::Start | JobType::Restart) && job.unit == VIEWER_UNIT
    });
    Ok(if shell_starting {
        ConsoleSuccessor::Shell
    } else if viewer_starting {
        ConsoleSuccessor::FollowingViewer
    } else {
        ConsoleSuccessor::EarlierTerminal
    })
}
