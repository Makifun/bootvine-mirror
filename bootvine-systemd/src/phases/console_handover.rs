use bootvine_screen::{boot_model::Scope, phases::console_handover::DisplayManager};
use bootvine_service_manager::unit_facts::UnitStateReport;

use crate::{
    link_error::LinkFailure,
    systemd_bus::{BusConnection, UnitLookup},
    systemd_terms::{ActiveState, ManagerInstance},
};

pub(crate) const HANDOFF_UNIT: &str = "display-manager.service";

pub(crate) async fn queried_display_manager() -> Result<DisplayManager, LinkFailure> {
    let UnitLookup::Loaded(fetched) = BusConnection::open(Scope::System)
        .await?
        .fetch_unit(&ManagerInstance::System.unit_named(HANDOFF_UNIT))
        .await?
    else {
        return Ok(DisplayManager::NotRunning);
    };
    Ok(match fetched.activity.state {
        UnitStateReport::Reported(
            ActiveState::Active
            | ActiveState::Activating
            | ActiveState::Reloading
            | ActiveState::Refreshing,
        ) => DisplayManager::Running,
        UnitStateReport::Unreported
        | UnitStateReport::Reported(
            ActiveState::Deactivating
            | ActiveState::Failed
            | ActiveState::Inactive
            | ActiveState::Maintenance,
        ) => DisplayManager::NotRunning,
    })
}
