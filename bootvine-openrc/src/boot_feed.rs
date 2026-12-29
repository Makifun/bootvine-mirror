use std::{
    collections::{BTreeSet, HashSet},
    future::ready,
    io,
    time::Duration,
};

use bootvine_screen::boot_model::{
    Phase, TransitionTime, UnitDescription, UnitStateReport, UnitTimeouts,
};
use futures::{Stream, StreamExt, TryStreamExt, stream};

use crate::{
    dependency_tree::{DependencyTree, ServiceOrdering},
    monotonic_clock::monotonic_now,
    openrc_error::OpenrcError,
    openrc_terms::{Activity, BootChange, OpenrcUnit, UnitFacts},
    openrc_vocabulary::milestone_runlevels,
    state_directory::{
        OpenrcPaths, Runlevel, RunlevelChange, ServiceState, StateSnapshot, entry_names,
        read_dependency_cache, read_snapshot, state_changes,
    },
};

type FeedBatch = Result<Vec<BootChange>, OpenrcError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BootCompletion {
    Running,
    Reported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunlevelProgress {
    Reached,
    Pending,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootProgress {
    Settled,
    Pending,
}

pub(crate) struct BootFeed {
    dependency_tree: DependencyTree,
    milestone_runlevels: &'static [&'static str],
    tracked_services: HashSet<String>,
    queued_units: HashSet<OpenrcUnit>,
    previous_snapshot: StateSnapshot,
    completion: BootCompletion,
}

fn unit_facts(unit: OpenrcUnit) -> UnitFacts {
    UnitFacts {
        name: unit,
        description: UnitDescription::Missing,
        timeouts: UnitTimeouts::default(),
    }
}

fn services(names: Vec<String>) -> impl Iterator<Item = OpenrcUnit> {
    names.into_iter().map(OpenrcUnit::Service)
}

fn activity_entering(state: ServiceState, at: Duration) -> Activity {
    let entered = Activity {
        state: UnitStateReport::Reported(state),
        ..Activity::default()
    };
    match state {
        ServiceState::Starting => Activity {
            inactive_exit: TransitionTime::At(at),
            ..entered
        },
        ServiceState::Started | ServiceState::Inactive => Activity {
            active_enter: TransitionTime::At(at),
            ..entered
        },
        ServiceState::Stopped => Activity {
            active_exit: TransitionTime::At(at),
            ..entered
        },
        ServiceState::Stopping | ServiceState::Failed => entered,
    }
}

fn runlevel_position(milestone_runlevels: &[&str], runlevel: &str) -> Option<usize> {
    milestone_runlevels
        .iter()
        .position(|known| *known == runlevel)
}

fn runlevel_progress(
    milestone_runlevels: &[&str],
    runlevel: &str,
    snapshot: &StateSnapshot,
) -> RunlevelProgress {
    let Runlevel::Named(current_runlevel) = &snapshot.runlevel else {
        return RunlevelProgress::Pending;
    };
    match (
        runlevel_position(milestone_runlevels, current_runlevel),
        runlevel_position(milestone_runlevels, runlevel),
    ) {
        (Some(current_index), Some(wanted_index)) if current_index > wanted_index => {
            RunlevelProgress::Reached
        }
        (Some(current_index), Some(wanted_index))
            if current_index == wanted_index && snapshot.change == RunlevelChange::Settled =>
        {
            RunlevelProgress::Reached
        }
        _ => RunlevelProgress::Pending,
    }
}

fn root_progress(milestone_runlevels: &[&str], snapshot: &StateSnapshot) -> RootProgress {
    let Some(root_runlevel) = milestone_runlevels.last() else {
        return RootProgress::Pending;
    };
    let reached = runlevel_progress(milestone_runlevels, root_runlevel, snapshot);
    let starting = snapshot
        .services
        .values()
        .any(|state| *state == ServiceState::Starting);
    match reached {
        RunlevelProgress::Reached if !starting => RootProgress::Settled,
        RunlevelProgress::Reached | RunlevelProgress::Pending => RootProgress::Pending,
    }
}

impl BootFeed {
    pub(crate) fn new(dependency_tree: DependencyTree, phase: Phase) -> Self {
        Self {
            dependency_tree,
            milestone_runlevels: milestone_runlevels(phase),
            tracked_services: HashSet::new(),
            queued_units: HashSet::new(),
            previous_snapshot: StateSnapshot::default(),
            completion: BootCompletion::Running,
        }
    }

    pub(crate) fn opening_changes(
        &mut self,
        runlevel_members: impl Fn(&str) -> Vec<String>,
        at: Duration,
    ) -> Vec<BootChange> {
        let milestone_runlevels = self.milestone_runlevels;
        let root_runlevel = milestone_runlevels
            .last()
            .expect("every phase has a runlevel to reach");
        let runlevel_units = milestone_runlevels
            .iter()
            .map(|runlevel| BootChange::TrackUnit {
                facts: unit_facts(OpenrcUnit::Runlevel((*runlevel).to_owned())),
                activity: Activity::default(),
            });
        let runlevel_jobs: Vec<BootChange> = milestone_runlevels
            .iter()
            .flat_map(|runlevel| {
                let earlier_runlevels = milestone_runlevels
                    .iter()
                    .take_while(|milestone| *milestone != runlevel)
                    .map(|milestone| OpenrcUnit::Runlevel((*milestone).to_owned()));
                self.queue(
                    OpenrcUnit::Runlevel((*runlevel).to_owned()),
                    ServiceState::Starting,
                    services(runlevel_members(runlevel))
                        .chain(earlier_runlevels)
                        .collect(),
                    at,
                )
            })
            .collect();
        [BootChange::SetOrigin(Duration::ZERO)]
            .into_iter()
            .chain(runlevel_units)
            .chain([BootChange::SetRoot(OpenrcUnit::Runlevel(
                (*root_runlevel).to_owned(),
            ))])
            .chain(runlevel_jobs)
            .collect()
    }

    fn services_waited_for(&self, service: &str, kind: ServiceState) -> Vec<OpenrcUnit> {
        let ServiceOrdering { after, before } = self.dependency_tree.service_ordering(service);
        match kind {
            ServiceState::Stopping => services(before).collect(),
            ServiceState::Starting
            | ServiceState::Started
            | ServiceState::Inactive
            | ServiceState::Stopped
            | ServiceState::Failed => services(after).collect(),
        }
    }

    fn queue(
        &mut self,
        unit: OpenrcUnit,
        kind: ServiceState,
        waits_for: Vec<OpenrcUnit>,
        at: Duration,
    ) -> [BootChange; 2] {
        self.queued_units.insert(unit.clone());
        [
            BootChange::QueueJob {
                id: (),
                unit: unit.clone(),
                kind,
                at,
            },
            BootChange::OrderJob {
                waiter: unit,
                waits_for,
            },
        ]
    }

    fn finish(
        &mut self,
        unit: &OpenrcUnit,
        result: ServiceState,
        at: Duration,
    ) -> Option<BootChange> {
        self.queued_units
            .remove(unit)
            .then(|| BootChange::FinishJob {
                unit: unit.clone(),
                id: (),
                result,
                at,
            })
    }

    fn track(&mut self, service: &str) -> Option<BootChange> {
        self.tracked_services
            .insert(service.to_owned())
            .then(|| BootChange::TrackUnit {
                facts: unit_facts(OpenrcUnit::Service(service.to_owned())),
                activity: Activity::default(),
            })
    }

    fn service_moved(
        &mut self,
        service: &str,
        state: ServiceState,
        at: Duration,
    ) -> Vec<BootChange> {
        let tracked_change = self.track(service);
        let unit = OpenrcUnit::Service(service.to_owned());
        let job_change = match state {
            ServiceState::Starting | ServiceState::Stopping
                if !self.queued_units.contains(&unit) =>
            {
                let waits_for = self.services_waited_for(service, state);
                self.queue(unit.clone(), state, waits_for, at).to_vec()
            }
            ServiceState::Started
            | ServiceState::Inactive
            | ServiceState::Stopped
            | ServiceState::Failed => self.finish(&unit, state, at).into_iter().collect(),
            ServiceState::Starting | ServiceState::Stopping => Vec::new(),
        };
        let activity_change = BootChange::UpdateActivity {
            unit,
            activity: activity_entering(state, at),
        };
        tracked_change
            .into_iter()
            .chain(job_change)
            .chain([activity_change])
            .collect()
    }

    fn reached_runlevels(&mut self, snapshot: &StateSnapshot, at: Duration) -> Vec<BootChange> {
        let milestone_runlevels = self.milestone_runlevels;
        milestone_runlevels
            .iter()
            .filter(|runlevel| {
                runlevel_progress(milestone_runlevels, runlevel, snapshot)
                    == RunlevelProgress::Reached
            })
            .filter_map(|runlevel| {
                self.finish(
                    &OpenrcUnit::Runlevel((*runlevel).to_owned()),
                    ServiceState::Started,
                    at,
                )
            })
            .collect()
    }

    fn boot_finished(&mut self, snapshot: &StateSnapshot) -> Option<BootChange> {
        match (
            self.completion,
            root_progress(self.milestone_runlevels, snapshot),
        ) {
            (BootCompletion::Running, RootProgress::Settled) => {
                self.completion = BootCompletion::Reported;
                Some(BootChange::BootFinished)
            }
            (BootCompletion::Running | BootCompletion::Reported, _) => None,
        }
    }

    pub(crate) fn changes_towards(
        &mut self,
        current_snapshot: StateSnapshot,
        at: Duration,
    ) -> Vec<BootChange> {
        let service_names: BTreeSet<&String> = self
            .previous_snapshot
            .services
            .keys()
            .chain(current_snapshot.services.keys())
            .collect();
        let moved_services: Vec<String> = service_names
            .into_iter()
            .filter(|name| {
                self.previous_snapshot.service_state(name) != current_snapshot.service_state(name)
            })
            .cloned()
            .collect();
        let service_changes: Vec<BootChange> = moved_services
            .iter()
            .flat_map(|name| self.service_moved(name, current_snapshot.service_state(name), at))
            .collect();
        let runlevel_changes = self.reached_runlevels(&current_snapshot, at);
        let finished_change = self.boot_finished(&current_snapshot);
        self.previous_snapshot = current_snapshot;
        service_changes
            .into_iter()
            .chain(runlevel_changes)
            .chain(finished_change)
            .collect()
    }
}

struct RunlevelMembers {
    runlevel: &'static str,
    member_services: Vec<String>,
}

struct OpenedFeed {
    openrc_feed: BootFeed,
    opening_changes: Vec<BootChange>,
}

fn open_feed(paths: &OpenrcPaths, phase: Phase) -> io::Result<OpenedFeed> {
    let dependency_tree = DependencyTree::from(read_dependency_cache(paths)?.as_str());
    let mut openrc_feed = BootFeed::new(dependency_tree, phase);
    let runlevel_members = openrc_feed
        .milestone_runlevels
        .iter()
        .map(|runlevel| -> io::Result<RunlevelMembers> {
            Ok(RunlevelMembers {
                runlevel,
                member_services: entry_names(&paths.runlevel_root.join(runlevel))?,
            })
        })
        .collect::<io::Result<Vec<_>>>()?;
    let at = monotonic_now();
    let opening_changes = openrc_feed
        .opening_changes(
            |runlevel| {
                runlevel_members
                    .iter()
                    .find(|members| members.runlevel == runlevel)
                    .map(|members| members.member_services.clone())
                    .unwrap_or_default()
            },
            at,
        )
        .into_iter()
        .chain(openrc_feed.changes_towards(read_snapshot(paths)?, at))
        .collect();
    Ok(OpenedFeed {
        openrc_feed,
        opening_changes,
    })
}

fn followed_feed(
    paths: OpenrcPaths,
    phase: Phase,
) -> Result<impl Stream<Item = FeedBatch>, OpenrcError> {
    let OpenedFeed {
        mut openrc_feed,
        opening_changes,
    } = open_feed(&paths, phase).map_err(OpenrcError::StateDirectory)?;
    let state_change_events = state_changes(&paths)?;
    Ok(
        stream::iter([Ok(opening_changes)]).chain(state_change_events.map(
            move |state_change| -> FeedBatch {
                state_change?;
                let snapshot = read_snapshot(&paths).map_err(OpenrcError::StateDirectory)?;
                Ok(openrc_feed.changes_towards(snapshot, monotonic_now()))
            },
        )),
    )
}

pub(crate) fn boot_change_stream(
    paths: OpenrcPaths,
    phase: Phase,
) -> impl Stream<Item = FeedBatch> + 'static {
    stream::once(ready(followed_feed(paths, phase)))
        .try_flatten()
        .filter(|batch| ready(!matches!(batch, Ok(changes) if changes.is_empty())))
}

