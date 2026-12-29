use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    io,
    iter::{self, once},
    pin::pin,
    process,
    time::{Duration, Instant},
};

use bootvine_screen::boot_model::{
    BootProgress, JournalExcerpt, Scope, UnitDescription, UnitTimeouts,
};
use bootvine_service_manager::unit_facts::{BootvineJobDirection, UnitStateReport};
use futures::{FutureExt, Stream, StreamExt, future::select, stream, stream::FuturesUnordered};
use tokio::{
    task::{JoinHandle, spawn_blocking},
    time::sleep,
};
use tracing::{debug, info, warn};
use zbus::OwnedObjectPath;

use crate::{
    bootvine_runs::WATCHING_MESSAGE,
    descriptor_streams::{CarriedItem, DirectoryWatch, directory_changes, unfold_carrying},
    failure_reason::{FailureReason, ReportedFailure},
    journal_tail::settled_unit_messages,
    link_error::{LinkError, LinkFailure},
    monotonic_clock::monotonic_now,
    phases::{
        console_handover::HANDOFF_UNIT,
        kernel_module_loading::MODULE_LOADING_UNIT,
        real_root_switch::{RootSwitch, RootSwitchOutcome},
        system_shutdown::SHUTDOWN_ROOT,
    },
    systemd_bus::{
        BusConnection, FetchedUnit, JobListing, JobOrdering, Signal, SignalBatch, StatusOutput,
        UnitLookup, UserspaceStart,
    },
    systemd_terms::{
        ActiveState, Activity, BootChange, BootvineUnitKey, JobId, JobResult, JobType, RootRequest,
        SystemdManagerStage, SystemdMilestone, UnitFacts,
    },
    user_manager_feed::{
        UserManagerFeed, UserManagerWake, changes_after_wake, follow_stopping_user_managers,
        user_manager_wake,
    },
};

const PRIVATE_SOCKET_DIRECTORY: &str = "/run/systemd";
const RECONNECT_BACKSTOP: Duration = Duration::from_millis(100);
const RECONNECT_PATIENCE: Duration = Duration::from_secs(60);
const JOURNAL_SETTLING_PATIENCE: Duration = Duration::from_secs(1);
const LOG_LINES_KEPT: usize = 6;
const JOURNAL_READ_PANICKED: &str = "reading the journal does not panic";
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ConnectAttempt {
    First,
    Again,
}

enum Link {
    Connected(Box<BusConnection>),
    Connecting {
        deadline: Instant,
        attempt: ConnectAttempt,
    },
    Finished,
}

