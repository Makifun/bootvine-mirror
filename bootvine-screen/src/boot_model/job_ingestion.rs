use std::{
    collections::{BTreeMap, BTreeSet, btree_map::Entry},
    time::Duration,
};

use bootvine_service_manager::{
    boot_timeline::{BootTimeline, FailureReasonOf, JobResultOf, JobTypeOf, UnitNameOf},
    service_manager::UnitVocabulary,
};
use tracing::info;

use super::{
    Activity, BootTracker, BootvineBootEnd, BootvineDisplayHandover, BootvineEarlierPhases,
    BootvineJobDirection, BootvineManagerReport, BootvineOwnPhase, BootvinePhase,
    BootvinePhaseDrawing, BootvineRootSwitchMark, BootvineUnitProgress, BootvineUnitRole,
    BootvineUnitStatus, BootvineUnwaitedUnits, FailedUnit, FailureCause, FailureExplanation,
    FinishedPhase, FinishedPhaseTree, FinishedRun, JobFailure, JobProgress, JournalExcerpt,
    JournalLines, PendingJob, Root, RunEnding, RunOutcome, Tally, TransitionTime, UnitFacts,
    UnitRecord, unit_facts::display_label,
};
use crate::{
    phases::console_handover::DisplayHandoff, screen_glyphs::nerd_icons::CONSOLE_HANDOVER_ICON,
};

