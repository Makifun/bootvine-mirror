use std::future::pending;

use bootvine_screen::boot_model::Scope;
use futures::{StreamExt, stream, stream::FuturesUnordered};
use tracing::{debug, info, warn};

use crate::{
    boot_feed::BootTracker,
    link_error::LinkFailure,
    monotonic_clock::monotonic_now,
    systemd_bus::{BusConnection, UserManagerLink},
    systemd_terms::{
        BootChange, BootvineUnitKey, JobType, ManagerInstance, RootRequest, SystemdManagerStage,
        UnitKind, UnitName, UserId,
    },
};

const USER_MANAGER_TEMPLATE: &str = "user";

pub(crate) struct UserManagerFeed {
    user: UserId,
    service: BootvineUnitKey,
    connection: Box<BusConnection>,
    tracker: BootTracker,
}

pub(crate) struct UserManagerWake {
    user: UserId,
    waited: Result<Vec<BootChange>, LinkFailure>,
}

struct StoppingUserManager {
    user: UserId,
    service: BootvineUnitKey,
}

enum UserManagerOpening {
    Followed {
        feed: Box<UserManagerFeed>,
        changes: Vec<BootChange>,
    },
    Gone,
}

struct FollowingProgress<'feeds> {
    feeds: &'feeds mut Vec<UserManagerFeed>,
    changes: Vec<BootChange>,
}

fn stopping_user_manager(system_change: &BootChange) -> Option<StoppingUserManager> {
    let BootChange::QueueJob {
        unit,
        kind: JobType::Stop,
        ..
    } = system_change
    else {
        return None;
    };
    let BootvineUnitKey {
        manager: ManagerInstance::System,
        name:
            UnitName::Instance {
                template,
                instance,
                kind: UnitKind::Service,
            },
    } = unit
    else {
        return None;
    };
    if template != USER_MANAGER_TEMPLATE {
        return None;
    }
    let user = instance
        .parse()
        .inspect_err(|error| {
            warn!(unit = %unit, error = %error, "the user manager service names no numeric user");
        })
        .ok()?;
    Some(StoppingUserManager {
        user,
        service: unit.clone(),
    })
}

impl BootTracker {
    async fn start_watching_user_manager(
        &mut self,
        connection: &mut BusConnection,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        connection.subscribe().await?;
        let jobs = connection.list_jobs().await?;
        let tracked_changes = self
            .collect_changes(
                connection,
                jobs.iter().map(|job| job.unit.clone()).collect(),
                async |tracker, connection, unit| {
                    let tracked = tracker.track(connection, &unit).await?;
                    Ok(tracked.into_change().into_iter().collect())
                },
            )
            .await?;
        let job_orderings = self.listed_job_orderings(connection, &jobs).await?;
        let queued_at = monotonic_now();
        Ok(tracked_changes
            .into_iter()
            .chain(
                jobs.into_iter()
                    .map(|job| self.queued_job_change(job, queued_at)),
            )
            .chain(job_orderings)
            .collect())
    }
}

impl UserManagerFeed {
    async fn open(stopping: StoppingUserManager) -> Result<UserManagerOpening, LinkFailure> {
        let UserManagerLink::Reached(mut connection) =
            BusConnection::open_user_manager(stopping.user).await?
        else {
            return Ok(UserManagerOpening::Gone);
        };
        let mut tracker = BootTracker::new(
            SystemdManagerStage::Shutdown,
            Scope::User,
            RootRequest::ManagerDefault,
            Vec::new(),
        );
        let changes = match tracker.start_watching_user_manager(&mut connection).await {
            Err(LinkFailure::Disconnected | LinkFailure::CallTimedOut) => {
                return Ok(UserManagerOpening::Gone);
            }
            watched => watched?,
        };
        Ok(UserManagerOpening::Followed {
            feed: Box::new(Self {
                user: stopping.user,
                service: stopping.service,
                connection,
                tracker,
            }),
            changes,
        })
    }

