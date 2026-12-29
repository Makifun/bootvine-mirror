use std::{
    collections::{HashMap, HashSet},
    num::ParseIntError,
    time::Duration,
};

use bootvine_service_manager::{
    boot_phase::{RunRequest, Scope},
    replayed_run,
    unit_facts::{
        BootvineJobDirection, BootvineJobEnding, JobFailure, TransitionTime, UnitDescription,
        UnitStateReport, UnitTimeouts,
    },
};
use futures::{StreamExt, stream};
use sdjournal::{EntryRef, Journal, SdJournalError};

use crate::{
    journal_tail::{JournalFieldError, JournalReadError, current_boot_id, field_text},
    link_error::{LinkError, LinkFailure},
    phases::{console_handover::HANDOFF_UNIT, system_shutdown::SHUTDOWN_ROOT},
    systemd_bus::{BusConnection, UnitLookup},
    systemd_link::SystemdLink,
    systemd_terms::{
        ActiveState, Activity, BootChange, BootvineUnitKey, JobResult, JobType, ManagerInstance,
        SystemdManagerStage, SystemdMilestone, UnitFacts,
    },
};

type ReplayedRun = replayed_run::ReplayedRun<SystemdLink>;
type ReplayedStep = replayed_run::ReplayedStep<SystemdLink>;

