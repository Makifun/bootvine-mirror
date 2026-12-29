use bootvine_screen::{boot_model::Scope, phases::viewer_succession::ConsoleSuccessor};
use bootvine_service_manager::unit_facts::BootvineJobDirection;

use crate::{
    link_error::LinkFailure, phases::maintenance_shell::SHELL_UNITS, systemd_bus::BusConnection,
    systemd_terms::UnitName,
};

const VIEWER_UNIT: &str = "bootvine.service";

pub(crate) async fn queried_console_successor() -> Result<ConsoleSuccessor, LinkFailure> {
    let jobs = BusConnection::open(Scope::System)
        .await?
        .list_jobs()
        .await?;
    let shell_starting = jobs.iter().any(|job| {
        BootvineJobDirection::from(job.kind) == BootvineJobDirection::Start
            && SHELL_UNITS.map(UnitName::from).contains(&job.unit.name)
    });
    let viewer_starting = jobs.iter().any(|job| {
        BootvineJobDirection::from(job.kind) == BootvineJobDirection::Start
            && job.unit.name == UnitName::from(VIEWER_UNIT)
    });
    Ok(if shell_starting {
        ConsoleSuccessor::Shell
    } else if viewer_starting {
        ConsoleSuccessor::FollowingViewer
    } else {
        ConsoleSuccessor::EarlierTerminal
    })
}
