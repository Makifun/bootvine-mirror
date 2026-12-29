use crate::{openrc_runlevels::OpenrcStage, phases::system_shutdown::SHUTDOWN_RUNLEVELS};

pub(crate) const PROMPTING_SERVICES: [&str; 1] = ["dmcrypt"];
pub(crate) const BOOT_RUNLEVELS: [&str; 3] = ["sysinit", "boot", "default"];

pub(crate) fn milestone_runlevels(stage: OpenrcStage) -> &'static [&'static str] {
    match stage {
        OpenrcStage::Shutdown => &SHUTDOWN_RUNLEVELS,
        OpenrcStage::Boot | OpenrcStage::UserServices => &BOOT_RUNLEVELS,
    }
}