const SMALLEST_TIME_STEP: Duration = Duration::from_nanos(1);

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    #[must_use]
    pub fn new(phase: Timeline::Phase) -> Self {
        let handoff = match Timeline::phase_drawing(phase).display_handover {
            BootvineDisplayHandover::Expected => {
                DisplayHandoff::ToUnit(Timeline::Manager::handoff_unit())
            }
            BootvineDisplayHandover::NotExpected => DisplayHandoff::NotExpected,
        };
        Self {
            phase: BootvinePhase::OfTimeline(phase),
            origin: Duration::ZERO,
            root: Root::Unresolved,
            failed: Vec::new(),
            finished_phases: Vec::new(),
            finished_runs: Vec::new(),
            handoff,
            run_ending: RunEnding::Ongoing,
            unit_milestones: Timeline::Manager::unit_milestones(),
            phase_units: Timeline::phase_units(),
            finished_units_in_earlier_roots: 0,
            finished_phase_trees: Vec::new(),
            finished_units_in_closed_phases: 0,
            failed_units_in_closed_phases: 0,
            shell_units: Timeline::Manager::shell_units(),
            shutdown_successor: Timeline::Manager::SHUTDOWN_SUCCESSOR.to_owned(),
            units: BTreeMap::new(),
            latest_report: Duration::ZERO,
            manager_report: BootvineManagerReport::Unreported,
        }
    }

    pub fn set_root(&mut self, root: UnitNameOf<Timeline>) {
        if self.root.unit() != Some(&root) {
            self.root = Root::Awaiting(root);
        }
    }

    pub fn track_unit(
        &mut self,
        facts: UnitFacts<Timeline::Manager>,
        activity: Activity<Timeline::Manager>,
    ) {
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

    pub fn update_activity(
        &mut self,
        unit: &UnitNameOf<Timeline>,
        activity: Activity<Timeline::Manager>,
    ) {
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

    fn record_failure(&mut self, unit: &UnitNameOf<Timeline>, label: String, failure: JobFailure) {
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

    pub fn reason_failure(
        &mut self,
        unit: &UnitNameOf<Timeline>,
        reason: &FailureReasonOf<Timeline>,
    ) {
        if let Some(failed) = self.failed.iter_mut().find(|failed| {
            failed.unit == *unit && failed.explanation == FailureExplanation::Unexplained
        }) {
            failed.explanation = FailureExplanation::Reasoned(reason.to_string());
        }
    }

    pub fn explain_failure(
        &mut self,
        unit: &UnitNameOf<Timeline>,
        reason: &FailureReasonOf<Timeline>,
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
        unit: &UnitNameOf<Timeline>,
        kind: JobTypeOf<Timeline>,
        at: Duration,
    ) {
        let Some(record) = self.units.get_mut(unit) else {
            return;
        };
        let already_queued = matches!(record.progress, JobProgress::Pending(queued_job) if queued_job.job_type == kind);
        if !already_queued {
            record.waits_for.clear();
            record.progress = JobProgress::Pending(PendingJob {
                queued_at: at,
                job_type: kind,
            });
            self.latest_report = self.latest_report.max(at);
        }
        if Timeline::Manager::job_direction(kind) == BootvineJobDirection::Start
            && self.root == Root::Awaiting(unit.clone())
        {
            self.root = Root::Queued(unit.clone());
        }
    }

    pub fn order_job(
        &mut self,
        waiter: &UnitNameOf<Timeline>,
        waits_for: impl IntoIterator<Item = UnitNameOf<Timeline>>,
    ) {
        if let Some(record) = self.units.get_mut(waiter) {
            record.waits_for.extend(waits_for);
        }
    }

    pub fn finish_job(
        &mut self,
        unit: &UnitNameOf<Timeline>,
        result: JobResultOf<Timeline>,
        at: Duration,
    ) {
        self.latest_report = self.latest_report.max(at);
        let Some(record) = self.units.get_mut(unit) else {
            return;
        };
        let JobProgress::Pending(job) = record.progress else {
            return;
        };
        record.progress = JobProgress::Removed {
            job_type: job.job_type,
            result,
            at,
        };
        let label = display_label(&record.facts);
        let unit_status = BootvineUnitStatus::from(&*record);
        let direction = Timeline::Manager::job_direction(job.job_type);
        let run_started = record.transition_started(direction);
        let unit_role = Timeline::Manager::unit_drawing(&record.facts.name).role;
        if let BootvineUnitStatus::Failed(failure) = unit_status {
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
                    BootvineUnitStatus::Failed(_) => RunOutcome::Failed,
                    BootvineUnitStatus::Waiting
                    | BootvineUnitStatus::Running { .. }
                    | BootvineUnitStatus::Finished { .. }
                    | BootvineUnitStatus::NoJob => RunOutcome::Ended,
                },
            });
        }
    }

    #[must_use]
    pub fn root_switch_mark(
        &self,
        phase: BootvinePhase<Timeline::Phase>,
    ) -> BootvineRootSwitchMark {
        Self::bootvine_phase_drawing(phase).root_switch_mark
    }

    #[must_use]
    pub fn phase_drawing(&self) -> BootvinePhaseDrawing {
        Self::bootvine_phase_drawing(self.phase)
    }

    #[must_use]
    pub fn bootvine_phase_drawing(phase: BootvinePhase<Timeline::Phase>) -> BootvinePhaseDrawing {
        match phase {
            BootvinePhase::OfTimeline(phase) => Timeline::phase_drawing(phase),
            BootvinePhase::OfBootvine(BootvineOwnPhase::ConsoleHandover) => BootvinePhaseDrawing {
                display_handover: BootvineDisplayHandover::Expected,
                unwaited_units: BootvineUnwaitedUnits::Drawn,
                boot_end: BootvineBootEnd::Possible,
                earlier_phases: BootvineEarlierPhases::Carried,
                root_switch_mark: BootvineRootSwitchMark::Unmarked,
                nerd_icon: CONSOLE_HANDOVER_ICON,
            },
        }
    }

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

    pub(crate) fn finish_phase(
        &mut self,
        at: Duration,
        next_phase: BootvinePhase<Timeline::Phase>,
    ) {
        let started_at = self.phase_started_at();
        let reached_at = at.max(started_at);
        self.latest_report = self.latest_report.max(reached_at);
        let finished_units = self
            .units
            .values()
            .filter(|record| {
                matches!(
                    BootvineUnitStatus::from(*record),
                    BootvineUnitStatus::Finished { .. }
                )
            })
            .count();
        let finished_in_this_phase_since = self.running_phase_units_since();
        info!(
            finished_phase = %self.phase,
            next_phase = %next_phase,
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

    pub fn forget_jobs(&mut self, units: &[UnitNameOf<Timeline>]) {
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
            match BootvineUnitStatus::from(record) {
                BootvineUnitStatus::Running { .. } => tally.running += 1,
                BootvineUnitStatus::Waiting => tally.waiting += 1,
                BootvineUnitStatus::Finished { .. } => tally.done += 1,
                BootvineUnitStatus::Failed(_) | BootvineUnitStatus::NoJob => {}
            }
            tally
        })
    }
}