#[cfg(test)]
mod tests {
    use std::{
        env, fs,
        os::unix::fs::symlink,
        path::{Path, PathBuf},
        pin::pin,
        process,
    };

    use bootvine_screen::boot_model::{self, BootProgress};

    type BootTracker = boot_model::BootTracker<OpenrcLink>;
    use tokio::{runtime::Builder, time::timeout};

    use super::*;
    use crate::{
        openrc_link::OpenrcLink,
        openrc_vocabulary::openrc_vocabulary,
        state_directory::{ListedService, services_by_name},
    };

    const STREAM_PATIENCE: Duration = Duration::from_secs(5);

    fn listed(name: &str, state: ServiceState) -> ListedService {
        ListedService {
            name: name.to_owned(),
            state,
        }
    }

    fn snapshot(
        runlevel: &str,
        change: RunlevelChange,
        listed_services: impl IntoIterator<Item = ListedService>,
    ) -> StateSnapshot {
        StateSnapshot {
            services: services_by_name(listed_services),
            runlevel: Runlevel::Named(runlevel.to_owned()),
            change,
        }
    }

    fn opened_feed(state: &mut BootTracker) -> BootFeed {
        let mut feed = BootFeed::new(DependencyTree::default(), Phase::StageTwoStartup);
        feed.opening_changes(|_| Vec::new(), Duration::from_millis(1))
            .into_iter()
            .for_each(|change| state.update(change));
        feed
    }

