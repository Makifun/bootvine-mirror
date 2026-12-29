use std::time::Duration;

use bootvine_service_manager::boot_timeline::BootTimeline;
pub use bootvine_service_manager::console_answers::ConsoleSuccessor;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::{
    boot_model::{BootTracker, BootvineEarlierPhases, BootvinePhase, FinishedPhase, Scope},
    screen_components::{
        console_claim::{Foreground, OwnConsole},
        screen_application::{BootWatch, Command},
        watch_progress::{WatchEnding, WatchProgress},
    },
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedPhases<Phase> {
    pub finished_phases: Vec<FinishedPhase<Phase>>,
}

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    pub fn carry_phases(&mut self, carried: CarriedPhases<Timeline::Phase>) {
        let BootvinePhase::OfTimeline(starting_phase) = self.phase else {
            return;
        };
        if Timeline::phase_drawing(starting_phase).earlier_phases == BootvineEarlierPhases::Dropped
        {
            return;
        }
        self.finished_phases = carried
            .finished_phases
            .into_iter()
            .filter(|finished_phase| finished_phase.phase < self.phase)
            .collect();
        if let Some(last_carried) = self.finished_phases.last() {
            info!(
                count = self.finished_phases.len(),
                last_phase = %last_carried.phase,
                "carried phases from the earlier viewer"
            );
        }
        if let Some(FinishedPhase {
            phase: BootvinePhase::OfTimeline(last_carried),
            ..
        }) = self.finished_phases.last()
        {
            self.phase =
                BootvinePhase::OfTimeline(Timeline::resumed_phase(starting_phase, *last_carried));
        }
        self.finished_units_in_earlier_roots = self
            .finished_phases
            .iter()
            .map(|finished_phase| finished_phase.finished_units)
            .sum();
    }
}

impl<Timeline: BootTimeline> BootWatch<Timeline> {
    pub(crate) fn terminate(&mut self) -> Vec<Command> {
        if self.watch_scope == Scope::System
            && self.console_claim.foreground_state != Foreground::StayingBehind
            && matches!(self.console_claim.own_console, OwnConsole::Virtual(_))
            && matches!(
                self.watch_progress,
                WatchProgress::Watching | WatchProgress::HandingOver { .. }
            )
        {
            return vec![Command::AskConsoleSuccessor];
        }
        self.watch_progress = WatchProgress::Ended(WatchEnding::ViewerLeft);
        Vec::new()
    }

    pub(crate) fn leave_to_restarted_viewer(&mut self) -> Vec<Command> {
        info!("the service manager denies this viewer, leaving the last frame to a restarted one");
        self.watch_progress = WatchProgress::Ended(WatchEnding::ViewerRestarts);
        vec![
            Command::LeaveFrameToFollowingViewer,
            Command::LeaveKernelLevelToStopHook,
        ]
    }

    pub(crate) fn console_successor_answered(
        &mut self,
        successor: ConsoleSuccessor,
        now: Duration,
    ) -> Vec<Command> {
        match successor {
            ConsoleSuccessor::Shell => {
                info!("a shell is starting, leaving the failures above it");
                self.watch_progress.settle_for_shell(now);
                self.finish_when_settled()
            }
            ConsoleSuccessor::FollowingViewer => {
                info!("another viewer follows, leaving the last frame in front");
                self.watch_progress = WatchProgress::Ended(WatchEnding::ViewerFollows);
                vec![Command::LeaveFrameToFollowingViewer]
            }
            ConsoleSuccessor::EarlierTerminal => {
                self.watch_progress = WatchProgress::Ended(WatchEnding::ViewerLeft);
                Vec::new()
            }
        }
    }
}
