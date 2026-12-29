use std::{iter::once, time::Duration};

use bootvine_service_manager::{boot_timeline::BootTimeline, service_manager::UnitVocabulary};

use super::{
    BootvineJobDirection, BootvineJobEnding, BootvineUnitProgress, JobFailure, JobProgress,
    PendingJob, RunDeadline, TransitionTime, UnitRecord, UnitStateReport,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BootvineUnitStatus {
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

    pub(super) fn manager_words(&self) -> Vec<String> {
        let state_word = match self.activity.state {
            UnitStateReport::Reported(state) => vec![state.to_string()],
            UnitStateReport::Unreported => Vec::new(),
        };
        let mut words: Vec<String> = match self.progress {
            JobProgress::NoJob => state_word,
            JobProgress::Pending(pending_job) => once(pending_job.job_type.to_string())
                .chain(state_word)
                .collect(),
            JobProgress::Removed {
                job_type, result, ..
            } => vec![job_type.to_string(), result.to_string()],
        };
        words.dedup();
        words
    }

    fn running_status(&self, job: PendingJob<Timeline>) -> BootvineUnitStatus {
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
        BootvineUnitStatus::Running {
            queued_at: job.queued_at,
            since,
            deadline: transition_limit
                .deadline_from(since)
                .min(timeouts.job_running.deadline_from(since))
                .min(timeouts.job.deadline_from(job.queued_at)),
        }
    }
}

impl<Timeline: BootTimeline> From<&UnitRecord<Timeline>> for BootvineUnitStatus {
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
