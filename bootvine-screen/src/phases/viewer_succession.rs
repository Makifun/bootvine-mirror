use std::time::Duration;

pub use bootvine_service_manager::console_answers::ConsoleSuccessor;
use bootvine_service_manager::service_manager::UnitVocabulary;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::{
    boot_model::{BootTracker, FinishedPhase, Phase, Scope},
    screen_components::{
        console_claim::{Foreground, OwnConsole},
        screen_application::{BootWatch, Command},
        watch_progress::{WatchEnding, WatchProgress},
    },
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarriedPhases {
    pub finished_phases: Vec<FinishedPhase>,
}

impl<Manager: UnitVocabulary> BootTracker<Manager> {
    pub fn carry_phases(&mut self, carried: CarriedPhases) {
        let starting_phase = self.phase;
        if starting_phase > Phase::ConsoleHandover {
            return;
        }
        self.finished_phases = carried
            .finished_phases
            .into_iter()
            .filter(|finished_phase| finished_phase.phase < starting_phase)
            .collect();
        if let Some(last_carried) = self.finished_phases.last() {
            info!(
                count = self.finished_phases.len(),
                last_phase = last_carried.phase.label(),
                "carried phases from the earlier viewer"
            );
        }
        let root_switch_left_open = self
            .finished_phases
            .last()
            .is_some_and(|last_carried| last_carried.phase == Phase::InitrdStartup);
        if root_switch_left_open && starting_phase == Phase::StageTwoModuleLoading {
            self.phase = Phase::RealRootSwitch;
        }
        self.finished_units_in_earlier_roots = self
            .finished_phases
            .iter()
            .map(|finished_phase| finished_phase.finished_units)
            .sum();
    }
}

impl<Manager: UnitVocabulary> BootWatch<Manager> {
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