    fn advance(
        feed: &mut BootFeed,
        state: &mut BootTracker,
        next: StateSnapshot,
        at: Duration,
    ) -> Vec<BootChange> {
        let changes = feed.changes_towards(next, at);
        changes
            .iter()
            .cloned()
            .for_each(|change| state.update(change));
        changes
    }

    fn queued_units(changes: &[BootChange]) -> Vec<String> {
        changes
            .iter()
            .filter_map(|change| {
                if let BootChange::QueueJob { unit, .. } = change {
                    Some(unit.to_string())
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn opening_queues_every_runlevel_and_roots_the_tree_at_default() {
        let mut feed = BootFeed::new(DependencyTree::default(), Phase::StageTwoStartup);
        let changes = feed.opening_changes(|_| Vec::new(), Duration::from_millis(1));
        assert_eq!(queued_units(&changes), BOOT_RUNLEVEL_NAMES);
        assert!(changes.contains(&BootChange::SetRoot(OpenrcUnit::Runlevel(
            "default".to_owned()
        ))));
    }

    const BOOT_RUNLEVEL_NAMES: [&str; 3] = ["sysinit", "boot", "default"];

    #[test]
    fn a_failed_service_is_recorded_as_a_failure() {
        let mut state = BootTracker::new(Phase::StageTwoStartup, &openrc_vocabulary());
        let mut feed = opened_feed(&mut state);
        advance(
            &mut feed,
            &mut state,
            snapshot(
                "default",
                RunlevelChange::Starting,
                [listed("broken", ServiceState::Starting)],
            ),
            Duration::from_millis(2),
        );
        advance(
            &mut feed,
            &mut state,
            snapshot(
                "default",
                RunlevelChange::Starting,
                [listed("broken", ServiceState::Failed)],
            ),
            Duration::from_millis(3),
        );
        assert!(
            state
                .failed
                .iter()
                .any(|failed| failed.unit == OpenrcUnit::Service("broken".to_owned()))
        );
    }

    #[test]
    fn the_boot_finishes_once_default_settles_and_reports_it_once() {
        let mut state = BootTracker::new(Phase::StageTwoStartup, &openrc_vocabulary());
        let mut feed = opened_feed(&mut state);
        let settled = snapshot(
            "default",
            RunlevelChange::Settled,
            [listed("sshd", ServiceState::Started)],
        );
        let changes = advance(
            &mut feed,
            &mut state,
            settled.clone(),
            Duration::from_millis(2),
        );
        assert!(changes.contains(&BootChange::BootFinished));
        assert_eq!(state.progress(), BootProgress::Finished);
        assert!(advance(&mut feed, &mut state, settled, Duration::from_millis(3)).is_empty());
    }

    #[test]
    fn a_service_still_starting_holds_the_boot_open() {
        let mut state = BootTracker::new(Phase::StageTwoStartup, &openrc_vocabulary());
        let mut feed = opened_feed(&mut state);
        let changes = advance(
            &mut feed,
            &mut state,
            snapshot(
                "default",
                RunlevelChange::Settled,
                [listed("ntpd", ServiceState::Starting)],
            ),
            Duration::from_millis(2),
        );
        assert!(!changes.contains(&BootChange::BootFinished));
    }

    struct ScratchTree {
        root: PathBuf,
    }

    impl ScratchTree {
        fn create(test_name: &str) -> Self {
            let root =
                env::temp_dir().join(format!("bootvine-openrc-{test_name}-{}", process::id()));
            drop(fs::remove_dir_all(&root));
            [
                "run/starting",
                "run/started",
                "run/failed",
                "run/stopping",
                "run/inactive",
                "runlevels/default",
            ]
            .iter()
            .try_for_each(|directory| fs::create_dir_all(root.join(directory)))
            .expect("the scratch tree can be created");
            Self { root }
        }

        fn paths(&self) -> OpenrcPaths {
            OpenrcPaths {
                run_root: self.root.join("run"),
                runlevel_root: self.root.join("runlevels"),
            }
        }

        fn mark(&self, state: &str, service: &str) {
            symlink(
                Path::new("/etc/init.d").join(service),
                self.root.join("run").join(state).join(service),
            )
            .expect("the scratch state directory accepts links");
        }

        fn unmark(&self, state: &str, service: &str) {
            fs::remove_file(self.root.join("run").join(state).join(service))
                .expect("the scratch link exists");
        }
    }

    impl Drop for ScratchTree {
        fn drop(&mut self) {
            drop(fs::remove_dir_all(&self.root));
        }
    }

    async fn next_batch(batches: &mut (impl Stream<Item = FeedBatch> + Unpin)) -> Vec<BootChange> {
        timeout(STREAM_PATIENCE, batches.next())
            .await
            .expect("a batch arrives in time")
            .expect("the stream stays open")
            .expect("the state directory stays readable")
    }

    #[test]
    fn links_appearing_in_the_state_directories_stream_as_jobs() {
        let scratch = ScratchTree::create("stream");
        fs::write(scratch.root.join("run/softlevel"), "boot").expect("softlevel is writable");
        let runtime = Builder::new_current_thread()
            .enable_io()
            .enable_time()
            .build()
            .expect("a test runtime starts");
        runtime.block_on(async {
            let mut batches = pin!(boot_change_stream(scratch.paths(), Phase::StageTwoStartup));
            let opening = next_batch(&mut batches).await;
            assert_eq!(queued_units(&opening), BOOT_RUNLEVEL_NAMES);
            scratch.mark("starting", "sshd");
            assert_eq!(queued_units(&next_batch(&mut batches).await), ["sshd"]);
            scratch.mark("started", "sshd");
            scratch.unmark("starting", "sshd");
            let finished = next_batch(&mut batches).await;
            assert!(
                finished
                    .iter()
                    .any(|change| matches!(change, BootChange::FinishJob { .. }))
            );
        });
    }
}
