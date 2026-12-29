use std::time::Duration;

use bootvine_service_manager::service_manager::ServiceManager;

use super::{BootChange, BootTracker, RunEnding};
use crate::phases::console_handover::DisplayHandoff;

impl<Manager: ServiceManager> BootTracker<Manager> {
    #[must_use]
    pub fn screen_clock(&self, now: Duration) -> Duration {
        now.max(self.latest_report)
    }

    pub fn apply(&mut self, changes: Vec<BootChange<Manager>>) {
        changes.into_iter().for_each(|change| self.update(change));
        self.follow_module_loading();
    }

    pub fn update(&mut self, change: BootChange<Manager>) {
        match change {
            BootChange::TrackUnit { facts, activity } => self.track_unit(facts, activity),
            BootChange::UpdateActivity { unit, activity } => self.update_activity(&unit, activity),
            BootChange::QueueJob { id, unit, kind, at } => self.queue_job(id, &unit, kind, at),
            BootChange::OrderJob { waiter, waits_for } => self.order_job(&waiter, waits_for),
            BootChange::FinishJob {
                unit,
                id,
                result,
                at,
            } => self.finish_job(&unit, id, result, at),
            BootChange::ReasonFailure { unit, reason } => self.reason_failure(&unit, &reason),
            BootChange::ExplainFailure {
                unit,
                reason,
                journal_excerpt,
            } => self.explain_failure(&unit, &reason, journal_excerpt),
            BootChange::SetRoot(root) => self.set_root(root),
            BootChange::SetHandoff(unit) => {
                if let DisplayHandoff::ToUnit(handoff_unit) = &mut self.handoff {
                    *handoff_unit = unit;
                }
            }
            BootChange::SetOrigin(origin) => {
                self.origin = origin;
                self.latest_report = self.latest_report.max(origin);
            }
            BootChange::SwitchRoot { at } => self.switch_root(at),
            BootChange::ManagerConnected { at } => self.connect_in_real_root(at),
            BootChange::ForgetJobs(units) => self.forget_jobs(&units),
            BootChange::ManagerExited { at } => {
                let at = at.max(self.origin);
                self.latest_report = self.latest_report.max(at);
                self.run_ending = RunEnding::ManagerExited { at };
            }
            BootChange::BootFinished => self.run_ending = RunEnding::BootFinished,
        }
    }
}
