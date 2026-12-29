use std::time::Duration;

use bootvine_service_manager::boot_timeline::{BootTimeline, UnitNameOf};
pub use bootvine_service_manager::console_answers::DisplayManager;
use derive_where::derive_where;
use tracing::info;

use crate::{
    boot_model::{
        BootProgress, BootTracker, BootvineBootEnd, BootvineDisplayHandover, BootvineOwnPhase,
        BootvinePhase,
    },
    screen_components::{
        console_claim::{Foreground, OwnConsole, OwnTerminalPlacement, Refresh, TerminalSwitch},
        screen_application::{BootWatch, Command},
        watch_progress::{WatchEnding, WatchProgress},
    },
    screen_settings::config_file::Timing,
};

#[derive_where(Clone, Debug, PartialEq, Eq)]
pub enum DisplayHandoff<Timeline: BootTimeline> {
    ToUnit(UnitNameOf<Timeline>),
    NotExpected,
}

impl WatchProgress {
    fn follow_boot<Timeline: BootTimeline>(
        &mut self,
        boot: &BootTracker<Timeline>,
        timing: &Timing,
        now: Duration,
    ) {
        if !matches!(self, Self::Watching) {
            return;
        }
        let (reached, wait) = if let Some(display_manager) = boot.started_display_manager() {
            (display_manager.to_string(), timing.wait_for_display_manager)
        } else if boot.progress() == BootProgress::Finished {
            (
                boot.root
                    .unit()
                    .map_or_else(|| "boot".to_owned(), ToString::to_string),
                timing.keep_final_frame_for,
            )
        } else {
            return;
        };
        info!(unit = %reached, "reached, handing the console over");
        *self = Self::HandingOver {
            deadline: now + wait,
        };
    }
}

impl<Timeline: BootTimeline> BootTracker<Timeline> {
    pub(crate) fn enter_console_handover(&mut self, at: Duration) {
        let phase_drawing = self.phase_drawing();
        if matches!(self.phase, BootvinePhase::OfTimeline(_))
            && phase_drawing.display_handover == BootvineDisplayHandover::Expected
            && phase_drawing.boot_end == BootvineBootEnd::Possible
        {
            self.finish_phase(
                at,
                BootvinePhase::OfBootvine(BootvineOwnPhase::ConsoleHandover),
            );
        }
    }
}

impl<Timeline: BootTimeline> BootWatch<Timeline> {
    pub(crate) fn hand_console_over_when_reached(&mut self, now: Duration) {
        self.watch_progress.follow_boot(
            &self.boot_screen.boot_tracker,
            &self.boot_screen.screen_timing,
            now,
        );
        if matches!(self.watch_progress, WatchProgress::HandingOver { .. }) {
            let reached_at = self.boot_screen.boot_tracker.screen_clock(now);
            self.boot_screen
                .boot_tracker
                .enter_console_handover(reached_at);
        }
    }

    fn leave_console_to_another_program(&mut self) -> Vec<Command> {
        info!("another program took the console, leaving it there");
        self.console_claim.foreground_state = Foreground::StayingBehind;
        self.watch_progress = WatchProgress::Ended(WatchEnding::BootCompleted);
        vec![Command::StayInFront]
    }

    pub(crate) fn switch_terminal(&mut self, active: u16) -> Vec<Command> {
        if self.console_claim.own_console == OwnConsole::Virtual(active) {
            self.console_claim
                .own_terminal_placed(OwnTerminalPlacement::InFront);
            return Vec::new();
        }
        if self.console_claim.terminal_switched(active) == TerminalSwitch::Ignored {
            return Vec::new();
        }
        match self.watch_progress {
            WatchProgress::Watching => vec![Command::AskDisplayManagerState],
            WatchProgress::HandingOver { .. } => self.leave_console_to_another_program(),
            WatchProgress::SettlingForShell { .. } | WatchProgress::Ended(_) => Vec::new(),
        }
    }

    pub(crate) fn display_manager_answered(
        &mut self,
        display_manager: DisplayManager,
    ) -> Vec<Command> {
        if !matches!(
            self.watch_progress,
            WatchProgress::Watching | WatchProgress::HandingOver { .. }
        ) {
            return Vec::new();
        }
        match display_manager {
            DisplayManager::Running => self.leave_console_to_another_program(),
            DisplayManager::NotRunning => {
                self.console_claim.request(Refresh::Repaint);
                vec![Command::ActivateOwnTerminal]
            }
        }
    }
}
