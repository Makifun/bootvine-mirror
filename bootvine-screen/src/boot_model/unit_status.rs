use std::time::Duration;

use bootvine_service_manager::{boot_timeline::BootTimeline, service_manager::UnitVocabulary};

use super::{
    BootvineJobDirection, BootvineJobEnding, BootvineUnitProgress, JobFailure, JobProgress,
    PendingJob, RunDeadline, TransitionTime, UnitRecord,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnitStatus {
    Waiting,
    Running {
        queued_at: Duration,
        since: Duration,
        deadline: RunDeadline,
    },
    Failed(JobFailure),
    Finished {
        ending: BootvineJobEnding,
        at: Duration,
    },
    NoJob,
}

impl<Timeline: BootTimeline> UnitRecord<Timeline> {
    pub(super) fn transition_started(&self, direction: BootvineJobDirection) -> TransitionTime {
        match direction {
            BootvineJobDirection::Stop => self.activity.active_exit,
            BootvineJobDirection::Start | BootvineJobDirection::Unknown => {
                self.activity.inactive_exit
            }
        }
    }

    fn running_status(&self, job: PendingJob<Timeline>) -> UnitStatus {
        let direction = Timeline::Manager::job_direction(job.job_type);
        let since = match self.transition_started(direction) {
            TransitionTime::At(started_at) => started_at,
            TransitionTime::Unreported => job.queued_at,
        };
        let timeouts = self.facts.timeouts;
        let transition_limit = match direction {
            BootvineJobDirection::Stop => timeouts.stop,
            BootvineJobDirection::Start | BootvineJobDirection::Unknown => timeouts.start,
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

impl<Timeline: BootTimeline> From<&UnitRecord<Timeline>> for UnitStatus {
    fn from(record: &UnitRecord<Timeline>) -> Self {
        match (record.progress, record.activity.state.progress()) {
            (JobProgress::NoJob, _) => Self::NoJob,
            (
                JobProgress::Pending(job),
                BootvineUnitProgress::Starting | BootvineUnitProgress::Changing,
            ) => record.running_status(job),
            (JobProgress::Pending(_), BootvineUnitProgress::Failed) => {
                Self::Failed(JobFailure::Failed)
            }
            (
                JobProgress::Pending(_),
                BootvineUnitProgress::NotStarted | BootvineUnitProgress::Started,
            ) => Self::Waiting,
            (JobProgress::Removed { result, at, .. }, _) => {
                match Timeline::Manager::job_ending(result) {
                    BootvineJobEnding::Failed(failure) => Self::Failed(failure),
                    ending @ (BootvineJobEnding::Done | BootvineJobEnding::Dropped) => {
                        Self::Finished { ending, at }
                    }
                }
            }
        }
    }
}
