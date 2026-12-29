use std::time::Duration;

use bootvine_service_manager::service_manager::UnitVocabulary;
use derive_where::derive_where;

use crate::{
    boot_model::{BootChange, BootTracker, Phase},
    boot_view::{BootProjection, project_boot},
    screen_components::component::Component,
    screen_settings::config_file::Timing,
};

const PROJECTION_REFRESH: Duration = Duration::from_millis(100);

#[derive_where(Debug)]
pub enum BootScreenMessage<Manager: UnitVocabulary> {
    Changed(Vec<BootChange<Manager>>),
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseChange {
    Entered(Phase),
    Unchanged,
}

pub struct BootScreen<Manager: UnitVocabulary> {
    pub boot_tracker: BootTracker<Manager>,
    pub screen_timing: Timing,
    boot_projection: BootProjection,
    projected_at: Duration,
}

impl<Manager: UnitVocabulary> BootScreen<Manager> {
    #[must_use]
    pub fn new(tracked: BootTracker<Manager>, timing: Timing, now: Duration) -> Self {
        let now = tracked.screen_clock(now);
        let projection = project_boot(&tracked, &timing, now);
        Self {
            boot_tracker: tracked,
            screen_timing: timing,
            boot_projection: projection,
            projected_at: now,
        }
    }

    #[must_use]
    pub fn boot_projection(&self) -> &BootProjection {
        &self.boot_projection
    }

    pub fn project(&mut self, now: Duration) {
        let now = self.boot_tracker.screen_clock(now);
        self.boot_projection = project_boot(&self.boot_tracker, &self.screen_timing, now);
        self.projected_at = now;
    }
}

impl<Manager: UnitVocabulary> Component for BootScreen<Manager> {
    type Message = BootScreenMessage<Manager>;
    type Action = PhaseChange;

    fn update(&mut self, message: BootScreenMessage<Manager>, now: Duration) -> PhaseChange {
        match message {
            BootScreenMessage::Changed(changes) => {
                let phase_before = self.boot_tracker.phase;
                self.boot_tracker.apply(changes);
                self.project(now);
                if self.boot_tracker.phase == phase_before {
                    PhaseChange::Unchanged
                } else {
                    PhaseChange::Entered(self.boot_tracker.phase)
                }
            }
            BootScreenMessage::Tick => {
                let since_projection = self
                    .boot_tracker
                    .screen_clock(now)
                    .checked_sub(self.projected_at)
                    .expect("the screen clock never runs behind a projection it made");
                if since_projection >= PROJECTION_REFRESH {
                    self.project(now);
                }
                PhaseChange::Unchanged
            }
        }
    }
}