impl Link {
    fn connecting(attempt: ConnectAttempt) -> Self {
        Self::Connecting {
            deadline: Instant::now() + RECONNECT_PATIENCE,
            attempt,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum FailedStateChange {
    Entered,
    NotEntered,
}

pub(crate) enum TrackedUnit {
    Known(BootvineUnitKey),
    New {
        facts: Box<UnitFacts>,
        activity: Activity,
    },
    NotLoaded(BootvineUnitKey),
}

impl TrackedUnit {
    fn name(&self) -> &BootvineUnitKey {
        match self {
            Self::Known(name) | Self::NotLoaded(name) => name,
            Self::New { facts, .. } => &facts.name,
        }
    }

    pub(crate) fn into_change(self) -> Option<BootChange> {
        match self {
            Self::Known(_) | Self::NotLoaded(_) => None,
            Self::New { facts, activity } => Some(BootChange::TrackUnit {
                facts: *facts,
                activity,
            }),
        }
    }
}

fn queued_units(signals: &[Signal]) -> impl Iterator<Item = &BootvineUnitKey> {
    signals.iter().filter_map(|signal| {
        if let Signal::JobNew { unit, .. } = signal {
            Some(unit)
        } else {
            None
        }
    })
}

struct WaitingJob {
    id: JobId,
    unit: BootvineUnitKey,
}

pub(crate) type FeedBatch = Result<Vec<BootChange>, LinkError>;

fn spawn_explanation(unit: BootvineUnitKey, reason: FailureReason) -> JoinHandle<BootChange> {
    spawn_blocking(move || {
        let journal_excerpt =
            settled_unit_messages(&unit.to_string(), LOG_LINES_KEPT, JOURNAL_SETTLING_PATIENCE)
                .inspect_err(|error| {
                    warn!(unit = %unit, error = %error, "could not read the journal of the unit");
                })
                .ok()
                .map_or(JournalExcerpt::Unreadable, JournalExcerpt::Lines);
        BootChange::ExplainFailure {
            unit,
            reason,
            journal_excerpt,
        }
    })
}

fn connected_inputs(changes: Vec<BootChange>) -> Vec<FeedBatch> {
    (!changes.is_empty())
        .then_some(Ok(changes))
        .into_iter()
        .collect()
}

pub(crate) struct BootTracker {
    scope: Scope,
    target: RootRequest,
    followed_units: Vec<BootvineUnitKey>,
    pub(crate) stage: SystemdManagerStage,
    pub(crate) unit_paths: HashMap<OwnedObjectPath, BootvineUnitKey>,
    queued_jobs: HashMap<BootvineUnitKey, JobId>,
    pub(crate) explained_failures: HashSet<BootvineUnitKey>,
    pub(crate) units_in_failed_state: HashSet<BootvineUnitKey>,
    pub(crate) root_switch: RootSwitch,
    pending_journal_reads: FuturesUnordered<JoinHandle<BootChange>>,
}

async fn reconnect_opportunity(socket_directory: io::Result<DirectoryWatch>) -> io::Result<()> {
    let changes = directory_changes(socket_directory?)?;
    select(pin!(changes).next(), pin!(sleep(RECONNECT_BACKSTOP))).await;
    Ok(())
}

struct BusFeed {
    link: Link,
    tracker: BootTracker,
    user_manager_feeds: Vec<UserManagerFeed>,
}

struct FeedProgress<'feed> {
    tracker: &'feed mut BootTracker,
    connection: &'feed mut BusConnection,
    changes: Vec<BootChange>,
}

impl BusFeed {
    fn new(
        stage: SystemdManagerStage,
        scope: Scope,
        target: RootRequest,
        followed_units: Vec<BootvineUnitKey>,
    ) -> Self {
        Self {
            link: Link::connecting(ConnectAttempt::First),
            tracker: BootTracker::new(stage, scope, target, followed_units),
            user_manager_feeds: Vec::new(),
        }
    }

    async fn next_inputs(&mut self) -> Option<Vec<FeedBatch>> {
        match &mut self.link {
            Link::Finished => None,
            Link::Connecting { deadline, attempt } => {
                let deadline = *deadline;
                let attempt = *attempt;
                Some(self.connect(deadline, attempt).await)
            }
            Link::Connected(connection) => {
                let (wake, _) = select(
                    pin!(
                        self.tracker
                            .wait_for_bus_or_journal(connection)
                            .map(ManagerWake::System)
                    ),
                    pin!(user_manager_wake(&mut self.user_manager_feeds).map(ManagerWake::User)),
                )
                .await
                .factor_first();
                let received = match wake {
                    ManagerWake::System(Ok(finished_journal_reads)) => {
                        async {
                            let mut changes = self
                                .tracker
                                .process_signals(connection, finished_journal_reads)
                                .await?;
                            changes.extend(connection.manager_report_changes().await?);
                            Ok(changes)
                        }
                        .await
                    }
                    ManagerWake::System(Err(error)) => Err(error),
                    ManagerWake::User(user_manager_wake) => {
                        changes_after_wake(&mut self.user_manager_feeds, user_manager_wake).await
                    }
                };
                let followed = async {
                    let mut changes = received?;
                    changes.extend(self.tracker.finished_journal_reads());
                    if self.tracker.stage == SystemdManagerStage::Shutdown {
                        let user_manager_changes =
                            follow_stopping_user_managers(&mut self.user_manager_feeds, &changes)
                                .await?;
                        changes.extend(user_manager_changes);
                    }
                    Ok(changes)
                }
                .await;
                Some(match followed {
                    Ok(changes) => connected_inputs(changes),
                    Err(LinkFailure::Disconnected) => self.lose_connection(),
                    Err(error) => {
                        self.link = Link::Finished;
                        vec![Err(error.into())]
                    }
                })
            }
        }
    }

    async fn open_watched(
        &mut self,
        attempt: ConnectAttempt,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let connecting_since = monotonic_now();
        let mut connection = BusConnection::open(self.tracker.scope).await?;
        let mut changes = self
            .tracker
            .start_watching(&mut connection, attempt)
            .await?;
        changes.extend(connection.manager_report_changes().await?);
        if self.tracker.stage == SystemdManagerStage::Shutdown {
            let user_manager_changes =
                follow_stopping_user_managers(&mut self.user_manager_feeds, &changes).await?;
            changes.extend(user_manager_changes);
        }
        info!(
            attempt = ?attempt,
            took_ms = u64::try_from(
                monotonic_now()
                    .checked_sub(connecting_since)
                    .expect("the monotonic clock moves forward")
                    .as_millis()
            )
            .expect("a connection opens within centuries"),
            "connected to the system manager"
        );
        self.link = Link::Connected(Box::new(connection));
        Ok(changes)
    }

    async fn connect(&mut self, deadline: Instant, attempt: ConnectAttempt) -> Vec<FeedBatch> {
        let socket_directory = DirectoryWatch::open(PRIVATE_SOCKET_DIRECTORY);
        match self.open_watched(attempt).await {
            Ok(changes) => vec![Ok(changes)],
            Err(LinkFailure::AccessDenied) if attempt == ConnectAttempt::Again => {
                info!("the system manager denies the calls of a viewer it did not start");
                self.link = Link::Finished;
                vec![Ok(vec![
                    BootChange::ReachMilestone {
                        milestone: SystemdMilestone::ManagerConnected,
                        at: monotonic_now(),
                    },
                    BootChange::ViewerDenied,
                ])]
            }
            Err(error) if Instant::now() < deadline => {
                debug!(error = %error, "systemd is not reachable yet, trying again");
                match reconnect_opportunity(socket_directory).await {
                    Ok(()) => Vec::new(),
                    Err(watch_error) => {
                        self.link = Link::Finished;
                        vec![Err(LinkFailure::SocketWatch(watch_error).into())]
                    }
                }
            }
            Err(error) => {
                self.link = Link::Finished;
                vec![Err(LinkFailure::ManagerUnreachable(Box::new(error)).into())]
            }
        }
    }

    fn lose_connection(&mut self) -> Vec<FeedBatch> {
        let at = monotonic_now();
        let tracker = &mut self.tracker;
        let root_switch = tracker.follow_root_switch();
        info!("lost the connection to the system manager");
        match root_switch {
            Err(error) => {
                self.link = Link::Finished;
                vec![Err(LinkFailure::from(error).into())]
            }
            Ok(RootSwitchOutcome::EnteredNewRoot) => {
                self.link = Link::connecting(ConnectAttempt::Again);
                vec![Ok(vec![BootChange::ReachMilestone {
                    milestone: SystemdMilestone::SwitchRootStarted,
                    at,
                }])]
            }
            Ok(RootSwitchOutcome::NotQueued) if tracker.stage == SystemdManagerStage::Shutdown => {
                self.link = Link::Finished;
                vec![Ok(vec![BootChange::ManagerExited { at }])]
            }
            Ok(RootSwitchOutcome::NotQueued) => {
                let tracked_units = tracker.unit_paths.drain().map(|(_, unit)| unit).collect();
                self.link = Link::connecting(ConnectAttempt::Again);
                vec![Ok(vec![BootChange::ForgetJobs(tracked_units)])]
            }
        }
    }
}

enum ManagerWake {
    System(Result<Vec<BootChange>, LinkFailure>),
    User(UserManagerWake),
}

enum FeedWakeReason<JournalRead> {
    BusSignals(Result<(), LinkFailure>),
    JournalRead(Option<JournalRead>),
}

impl BootTracker {
    pub(crate) fn new(
        stage: SystemdManagerStage,
        scope: Scope,
        target: RootRequest,
        followed_units: Vec<BootvineUnitKey>,
    ) -> Self {
        Self {
            scope,
            target,
            followed_units,
            stage,
            unit_paths: HashMap::new(),
            queued_jobs: HashMap::new(),
            explained_failures: HashSet::new(),
            units_in_failed_state: HashSet::new(),
            root_switch: RootSwitch::NotQueued,
            pending_journal_reads: FuturesUnordered::new(),
        }
    }

    pub(crate) async fn wait_for_bus_or_journal(
        &mut self,
        connection: &mut BusConnection,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        if self.pending_journal_reads.is_empty() {
            connection.wait_for_signals().await?;
            return Ok(Vec::new());
        }
        let (wake_reason, _) = select(
            pin!(
                connection
                    .wait_for_signals()
                    .map(FeedWakeReason::BusSignals)
            ),
            self.pending_journal_reads
                .next()
                .map(FeedWakeReason::JournalRead),
        )
        .await
        .factor_first();
        match wake_reason {
            FeedWakeReason::BusSignals(waited) => waited.map(|()| Vec::new()),
            FeedWakeReason::JournalRead(Some(read)) => Ok(vec![read.expect(JOURNAL_READ_PANICKED)]),
            FeedWakeReason::JournalRead(None) => Ok(Vec::new()),
        }
    }

    pub(crate) async fn process_signals(
        &mut self,
        connection: &mut BusConnection,
        finished_reads: Vec<BootChange>,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        match connection.take_signals()? {
            SignalBatch::Open(signals) => {
                self.arm_root_switch(queued_units(&signals))?;
                let mut changes = self
                    .collect_changes(connection, signals, async |tracker, connection, signal| {
                        tracker.changes_for(connection, signal).await
                    })
                    .await?;
                changes.extend(finished_reads);
                Ok(changes)
            }
            SignalBatch::Closed(signals) => {
                self.arm_root_switch(queued_units(&signals))?;
                Err(LinkFailure::Disconnected)
            }
        }
    }

    pub(crate) async fn collect_changes<Item>(
        &mut self,
        connection: &mut BusConnection,
        items: Vec<Item>,
        step: impl AsyncFn(&mut Self, &mut BusConnection, Item) -> Result<Vec<BootChange>, LinkFailure>,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let step = &step;
        let opening = FeedProgress {
            tracker: self,
            connection,
            changes: Vec::new(),
        };
        let progress = stream::iter(items)
            .fold(Ok(opening), |progress, item| async move {
                let mut progress: FeedProgress = progress?;
                let changes = step(progress.tracker, progress.connection, item).await?;
                progress.changes.extend(changes);
                Ok::<_, LinkFailure>(progress)
            })
            .await?;
        Ok(progress.changes)
    }

    pub(crate) async fn listed_job_orderings(
        &mut self,
        connection: &mut BusConnection,
        jobs: &[JobListing],
    ) -> Result<Vec<BootChange>, LinkFailure> {
        self.collect_changes(
            connection,
            jobs.iter()
                .map(|job| WaitingJob {
                    id: job.id,
                    unit: job.unit.clone(),
                })
                .collect(),
            async |_tracker, connection, waiting_job: WaitingJob| {
                Ok(match connection.jobs_waited_for(waiting_job.id).await? {
                    JobOrdering::Ordered(waited_jobs) => vec![BootChange::OrderJob {
                        waiter: waiting_job.unit,
                        waits_for: waited_jobs.into_iter().map(|job| job.unit).collect(),
                    }],
                    JobOrdering::JobGone => Vec::new(),
                })
            },
        )
        .await
    }

    async fn requested_root(
        &self,
        connection: &mut BusConnection,
    ) -> Result<BootvineUnitKey, LinkFailure> {
        let RootRequest::Named(target) = &self.target else {
            if self.stage != SystemdManagerStage::Shutdown {
                return Ok(connection
                    .manager_instance()
                    .unit_named(&connection.default_target().await?));
            }
            return Ok(connection.manager_instance().unit_named(SHUTDOWN_ROOT));
        };
        Ok(BootvineUnitKey {
            manager: connection.manager_instance(),
            name: target.name.clone(),
        })
    }

    async fn boot_progress_changes(
        &self,
        connection: &mut BusConnection,
        attempt: ConnectAttempt,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let progress = connection.boot_progress().await?;
        let origin = (attempt == ConnectAttempt::First).then(|| {
            BootChange::SetOrigin(match progress {
                BootProgress::InProgress => Duration::ZERO,
                BootProgress::Finished => monotonic_now(),
            })
        });
        let finished = match progress {
            BootProgress::InProgress => Vec::new(),
            BootProgress::Finished => self.boot_finished(),
        };
        Ok(origin.into_iter().chain(finished).collect())
    }

    async fn start_watching(
        &mut self,
        connection: &mut BusConnection,
        attempt: ConnectAttempt,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        if self.scope == Scope::System {
            connection
                .change_status_output(StatusOutput::Silent)
                .await?;
        }
        connection.subscribe().await?;
        let shutting_down = self.stage == SystemdManagerStage::Shutdown;
        let jobs: Vec<JobListing> = connection
            .list_jobs()
            .await?
            .into_iter()
            .filter(|job| {
                shutting_down || BootvineJobDirection::from(job.kind) == BootvineJobDirection::Start
            })
            .collect();
        self.arm_root_switch(jobs.iter().map(|job| &job.unit))?;
        let requested_root = self.requested_root(connection).await?;
        let boot_progress = self.boot_progress_changes(connection, attempt).await?;
        let tracked_root = self.track(connection, &requested_root).await?;
        let root = tracked_root.name().to_owned();
        let tracked_handoff = self
            .track(
                connection,
                &connection.manager_instance().unit_named(HANDOFF_UNIT),
            )
            .await?;
        let handoff = match &tracked_handoff {
            TrackedUnit::NotLoaded(_) => None,
            loaded @ (TrackedUnit::Known(_) | TrackedUnit::New { .. }) => {
                Some(BootChange::SetHandoff(loaded.name().to_owned()))
            }
        };
        let watched_units = jobs
            .iter()
            .map(|job| job.unit.clone())
            .chain(once(
                connection
                    .manager_instance()
                    .unit_named(MODULE_LOADING_UNIT),
            ))
            .chain(self.followed_units.clone())
            .collect();
        let tracked_changes = self
            .collect_changes(
                connection,
                watched_units,
                async |tracker, connection, unit| {
                    let tracked = tracker.track(connection, &unit).await?;
                    Ok(tracked.into_change().into_iter().collect())
                },
            )
            .await?;
        info!(
            unit = %root,
            stage = %self.stage,
            pid = process::id(),
            transport = %connection.transport(),
            "{WATCHING_MESSAGE}",
        );
        let job_orderings = self.listed_job_orderings(connection, &jobs).await?;
        let queued_at = monotonic_now();
        let connected_at = match connection.userspace_start().await? {
            UserspaceStart::Reported(started_at)
                if self.stage == SystemdManagerStage::Userspace =>
            {
                started_at
            }
            UserspaceStart::Reported(_) | UserspaceStart::Unreported => queued_at,
        };
        Ok(once(BootChange::ReachMilestone {
            milestone: SystemdMilestone::ManagerConnected,
            at: connected_at,
        })
        .chain(boot_progress)
        .chain(tracked_root.into_change())
        .chain(tracked_handoff.into_change())
        .chain(handoff)
        .chain(tracked_changes)
        .chain(once(BootChange::SetRoot(root)))
        .chain(
            jobs.into_iter()
                .map(|job| self.queued_job_change(job, queued_at)),
        )
        .chain(job_orderings)
        .collect())
    }

    pub(crate) fn queued_job_change(&mut self, job: JobListing, at: Duration) -> BootChange {
        self.queued_jobs.insert(job.unit.clone(), job.id);
        BootChange::QueueJob {
            unit: job.unit,
            kind: job.kind,
            at,
        }
    }

    fn finished_job_change(
        &mut self,
        id: JobId,
        unit: BootvineUnitKey,
        result: JobResult,
        at: Duration,
    ) -> Option<BootChange> {
        match self.queued_jobs.entry(unit) {
            Entry::Occupied(queued_job) if *queued_job.get() == id => {
                let (unit, _) = queued_job.remove_entry();
                Some(BootChange::FinishJob { unit, result, at })
            }
            Entry::Occupied(_) | Entry::Vacant(_) => None,
        }
    }

    pub(crate) async fn track(
        &mut self,
        connection: &mut BusConnection,
        unit: &BootvineUnitKey,
    ) -> Result<TrackedUnit, LinkFailure> {
        if self.unit_paths.values().any(|known| known == unit) {
            return Ok(TrackedUnit::Known(unit.clone()));
        }
        let UnitLookup::Loaded(fetched) = connection.fetch_unit(unit).await? else {
            return Ok(TrackedUnit::NotLoaded(unit.clone()));
        };
        let FetchedUnit {
            path,
            facts,
            activity,
        } = *fetched;
        if self.unit_paths.values().any(|known| *known == facts.name) {
            return Ok(TrackedUnit::Known(facts.name));
        }
        self.unit_paths.insert(path, facts.name.clone());
        Ok(TrackedUnit::New {
            facts: Box::new(facts),
            activity,
        })
    }

    async fn changes_for(
        &mut self,
        connection: &mut BusConnection,
        signal: Signal,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let at = monotonic_now();
        Ok(match signal {
            Signal::JobNew { id, job, unit } => {
                self.queue_new_job(connection, id, &job, unit, at).await?
            }
            Signal::JobRemoved { id, unit, result } => {
                let explanation = match result {
                    JobResult::Failed
                    | JobResult::Invalid
                    | JobResult::Assert
                    | JobResult::Timeout => {
                        self.explain_failure(connection, unit.clone(), result)
                            .await?
                    }
                    JobResult::Done
                    | JobResult::Skipped
                    | JobResult::Canceled
                    | JobResult::Collected
                    | JobResult::Dependency
                    | JobResult::Unsupported
                    | JobResult::Once
                    | JobResult::Frozen
                    | JobResult::Concurrency
                    | JobResult::Unknown => None,
                };
                self.finished_job_change(id, unit, result, at)
                    .into_iter()
                    .chain(explanation)
                    .collect()
            }
            Signal::UnitChanged { path, activity } => {
                let Some(unit) = self.unit_paths.get(&path).cloned() else {
                    return Ok(Vec::new());
                };
                let explanation = match self.follow_failed_state(&unit, activity) {
                    FailedStateChange::Entered => {
                        self.explain_failure(connection, unit.clone(), JobResult::Failed)
                            .await?
                    }
                    FailedStateChange::NotEntered => None,
                };
                once(BootChange::UpdateActivity { unit, activity })
                    .chain(explanation)
                    .collect()
            }
            Signal::BootFinished => self.boot_finished(),
        })
    }

    fn follow_failed_state(
        &mut self,
        unit: &BootvineUnitKey,
        activity: Activity,
    ) -> FailedStateChange {
        match activity.state {
            UnitStateReport::Reported(ActiveState::Failed)
                if self.units_in_failed_state.insert(unit.clone()) =>
            {
                FailedStateChange::Entered
            }
            UnitStateReport::Reported(ActiveState::Failed) | UnitStateReport::Unreported => {
                FailedStateChange::NotEntered
            }
            UnitStateReport::Reported(
                ActiveState::Activating
                | ActiveState::Active
                | ActiveState::Deactivating
                | ActiveState::Reloading
                | ActiveState::Inactive
                | ActiveState::Maintenance
                | ActiveState::Refreshing,
            ) => {
                self.units_in_failed_state.remove(unit);
                FailedStateChange::NotEntered
            }
        }
    }

    async fn explain_failure(
        &mut self,
        connection: &mut BusConnection,
        unit: BootvineUnitKey,
        job_result: JobResult,
    ) -> Result<Option<BootChange>, LinkFailure> {
        if !self.unit_paths.values().any(|known| *known == unit) {
            return Ok(None);
        }
        self.explained_failures.insert(unit.clone());
        let reason = match connection.failure_reason(&unit).await? {
            ReportedFailure::Service(service_failure) => FailureReason::Service(service_failure),
            ReportedFailure::NotReported => FailureReason::JobEnded(job_result),
        };
        self.pending_journal_reads
            .push(spawn_explanation(unit.clone(), reason.clone()));
        Ok(Some(BootChange::ReasonFailure { unit, reason }))
    }

    fn finished_journal_reads(&mut self) -> Vec<BootChange> {
        iter::from_fn(|| self.pending_journal_reads.next().now_or_never().flatten())
            .map(|read| read.expect(JOURNAL_READ_PANICKED))
            .collect()
    }

    async fn reload(
        &mut self,
        connection: &mut BusConnection,
        unit: &BootvineUnitKey,
    ) -> Result<TrackedUnit, LinkFailure> {
        let UnitLookup::Loaded(fetched) = connection.load_unit(unit).await? else {
            return Ok(TrackedUnit::New {
                facts: Box::new(UnitFacts {
                    name: unit.clone(),
                    description: UnitDescription::Missing,
                    timeouts: UnitTimeouts::default(),
                }),
                activity: Activity::default(),
            });
        };
        let FetchedUnit {
            path,
            facts,
            activity,
        } = *fetched;
        self.unit_paths.insert(path, facts.name.clone());
        Ok(TrackedUnit::New {
            facts: Box::new(facts),
            activity,
        })
    }

    async fn queue_new_job(
        &mut self,
        connection: &mut BusConnection,
        id: JobId,
        job: &OwnedObjectPath,
        unit: BootvineUnitKey,
        at: Duration,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let kind = connection.job_type(job).await?;
        if kind == JobType::Stop && self.stage != SystemdManagerStage::Shutdown {
            return Ok(Vec::new());
        }
        let tracked = match self.track(connection, &unit).await? {
            TrackedUnit::NotLoaded(unloaded) => self.reload(connection, &unloaded).await?,
            tracked @ (TrackedUnit::Known(_) | TrackedUnit::New { .. }) => tracked,
        };
        let unit = tracked.name().to_owned();
        let waited_jobs = match connection.jobs_waited_for(id).await? {
            JobOrdering::Ordered(waited_jobs) => waited_jobs,
            JobOrdering::JobGone => Vec::new(),
        };
        let waiting_jobs = match connection.jobs_waiting_on(id).await? {
            JobOrdering::Ordered(waiting_jobs) => waiting_jobs,
            JobOrdering::JobGone => Vec::new(),
        };
        let own_ordering = BootChange::OrderJob {
            waiter: unit.clone(),
            waits_for: waited_jobs.into_iter().map(|job| job.unit).collect(),
        };
        let orderings_of_waiters: Vec<BootChange> = waiting_jobs
            .into_iter()
            .map(|waiting_job| BootChange::OrderJob {
                waiter: waiting_job.unit,
                waits_for: vec![unit.clone()],
            })
            .collect();
        Ok(tracked
            .into_change()
            .into_iter()
            .chain(once(self.queued_job_change(
                JobListing {
                    id,
                    unit: unit.clone(),
                    kind,
                },
                at,
            )))
            .chain(once(own_ordering))
            .chain(orderings_of_waiters)
            .collect())
    }
}

pub(crate) fn boot_change_stream(
    stage: SystemdManagerStage,
    scope: Scope,
    target: RootRequest,
    followed_units: Vec<BootvineUnitKey>,
) -> impl Stream<Item = FeedBatch> + 'static {
    let feed = BusFeed::new(stage, scope, target, followed_units);
    unfold_carrying(feed, |mut feed| async move {
        let inputs = feed.next_inputs().await?;
        Some(CarriedItem {
            item: inputs,
            state: feed,
        })
    })
    .flat_map(stream::iter)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bootvine_screen::boot_model::{RootRequest, Scope};

    use super::BootTracker;
    use crate::{
        systemd_bus::JobListing,
        systemd_terms::{
            BootChange, JobId, JobResult, JobType, ManagerInstance, SystemdManagerStage,
        },
    };

    #[test]
    fn a_removed_job_that_was_replaced_does_not_finish_the_unit() {
        let mut tracker = BootTracker::new(
            SystemdManagerStage::Userspace,
            Scope::System,
            RootRequest::ManagerDefault,
            Vec::new(),
        );
        let emergency_shell = ManagerInstance::System.unit_named("emergency.service");
        tracker.queued_job_change(
            JobListing {
                id: JobId::from(1),
                unit: emergency_shell.clone(),
                kind: JobType::Start,
            },
            Duration::ZERO,
        );
        tracker.queued_job_change(
            JobListing {
                id: JobId::from(2),
                unit: emergency_shell.clone(),
                kind: JobType::Stop,
            },
            Duration::from_secs(1),
        );
        let replaced_job_removal = tracker.finished_job_change(
            JobId::from(1),
            emergency_shell.clone(),
            JobResult::Canceled,
            Duration::from_secs(2),
        );
        assert_eq!(replaced_job_removal, None);
        let replacing_job_removal = tracker.finished_job_change(
            JobId::from(2),
            emergency_shell.clone(),
            JobResult::Done,
            Duration::from_secs(3),
        );
        assert_eq!(
            replacing_job_removal,
            Some(BootChange::FinishJob {
                unit: emergency_shell,
                result: JobResult::Done,
                at: Duration::from_secs(3),
            })
        );
    }
}
