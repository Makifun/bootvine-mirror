use std::time::Duration;

use super::{
    ActiveState, FailureKind, JobKind, JobOutcome, JobProgress, PendingJob, RunDeadline,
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
    Done(Completion),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Succeeded { at: Duration },
    Abandoned,
    Untouched,
}

impl UnitRecord {
    pub(super) fn transition_started(&self, kind: JobKind) -> TransitionTime {
        match kind {
            JobKind::TakesDown => self.activity.active_exit,
            JobKind::BringsUp | JobKind::Unknown => self.activity.inactive_exit,
        }
    }

    fn running_status(&self, job: PendingJob) -> UnitStatus {
        let since = match self.transition_started(job.kind) {
            TransitionTime::At(started_at) => started_at,
            TransitionTime::Unreported => job.queued_at,
        };
        let timeouts = self.facts.timeouts;
        let transition_limit = match job.kind {
            JobKind::TakesDown => timeouts.stop,
            JobKind::BringsUp | JobKind::Unknown => timeouts.start,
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
            (JobProgress::Untouched, _) => Self::Done(Completion::Untouched),
            (
                JobProgress::Pending(job),
                ActiveState::Activating | ActiveState::Deactivating | ActiveState::Reloading,
            ) => record.running_status(job),
            (JobProgress::Pending(_), ActiveState::Failed) => Self::Failed(FailureKind::Broke),
            (
                JobProgress::Pending(_),
                ActiveState::Unknown | ActiveState::Active | ActiveState::Inactive,
            ) => Self::Waiting,
            (JobProgress::Finished { outcome, .. }, _) => match outcome {
                JobOutcome::Succeeded { at } => Self::Done(Completion::Succeeded { at }),
                JobOutcome::Abandoned => Self::Done(Completion::Abandoned),
                JobOutcome::Failed(kind) => Self::Failed(kind),
            },
        }
    }
}
