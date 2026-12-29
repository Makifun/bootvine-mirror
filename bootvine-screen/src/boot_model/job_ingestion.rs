use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    time::Duration,
};

use bootvine_service_manager::service_manager::UnitVocabulary;
use tracing::info;

use super::{
    Activity, BootTracker, BootvineJobDirection, BootvineUnitProgress, BootvineUnitRole,
    FailedUnit, FailureCause, FailureExplanation, FinishedPhase, FinishedPhaseTree, FinishedRun,
    JobFailure, JobProgress, JournalExcerpt, JournalLines, ManagerVocabulary, PendingJob, Phase,
    Root, RunEnding, RunOutcome, Tally, TransitionTime, UnitFacts, UnitRecord, UnitStatus,
    unit_facts::display_label,
};
use crate::phases::console_handover::DisplayHandoff;

const SMALLEST_TIME_STEP: Duration = Duration::from_nanos(1);

impl<Manager: UnitVocabulary> BootTracker<Manager> {
    #[must_use]
    pub fn new(phase: Phase, vocabulary: &ManagerVocabulary<Manager>) -> Self {
        let handoff = match phase {
            Phase::InitrdModuleLoading
            | Phase::InitrdStartup
            | Phase::RealRootSwitch
            | Phase::StageTwoModuleLoading
            | Phase::StageTwoStartup
            | Phase::ConsoleHandover => DisplayHandoff::ToUnit(vocabulary.handoff_unit.clone()),
            Phase::UserSessionStartup | Phase::SystemShutdown => DisplayHandoff::NotExpected,
        };
        Self {
            phase,
            origin: Duration::ZERO,
            root: Root::Unresolved,
            failed: Vec::new(),
            finished_phases: Vec::new(),
            finished_runs: Vec::new(),
            handoff,
            run_ending: RunEnding::Ongoing,
            module_loading: vocabulary.module_loading.clone(),
            finished_units_in_earlier_roots: 0,
            finished_phase_trees: Vec::new(),
            finished_units_in_closed_phases: 0,
            failed_units_in_closed_phases: 0,
            shell_units: vocabulary.shell_units.clone(),
            shutdown_successor: vocabulary.shutdown_successor.clone(),
            units: BTreeMap::new(),
            latest_report: Duration::ZERO,
        }
    }

    pub fn set_root(&mut self, root: Manager::UnitName) {
        if self.root.unit() != Some(&root) {
            self.root = Root::Awaiting(root);
        }
    }

    pub fn track_unit(&mut self, facts: UnitFacts<Manager>, activity: Activity<Manager>) {
        let unit = facts.name.clone();
        match self.units.entry(unit.clone()) {
            Entry::Occupied(mut entry) => entry.get_mut().facts = facts,
            Entry::Vacant(entry) => {
                entry.insert(UnitRecord {
                    facts,
                    activity: Activity::default(),
                    progress: JobProgress::NoJob,
                    waits_for: BTreeSet::new(),
                });
            }
        }
        self.update_activity(&unit, activity);
    }

    pub fn update_activity(&mut self, unit: &Manager::UnitName, activity: Activity<Manager>) {
        let Some(record) = self.units.get_mut(unit) else {
            return;
        };
        record.activity = record.activity.merge(activity);
        self.latest_report = activity
            .reported_times()
            .fold(self.latest_report, Duration::max);
        if activity.state.progress() == BootvineUnitProgress::Failed {
            let label = display_label(&record.facts);
            self.record_failure(unit, label, JobFailure::Failed);
        }
    }

    fn record_failure(&mut self, unit: &Manager::UnitName, label: String, failure: JobFailure) {
        match self.failed.iter_mut().find(|failed| failed.unit == *unit) {
            Some(known) if failure != JobFailure::Failed => known.failure = failure,
            Some(_) => {}
            None => self.failed.push(FailedUnit {
                unit: unit.clone(),
                label,
                failure,
                explanation: FailureExplanation::Unexplained,
            }),
        }
    }

    pub fn reason_failure(&mut self, unit: &Manager::UnitName, reason: &Manager::FailureReason) {
        if let Some(failed) = self.failed.iter_mut().find(|failed| {
            failed.unit == *unit && failed.explanation == FailureExplanation::Unexplained
        }) {
            failed.explanation = FailureExplanation::Reasoned(reason.to_string());
        }
    }

    pub fn explain_failure(
        &mut self,
        unit: &Manager::UnitName,
        reason: &Manager::FailureReason,
        journal_excerpt: JournalExcerpt,
    ) {
        if let Some(failed) = self.failed.iter_mut().find(|failed| failed.unit == *unit) {
            failed.explanation = FailureExplanation::Explained(FailureCause {
                reason: reason.to_string(),
                journal_excerpt,
            });
        }
    }

    #[must_use]
    pub fn journal_lines(&self) -> JournalLines {
        if self.failed.iter().any(|failed| {
            failed.failure != JobFailure::Dependency
                && !matches!(failed.explanation, FailureExplanation::Explained(_))
        }) {
            JournalLines::Awaited
        } else {
            JournalLines::Complete
        }
    }