    async fn wake(&mut self) -> UserManagerWake {
        UserManagerWake {
            user: self.user,
            waited: self
                .tracker
                .wait_for_bus_or_journal(&mut self.connection)
                .await,
        }
    }

    async fn received_changes(
        &mut self,
        waited: Result<Vec<BootChange>, LinkFailure>,
    ) -> Result<Vec<BootChange>, LinkFailure> {
        let finished_journal_reads = waited?;
        self.tracker
            .process_signals(&mut self.connection, finished_journal_reads)
            .await
    }

    fn ordered_under_service(&self, mut changes: Vec<BootChange>) -> Vec<BootChange> {
        let queued_units: Vec<BootvineUnitKey> = changes
            .iter()
            .filter_map(|change| match change {
                BootChange::QueueJob { unit, .. } => Some(unit.clone()),
                BootChange::TrackUnit { .. }
                | BootChange::UpdateActivity { .. }
                | BootChange::OrderJob { .. }
                | BootChange::FinishJob { .. }
                | BootChange::ReasonFailure { .. }
                | BootChange::ExplainFailure { .. }
                | BootChange::SetRoot(_)
                | BootChange::SetHandoff(_)
                | BootChange::SetOrigin(_)
                | BootChange::ReachMilestone { .. }
                | BootChange::ForgetJobs(_)
                | BootChange::ReportManager(_)
                | BootChange::ManagerExited { .. }
                | BootChange::ViewerDenied
                | BootChange::BootFinished => None,
            })
            .collect();
        if !queued_units.is_empty() {
            changes.push(BootChange::OrderJob {
                waiter: self.service.clone(),
                waits_for: queued_units,
            });
        }
        changes
    }

    fn forgotten_jobs(self) -> BootChange {
        BootChange::ForgetJobs(self.tracker.unit_paths.into_values().collect())
    }
}

pub(crate) async fn user_manager_wake(feeds: &mut [UserManagerFeed]) -> UserManagerWake {
    let mut waits: FuturesUnordered<_> = feeds.iter_mut().map(UserManagerFeed::wake).collect();
    match waits.next().await {
        Some(wake) => wake,
        None => pending().await,
    }
}

pub(crate) async fn changes_after_wake(
    feeds: &mut Vec<UserManagerFeed>,
    wake: UserManagerWake,
) -> Result<Vec<BootChange>, LinkFailure> {
    let Some(position) = feeds.iter().position(|feed| feed.user == wake.user) else {
        return Ok(Vec::new());
    };
    let mut feed = feeds.swap_remove(position);
    match feed.received_changes(wake.waited).await {
        Err(LinkFailure::Disconnected | LinkFailure::CallTimedOut) => {
            info!(user = %feed.user, "the user manager exited");
            Ok(vec![feed.forgotten_jobs()])
        }
        received => {
            let changes = feed.ordered_under_service(received?);
            feeds.push(feed);
            Ok(changes)
        }
    }
}

pub(crate) async fn follow_stopping_user_managers(
    feeds: &mut Vec<UserManagerFeed>,
    system_changes: &[BootChange],
) -> Result<Vec<BootChange>, LinkFailure> {
    let stopping_managers: Vec<StoppingUserManager> = system_changes
        .iter()
        .filter_map(stopping_user_manager)
        .filter(|stopping| !feeds.iter().any(|feed| feed.user == stopping.user))
        .collect();
    let opening = FollowingProgress {
        feeds,
        changes: Vec::new(),
    };
    let progress = stream::iter(stopping_managers)
        .fold(Ok(opening), |progress, stopping| async move {
            let mut progress: FollowingProgress = progress?;
            let user = stopping.user;
            match UserManagerFeed::open(stopping).await? {
                UserManagerOpening::Followed { feed, changes } => {
                    info!(user = %user, "following the user manager while it stops");
                    progress.changes.extend(feed.ordered_under_service(changes));
                    progress.feeds.push(*feed);
                }
                UserManagerOpening::Gone => {
                    debug!(user = %user, "the user manager is already gone");
                }
            }
            Ok::<_, LinkFailure>(progress)
        })
        .await?;
    Ok(progress.changes)
}
