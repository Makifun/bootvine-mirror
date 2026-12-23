use bootvine_screen::boot_model::JobType;

use crate::systemd_bus::JobListing;

pub(crate) const SHUTDOWN_SUCCESSOR: &str = "systemd-shutdown";
const SHUTDOWN_ROOTS: [&str; 5] = [
    "poweroff.target",
    "reboot.target",
    "halt.target",
    "kexec.target",
    "soft-reboot.target",
];
const SHUTDOWN_FALLBACK_ROOT: &str = "shutdown.target";

pub(crate) fn queued_shutdown_root(jobs: &[JobListing]) -> &'static str {
    SHUTDOWN_ROOTS
        .into_iter()
        .find(|root| {
            jobs.iter().any(|job| {
                job.unit == *root && matches!(job.kind, JobType::Start | JobType::Restart)
            })
        })
        .unwrap_or(SHUTDOWN_FALLBACK_ROOT)
}