    pub fn queue_job(
        &mut self,
        id: Manager::JobId,
        unit: &Manager::UnitName,
        kind: Manager::JobType,
        at: Duration,
    ) {
        let Some(record) = self.units.get_mut(unit) else {
            return;
        };
        let already_queued =
            matches!(record.progress, JobProgress::Pending(queued_job) if queued_job.id == id);
        if !already_queued {
            record.waits_for.clear();
            record.progress = JobProgress::Pending(PendingJob {
                id,
                queued_at: at,
                job_type: kind,
            });
            self.latest_report = self.latest_report.max(at);
        }
        if Manager::job_direction(kind) == BootvineJobDirection::Start
            && self.root == Root::Awaiting(unit.clone())
        {
            self.root = Root::Queued(unit.clone());
        }
    }

    pub fn order_job(
        &mut self,
        waiter: &Manager::UnitName,
        waits_for: impl IntoIterator<Item = Manager::UnitName>,
    ) {
        if let Some(record) = self.units.get_mut(waiter) {
            record.waits_for.extend(waits_for);
        }
    }

    pub fn finish_job(
        &mut self,
        unit: &Manager::UnitName,
        id: Manager::JobId,
        result: Manager::JobResult,
        at: Duration,
    ) {
        self.latest_report = self.latest_report.max(at);
        let Some(record) = self.units.get_mut(unit) else {
            return;
        };
        let JobProgress::Pending(job) = record.progress else {
            return;
        };
        if job.id != id {
            return;
        }
        record.progress = JobProgress::Removed {
            job_type: job.job_type,
            result,
            at,
        };
        let label = display_label(&record.facts);
        let unit_status = UnitStatus::from(&*record);
        let direction = Manager::job_direction(job.job_type);
        let run_started = record.transition_started(direction);
        let unit_role = Manager::unit_drawing(&record.facts.name).role;
        if let UnitStatus::Failed(failure) = unit_status {
            self.record_failure(unit, label.clone(), failure);
        }
        if let TransitionTime::At(started_at) = run_started
            && direction != BootvineJobDirection::Unknown
            && (self.origin..=at).contains(&started_at)
            && unit_role == BootvineUnitRole::Work
        {
            self.finished_runs.push(FinishedRun {
                label,
                started_at,
                finished_at: at,
                outcome: match unit_status {
                    UnitStatus::Failed(_) => RunOutcome::Failed,
                    UnitStatus::Waiting
                    | UnitStatus::Running { .. }
                    | UnitStatus::Finished { .. }
                    | UnitStatus::NoJob => RunOutcome::Ended,
                },
            });
        }
    }

    #[must_use]
    pub fn phase_started_at(&self) -> Duration {
        self.finished_phases
            .last()
            .map_or(self.origin, |finished_phase| finished_phase.reached_at)
    }

    pub(crate) fn running_phase_units_since(&self) -> Duration {
        if self.finished_units_in_closed_phases == 0 {
            self.phase_started_at()
        } else {
            self.phase_started_at() + SMALLEST_TIME_STEP
        }
    }

    pub(crate) fn finish_phase(&mut self, at: Duration, next_phase: Phase) {
        let started_at = self.phase_started_at();
        let reached_at = at.max(started_at);
        self.latest_report = self.latest_report.max(reached_at);
        let finished_units = self
            .units
            .values()
            .filter(|record| matches!(UnitStatus::from(*record), UnitStatus::Finished { .. }))
            .count();
        let finished_in_this_phase_since = self.running_phase_units_since();
        info!(
            finished_phase = self.phase.label(),
            next_phase = next_phase.label(),
            took_ms = u64::try_from(
                reached_at
                    .checked_sub(started_at)
                    .expect("a phase ends at or after its start")
                    .as_millis()
            )
            .expect("a phase ends within centuries"),
            units = finished_units - self.finished_units_in_closed_phases,
            failed = self.failed.len() - self.failed_units_in_closed_phases,
            "phase finished"
        );
        self.finished_phase_trees.push(FinishedPhaseTree {
            phase: self.phase,
            tree_nodes: self.settled_forest(finished_in_this_phase_since),
        });
        self.finished_phases.push(FinishedPhase {
            phase: self.phase,
            finished_units: finished_units - self.finished_units_in_closed_phases,
            failed_units: self.failed.len() - self.failed_units_in_closed_phases,
            started_at,
            reached_at,
        });
        self.finished_units_in_closed_phases = finished_units;
        self.failed_units_in_closed_phases = self.failed.len();
        self.phase = next_phase;
    }

    pub fn forget_jobs(&mut self, units: &[Manager::UnitName]) {
        units.iter().for_each(|unit| {
            if let Some(record) = self.units.get_mut(unit)
                && matches!(record.progress, JobProgress::Pending(_))
            {
                record.progress = JobProgress::NoJob;
            }
        });
    }

    #[must_use]
    pub fn tally(&self) -> Tally {
        let carried = Tally {
            done: self.finished_units_in_earlier_roots,
            failed: self.failed.len(),
            ..Tally::default()
        };
        self.units.values().fold(carried, |mut tally, record| {
            match UnitStatus::from(record) {
                UnitStatus::Running { .. } => tally.running += 1,
                UnitStatus::Waiting => tally.waiting += 1,
                UnitStatus::Finished { .. } => tally.done += 1,
                UnitStatus::Failed(_) | UnitStatus::NoJob => {}
            }
            tally
        })
    }
}
