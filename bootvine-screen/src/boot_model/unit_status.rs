use std::time::Duration;

use super::{
    ActiveState, FailureKind, JobProgress, JobResult, JobType, PendingJob, RunDeadline,
    TransitionTime, UnitRecord,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitStatus {
    Waiting,
    Running {
        queued_at: Duration,
        since: Duration,
        deadline: RunDeadline,
    },
    Failed(FailureKind),
    Finished {
        result: JobResult,
        at: Duration,
    },
    NoJob,
}

impl UnitRecord {
    pub(super) fn transition_started(&self, kind: JobType) -> TransitionTime {
        match kind {
            JobType::Stop => self.activity.active_exit,
            JobType::Start | JobType::Unknown => self.activity.inactive_exit,
        }
    }

    fn running_status(&self, job: PendingJob) -> UnitStatus {
        let since = match self.transition_started(job.job_type) {
            TransitionTime::At(started_at) => started_at,
            TransitionTime::Unreported => job.queued_at,
        };
        let timeouts = self.facts.timeouts;
        let transition_limit = match job.job_type {
            JobType::Stop => timeouts.stop,
            JobType::Start | JobType::Unknown => timeouts.start,
        };
        UnitStatus::Running {
            queued_at: job.queued_at,
            since,
            deadline: transition_limit
                .deadline_from(since)
                .min(timeouts.job_running.deadline_from(since))
                .min(timeouts.job.deadline_from(job.queued_at)),
        }
    }
}

impl From<&UnitRecord> for UnitStatus {
    fn from(record: &UnitRecord) -> Self {
        match (record.progress, record.activity.state) {
            (JobProgress::NoJob, _) => Self::NoJob,
            (
                JobProgress::Pending(job),
                ActiveState::Activating | ActiveState::Deactivating | ActiveState::Reloading,
            ) => record.running_status(job),
            (JobProgress::Pending(_), ActiveState::Failed) => Self::Failed(FailureKind::Failed),
            (
                JobProgress::Pending(_),
                ActiveState::Unknown | ActiveState::Active | ActiveState::Inactive,
            ) => Self::Waiting,
            (JobProgress::Removed { result, at, .. }, _) => match result {
                JobResult::Failed => Self::Failed(FailureKind::Failed),
                JobResult::Timeout => Self::Failed(FailureKind::Timeout),
                JobResult::Dependency => Self::Failed(FailureKind::Dependency),
                JobResult::Done
                | JobResult::Skipped
                | JobResult::Canceled
                | JobResult::Collected => Self::Finished { result, at },
            },
        }
    }
}