const JOURNAL_STARTED_MESSAGE_ID: &str = "f77379a8490b408bbe5f6940505a777b";
const SHUTDOWN_REQUEST_UNITS: [&str; 5] = [
    "reboot.target",
    "poweroff.target",
    "halt.target",
    "kexec.target",
    "soft-reboot.target",
];
const MANAGER_PROCESS: &str = "1";
const INITRD_RUNTIME_SCOPE: &str = "initrd";
const INITRD_ROOT: &str = "initrd.target";

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error(transparent)]
    JournalRead(#[from] JournalReadError),
    #[error("reading the journal: {0}")]
    Journal(#[from] SdJournalError),
    #[error("a job entry of the system manager: {0}")]
    Field(#[from] JournalFieldError),
    #[error("the job id of a journal entry is not a number: {0}")]
    JobId(#[from] ParseIntError),
    #[error(transparent)]
    Link(#[from] LinkError),
    #[error("the journal holds no boot {boots_back} boots back")]
    BootNotLogged { boots_back: usize },
    #[error(
        "the journal holds no jobs of the system manager for that boot; reading it may need root or the systemd-journal group"
    )]
    JobsNotLogged,
    #[error("the system manager logged no shutdown for that boot")]
    ShutdownNotLogged,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ManagerStage {
    Initrd,
    RealRoot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JobProgress {
    Began,
    Ended(JobResult),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct JobRecord {
    at: Duration,
    job: u32,
    kind: JobType,
    progress: JobProgress,
    unit: BootvineUnitKey,
    stage: ManagerStage,
}

impl TryFrom<&EntryRef> for JobRecord {
    type Error = ReplayError;

    fn try_from(entry: &EntryRef) -> Result<Self, ReplayError> {
        Ok(Self {
            at: Duration::from_micros(entry.monotonic_usec()),
            job: field_text(entry, "JOB_ID")?.parse()?,
            kind: JobType::from(field_text(entry, "JOB_TYPE")?),
            progress: match entry.get("JOB_RESULT") {
                Some(_) => JobProgress::Ended(JobResult::from(field_text(entry, "JOB_RESULT")?)),
                None => JobProgress::Began,
            },
            unit: ManagerInstance::System.unit_named(field_text(entry, "UNIT")?),
            stage: match entry.get("_RUNTIME_SCOPE") {
                Some(runtime_scope) if runtime_scope == INITRD_RUNTIME_SCOPE.as_bytes() => {
                    ManagerStage::Initrd
                }
                Some(_) | None => ManagerStage::RealRoot,
            },
        })
    }
}

fn replayed_boot_id(journal: &Journal, boots_back: usize) -> Result<String, ReplayError> {
    if boots_back == 0 {
        return Ok(current_boot_id()?);
    }
    let mut query = journal.query();
    query.or_group(|group| {
        group.match_exact("MESSAGE_ID", JOURNAL_STARTED_MESSAGE_ID.as_bytes());
    });
    let boot_ids = query.iter()?.try_fold(
        Vec::new(),
        |mut boot_ids: Vec<String>, entry| -> Result<_, ReplayError> {
            let entry = entry?;
            let boot_id = field_text(&entry, "_BOOT_ID")?;
            if !boot_ids.iter().any(|known| known == boot_id) {
                boot_ids.push(boot_id.to_owned());
            }
            Ok(boot_ids)
        },
    )?;
    let Some(boot_id) = boot_ids.into_iter().rev().nth(boots_back) else {
        return Err(ReplayError::BootNotLogged { boots_back });
    };
    Ok(boot_id)
}

fn since_shutdown_was_queued(job_records: Vec<JobRecord>) -> Result<Vec<JobRecord>, ReplayError> {
    let Some(first_shutdown_job) = job_records
        .iter()
        .rev()
        .find(|record| {
            record.kind == JobType::Start
                && SHUTDOWN_REQUEST_UNITS.iter().any(|request_unit| {
                    record.unit == ManagerInstance::System.unit_named(request_unit)
                })
        })
        .map(|request_record| request_record.job)
    else {
        return Err(ReplayError::ShutdownNotLogged);
    };
    Ok(job_records
        .into_iter()
        .filter(|record| record.job >= first_shutdown_job)
        .collect())
}

fn logged_job_records(journal: &Journal, boot_id: &str) -> Result<Vec<JobRecord>, ReplayError> {
    let mut query = journal.query();
    query.or_group(|group| {
        group.match_exact("_PID", MANAGER_PROCESS.as_bytes());
        group.match_exact("_BOOT_ID", boot_id.as_bytes());
        group.match_present("JOB_ID");
    });
    query
        .iter()?
        .map(|entry| JobRecord::try_from(&entry?))
        .collect()
}

fn logged_run_records(
    request: RunRequest,
    boots_back: usize,
) -> Result<Vec<JobRecord>, ReplayError> {
    let journal = Journal::open_default()?;
    let boot_id = replayed_boot_id(&journal, boots_back)?;
    let job_records = logged_job_records(&journal, &boot_id)?;
    let run_records: Vec<JobRecord> = match request {
        RunRequest::Boot => job_records
            .into_iter()
            .filter(|record| {
                BootvineJobDirection::from(record.kind) != BootvineJobDirection::Stop
                    && !matches!(
                        (record.kind, record.progress),
                        (
                            JobType::Restart | JobType::TryRestart,
                            JobProgress::Ended(_)
                        )
                    )
            })
            .collect(),
        RunRequest::Shutdown => since_shutdown_was_queued(job_records)?,
    };
    if run_records.is_empty() {
        return Err(ReplayError::JobsNotLogged);
    }
    Ok(run_records)
}

fn until_root_reached(
    mut boot_records: Vec<JobRecord>,
    real_root: &BootvineUnitKey,
) -> Vec<JobRecord> {
    let root_reached = boot_records.iter().position(|record| {
        record.stage == ManagerStage::RealRoot
            && record.unit == *real_root
            && matches!(record.progress, JobProgress::Ended(_))
    });
    if let Some(reached_index) = root_reached {
        boot_records.truncate(reached_index + 1);
    }
    boot_records
}

fn waiting_activity(kind: JobType) -> Activity {
    Activity {
        state: match BootvineJobDirection::from(kind) {
            BootvineJobDirection::Stop => UnitStateReport::Reported(ActiveState::Active),
            BootvineJobDirection::Start | BootvineJobDirection::Unknown => {
                UnitStateReport::Unreported
            }
        },
        ..Activity::default()
    }
}

fn begun_activity(kind: JobType, at: Duration) -> Activity {
    match BootvineJobDirection::from(kind) {
        BootvineJobDirection::Stop => Activity {
            state: UnitStateReport::Reported(ActiveState::Deactivating),
            active_exit: TransitionTime::At(at),
            ..Activity::default()
        },
        BootvineJobDirection::Start | BootvineJobDirection::Unknown => Activity {
            state: UnitStateReport::Reported(ActiveState::Activating),
            inactive_exit: TransitionTime::At(at),
            ..Activity::default()
        },
    }
}

fn ended_activity(kind: JobType, result: JobResult, at: Duration) -> Activity {
    let started = match (
        BootvineJobEnding::from(result),
        BootvineJobDirection::from(kind),
    ) {
        (BootvineJobEnding::Failed(JobFailure::Failed | JobFailure::Timeout), _) => {
            return Activity {
                state: UnitStateReport::Reported(ActiveState::Failed),
                ..Activity::default()
            };
        }
        (BootvineJobEnding::Done, BootvineJobDirection::Start | BootvineJobDirection::Unknown) => {
            TransitionTime::At(at)
        }
        (BootvineJobEnding::Done, BootvineJobDirection::Stop)
        | (BootvineJobEnding::Dropped | BootvineJobEnding::Failed(JobFailure::Dependency), _) => {
            TransitionTime::Unreported
        }
    };
    Activity {
        state: UnitStateReport::Reported(match started {
            TransitionTime::At(_) => ActiveState::Active,
            TransitionTime::Unreported => ActiveState::Inactive,
        }),
        active_enter: started,
        ..Activity::default()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReplayedUnit {
    facts: UnitFacts,
    waits_for: Vec<BootvineUnitKey>,
}

struct ReplayedSurroundings<'run> {
    request: RunRequest,
    default_target: &'run BootvineUnitKey,
    handoff: HandoffLogged,
    facts_by_unit: &'run HashMap<BootvineUnitKey, ReplayedUnit>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HandoffLogged {
    Logged,
    NotLogged,
}

impl ReplayedSurroundings<'_> {
    fn root(&self, stage: ManagerStage) -> BootvineUnitKey {
        match (self.request, stage) {
            (RunRequest::Shutdown, _) => ManagerInstance::System.unit_named(SHUTDOWN_ROOT),
            (RunRequest::Boot, ManagerStage::Initrd) => {
                ManagerInstance::System.unit_named(INITRD_ROOT)
            }
            (RunRequest::Boot, ManagerStage::RealRoot) => self.default_target.clone(),
        }
    }
}

struct ReplayProgress {
    stage: ManagerStage,
    tracked_units: HashSet<BootvineUnitKey>,
    open_jobs: HashSet<u32>,
    steps: Vec<ReplayedStep>,
}

impl ReplayProgress {
    fn track(
        &mut self,
        unit: &BootvineUnitKey,
        kind: JobType,
        surroundings: &ReplayedSurroundings<'_>,
    ) -> Vec<BootChange> {
        if !self.tracked_units.insert(unit.clone()) {
            return Vec::new();
        }
        let replayed_unit = surroundings
            .facts_by_unit
            .get(unit)
            .expect("the facts of every replayed unit were fetched");
        vec![
            BootChange::TrackUnit {
                facts: replayed_unit.facts.clone(),
                activity: waiting_activity(kind),
            },
            BootChange::OrderJob {
                waiter: unit.clone(),
                waits_for: replayed_unit.waits_for.clone(),
            },
        ]
    }

    fn connection_changes(
        &mut self,
        at: Duration,
        surroundings: &ReplayedSurroundings<'_>,
    ) -> Vec<BootChange> {
        let root = surroundings.root(self.stage);
        let tracked_root = self.track(&root, JobType::Start, surroundings);
        let handoff_changes = match (surroundings.handoff, surroundings.request) {
            (HandoffLogged::Logged, RunRequest::Boot) => {
                let handoff_unit = ManagerInstance::System.unit_named(HANDOFF_UNIT);
                self.track(&handoff_unit, JobType::Start, surroundings)
                    .into_iter()
                    .chain([BootChange::SetHandoff(handoff_unit)])
                    .collect()
            }
            (HandoffLogged::NotLogged, _) | (_, RunRequest::Shutdown) => Vec::new(),
        };
        [BootChange::ReachMilestone {
            milestone: SystemdMilestone::ManagerConnected,
            at,
        }]
        .into_iter()
        .chain(tracked_root)
        .chain(handoff_changes)
        .chain([BootChange::SetRoot(root)])
        .collect()
    }

    fn enter_real_root(&mut self, at: Duration, surroundings: &ReplayedSurroundings<'_>) {
        let switched_at = self.steps.last().map_or(at, |last_step| last_step.at);
        self.steps.push(ReplayedStep {
            at: switched_at,
            changes: vec![BootChange::ReachMilestone {
                milestone: SystemdMilestone::SwitchRootStarted,
                at: switched_at,
            }],
        });
        self.stage = ManagerStage::RealRoot;
        self.tracked_units.clear();
        self.open_jobs.clear();
        let changes = self.connection_changes(at, surroundings);
        self.steps.push(ReplayedStep { at, changes });
    }

    fn replay(mut self, record: &JobRecord, surroundings: &ReplayedSurroundings<'_>) -> Self {
        if record.stage != self.stage && record.stage == ManagerStage::RealRoot {
            self.enter_real_root(record.at, surroundings);
        }
        let tracked = self.track(&record.unit, record.kind, surroundings);
        let queued = self
            .open_jobs
            .insert(record.job)
            .then(|| BootChange::QueueJob {
                unit: record.unit.clone(),
                kind: record.kind,
                at: record.at,
            });
        let progressed = match record.progress {
            JobProgress::Began => vec![BootChange::UpdateActivity {
                unit: record.unit.clone(),
                activity: begun_activity(record.kind, record.at),
            }],
            JobProgress::Ended(result) => {
                self.open_jobs.remove(&record.job);
                vec![
                    BootChange::UpdateActivity {
                        unit: record.unit.clone(),
                        activity: ended_activity(record.kind, result, record.at),
                    },
                    BootChange::FinishJob {
                        unit: record.unit.clone(),
                        result,
                        at: record.at,
                    },
                ]
            }
        };
        self.steps.push(ReplayedStep {
            at: record.at,
            changes: tracked
                .into_iter()
                .chain(queued)
                .chain(progressed)
                .collect(),
        });
        self
    }
}

fn replayed_from_records(
    records: &[JobRecord],
    surroundings: &ReplayedSurroundings<'_>,
) -> ReplayedRun {
    let first_record = records.first().expect("a replayed run has job records");
    let started_at = first_record.at;
    let mut opening = ReplayProgress {
        stage: first_record.stage,
        tracked_units: HashSet::new(),
        open_jobs: HashSet::new(),
        steps: Vec::new(),
    };
    let origin = match surroundings.request {
        RunRequest::Boot => Duration::ZERO,
        RunRequest::Shutdown => started_at,
    };
    let opening_changes = [BootChange::SetOrigin(origin)]
        .into_iter()
        .chain(opening.connection_changes(started_at, surroundings))
        .collect();
    let mut steps = records
        .iter()
        .fold(opening, |progress, record| {
            progress.replay(record, surroundings)
        })
        .steps;
    let ended_at = records
        .last()
        .map_or(started_at, |last_record| last_record.at);
    steps.push(ReplayedStep {
        at: ended_at,
        changes: vec![match surroundings.request {
            RunRequest::Boot => BootChange::BootFinished,
            RunRequest::Shutdown => BootChange::ManagerExited { at: ended_at },
        }],
    });
    ReplayedRun {
        starting_stage: match (surroundings.request, first_record.stage) {
            (RunRequest::Shutdown, _) => SystemdManagerStage::Shutdown,
            (RunRequest::Boot, ManagerStage::Initrd) => SystemdManagerStage::Initrd,
            (RunRequest::Boot, ManagerStage::RealRoot) => SystemdManagerStage::Userspace,
        },
        started_at,
        opening_changes,
        steps,
    }
}

fn with_initrd_units_under_root(
    mut facts_by_unit: HashMap<BootvineUnitKey, ReplayedUnit>,
    records: &[JobRecord],
) -> HashMap<BootvineUnitKey, ReplayedUnit> {
    let initrd_root = facts_by_unit
        .get_mut(&ManagerInstance::System.unit_named(INITRD_ROOT))
        .expect("the facts of the root of the initrd were fetched");
    if initrd_root.waits_for.is_empty() {
        let initrd_units: HashSet<BootvineUnitKey> = records
            .iter()
            .filter(|record| {
                record.stage == ManagerStage::Initrd
                    && record.unit != ManagerInstance::System.unit_named(INITRD_ROOT)
            })
            .map(|record| record.unit.clone())
            .collect();
        initrd_root.waits_for = initrd_units.into_iter().collect();
    }
    facts_by_unit
}

fn unloaded_unit_facts(name: BootvineUnitKey) -> UnitFacts {
    UnitFacts {
        name,
        description: UnitDescription::Missing,
        timeouts: UnitTimeouts::default(),
    }
}

struct FactsFetch {
    connection: BusConnection,
    facts_by_unit: HashMap<BootvineUnitKey, ReplayedUnit>,
}

async fn replayed_with_current_facts(
    request: RunRequest,
    logged_records: Vec<JobRecord>,
) -> Result<ReplayedRun, LinkFailure> {
    let mut connection = BusConnection::open(Scope::System).await?;
    let default_target_alias =
        ManagerInstance::System.unit_named(&connection.default_target().await?);
    let default_target = match connection.load_unit(&default_target_alias).await? {
        UnitLookup::Loaded(fetched) => fetched.facts.name,
        UnitLookup::NotLoaded => default_target_alias,
    };
    let records = match request {
        RunRequest::Boot => until_root_reached(logged_records, &default_target),
        RunRequest::Shutdown => logged_records,
    };
    let replayed_units: HashSet<BootvineUnitKey> = records
        .iter()
        .map(|record| record.unit.clone())
        .chain([
            ManagerInstance::System.unit_named(INITRD_ROOT),
            ManagerInstance::System.unit_named(SHUTDOWN_ROOT),
            default_target.clone(),
        ])
        .collect();
    let fetch = stream::iter(replayed_units)
        .fold(
            Ok(FactsFetch {
                connection,
                facts_by_unit: HashMap::new(),
            }),
            |fetch, unit| async move {
                let mut fetch: FactsFetch = fetch?;
                let replayed_unit = match fetch.connection.load_unit(&unit).await? {
                    UnitLookup::Loaded(fetched) => ReplayedUnit {
                        waits_for: match request {
                            RunRequest::Boot => {
                                fetch.connection.units_ordered_before(&fetched.path).await?
                            }
                            RunRequest::Shutdown => {
                                fetch.connection.units_ordered_after(&fetched.path).await?
                            }
                        },
                        facts: fetched.facts,
                    },
                    UnitLookup::NotLoaded => ReplayedUnit {
                        facts: unloaded_unit_facts(unit.clone()),
                        waits_for: Vec::new(),
                    },
                };
                fetch.facts_by_unit.insert(unit, replayed_unit);
                Ok::<_, LinkFailure>(fetch)
            },
        )
        .await?;
    let facts_by_unit = with_initrd_units_under_root(fetch.facts_by_unit, &records);
    let handoff_unit = ManagerInstance::System.unit_named(HANDOFF_UNIT);
    let handoff = if records.iter().any(|record| record.unit == handoff_unit) {
        HandoffLogged::Logged
    } else {
        HandoffLogged::NotLogged
    };
    Ok(replayed_from_records(
        &records,
        &ReplayedSurroundings {
            request,
            default_target: &default_target,
            handoff,
            facts_by_unit: &facts_by_unit,
        },
    ))
}

async fn replayed_over_link(
    request: RunRequest,
    logged_records: Vec<JobRecord>,
) -> Result<ReplayedRun, LinkError> {
    Ok(replayed_with_current_facts(request, logged_records).await?)
}

pub async fn replayed_run(
    request: RunRequest,
    boots_back: usize,
) -> Result<ReplayedRun, ReplayError> {
    let logged_records = logged_run_records(request, boots_back)?;
    Ok(replayed_over_link(request, logged_records).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT_TARGET: &str = "graphical.target";

    fn record(
        millis: u64,
        job: u32,
        kind: JobType,
        progress: JobProgress,
        unit: &str,
        stage: ManagerStage,
    ) -> JobRecord {
        JobRecord {
            at: Duration::from_millis(millis),
            job,
            kind,
            progress,
            unit: ManagerInstance::System.unit_named(unit),
            stage,
        }
    }

    fn facts_of(records: &[JobRecord]) -> HashMap<BootvineUnitKey, ReplayedUnit> {
        records
            .iter()
            .map(|record| record.unit.clone())
            .chain(
                [INITRD_ROOT, SHUTDOWN_ROOT, DEFAULT_TARGET]
                    .map(|written_name| ManagerInstance::System.unit_named(written_name)),
            )
            .fold(HashMap::new(), |mut facts_by_unit, unit| {
                facts_by_unit.insert(
                    unit.clone(),
                    ReplayedUnit {
                        facts: unloaded_unit_facts(unit),
                        waits_for: Vec::new(),
                    },
                );
                facts_by_unit
            })
    }

    fn replayed(request: RunRequest, records: &[JobRecord]) -> ReplayedRun {
        replayed_from_records(
            records,
            &ReplayedSurroundings {
                request,
                default_target: &ManagerInstance::System.unit_named(DEFAULT_TARGET),
                handoff: HandoffLogged::NotLogged,
                facts_by_unit: &facts_of(records),
            },
        )
    }

    fn all_changes(run: &ReplayedRun) -> Vec<&BootChange> {
        run.steps.iter().flat_map(|step| &step.changes).collect()
    }

    #[test]
    fn a_boot_switches_root_where_the_runtime_scope_changes() {
        let run = replayed(
            RunRequest::Boot,
            &[
                record(
                    900,
                    3,
                    JobType::Start,
                    JobProgress::Began,
                    "initrd-udevadm.service",
                    ManagerStage::Initrd,
                ),
                record(
                    1200,
                    3,
                    JobType::Start,
                    JobProgress::Ended(JobResult::Done),
                    "initrd-udevadm.service",
                    ManagerStage::Initrd,
                ),
                record(
                    4000,
                    40,
                    JobType::Start,
                    JobProgress::Ended(JobResult::Done),
                    DEFAULT_TARGET,
                    ManagerStage::RealRoot,
                ),
            ],
        );
        assert_eq!(run.starting_stage, SystemdManagerStage::Initrd);
        assert_eq!(run.started_at, Duration::from_millis(900));
        let changes = all_changes(&run);
        let position_of = |wanted: &BootChange| {
            changes
                .iter()
                .position(|change| *change == wanted)
                .expect("the replay holds the change")
        };
        let switched = position_of(&BootChange::ReachMilestone {
            milestone: SystemdMilestone::SwitchRootStarted,
            at: Duration::from_millis(1200),
        });
        let connected = position_of(&BootChange::ReachMilestone {
            milestone: SystemdMilestone::ManagerConnected,
            at: Duration::from_millis(4000),
        });
        assert!(switched < connected);
        assert!(
            connected
                < position_of(&BootChange::SetRoot(
                    ManagerInstance::System.unit_named(DEFAULT_TARGET)
                ))
        );
        assert_eq!(changes.last(), Some(&&BootChange::BootFinished));
    }

    #[test]
    fn a_job_logged_only_at_its_end_is_queued_and_finished_at_once() {
        let run = replayed(
            RunRequest::Boot,
            &[record(
                2000,
                7,
                JobType::Start,
                JobProgress::Ended(JobResult::Failed),
                "broken.service",
                ManagerStage::RealRoot,
            )],
        );
        let at = Duration::from_millis(2000);
        let changes = all_changes(&run);
        assert!(changes.contains(&&BootChange::QueueJob {
            unit: ManagerInstance::System.unit_named("broken.service"),
            kind: JobType::Start,
            at,
        }));
        assert!(changes.contains(&&BootChange::FinishJob {
            unit: ManagerInstance::System.unit_named("broken.service"),
            result: JobResult::Failed,
            at,
        }));
        assert!(changes.contains(&&BootChange::UpdateActivity {
            unit: ManagerInstance::System.unit_named("broken.service"),
            activity: ended_activity(JobType::Start, JobResult::Failed, at),
        }));
    }

    #[test]
    fn a_shutdown_replays_the_jobs_queued_with_its_request() {
        let since_request = since_shutdown_was_queued(vec![
            record(
                1000,
                12,
                JobType::Stop,
                JobProgress::Ended(JobResult::Done),
                "morning.service",
                ManagerStage::RealRoot,
            ),
            record(
                9000,
                81,
                JobType::Stop,
                JobProgress::Ended(JobResult::Done),
                "sshd.service",
                ManagerStage::RealRoot,
            ),
            record(
                9500,
                80,
                JobType::Start,
                JobProgress::Ended(JobResult::Done),
                "reboot.target",
                ManagerStage::RealRoot,
            ),
        ])
        .unwrap();
        assert_eq!(
            since_request
                .iter()
                .map(|record| record.unit.to_string())
                .collect::<Vec<_>>(),
            ["sshd.service", "reboot.target"]
        );
        let run = replayed(RunRequest::Shutdown, &since_request);
        assert_eq!(run.starting_stage, SystemdManagerStage::Shutdown);
        assert_eq!(
            all_changes(&run).last(),
            Some(&&BootChange::ManagerExited {
                at: Duration::from_millis(9500)
            })
        );
    }

    #[test]
    fn a_boot_without_a_logged_shutdown_has_no_shutdown_to_replay() {
        let outcome = since_shutdown_was_queued(vec![record(
            1000,
            12,
            JobType::Stop,
            JobProgress::Ended(JobResult::Done),
            "morning.service",
            ManagerStage::RealRoot,
        )]);
        assert!(matches!(outcome, Err(ReplayError::ShutdownNotLogged)));
    }
}
