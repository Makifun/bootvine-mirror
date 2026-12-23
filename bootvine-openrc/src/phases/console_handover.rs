use std::io;

use bootvine_screen::phases::console_handover::DisplayManager;

use crate::state_directory::{OpenrcPaths, ServiceState, read_snapshot};

pub(crate) const HANDOFF_SERVICE: &str = "display-manager";

pub(crate) fn read_display_manager(paths: &OpenrcPaths) -> io::Result<DisplayManager> {
    Ok(match read_snapshot(paths)?.service_state(HANDOFF_SERVICE) {
        ServiceState::Starting | ServiceState::Started => DisplayManager::Running,
        ServiceState::Stopped
        | ServiceState::Inactive
        | ServiceState::Stopping
        | ServiceState::Failed => DisplayManager::NotRunning,
    })
}
