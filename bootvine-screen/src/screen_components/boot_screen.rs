use std::time::Duration;

use bootvine_service_manager::boot_timeline::BootTimeline;
use derive_where::derive_where;

use crate::{
    boot_model::{BootChange, BootTracker},
    boot_view::{BootProjection, project_boot},
    screen_components::component::Component,
    screen_settings::config_file::Timing,
};

const PROJECTION_REFRESH: Duration = Duration::from_millis(100);

#[derive_where(Debug)]
pub enum BootScreenMessage<Timeline: BootTimeline> {
    Changed(Vec<BootChange<Timeline::Manager>>),
    Tick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseChange {
    Entered,
    Unchanged,
}

pub struct BootScreen<Timeline: BootTimeline> {
    pub boot_tracker: BootTracker<Timeline>,
    pub screen_timing: Timing,
    boot_projection: BootProjection,
    projected_at: Duration,
}

impl<Timeline: BootTimeline> BootScreen<Timeline> {
    #[must_use]
    pub fn new(tracked: BootTracker<Timeline>, timing: Timing, now: Duration) -> Self {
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

impl<Timeline: BootTimeline> Component for BootScreen<Timeline> {
    type Message = BootScreenMessage<Timeline>;
    type Action = PhaseChange;

    fn update(&mut self, message: BootScreenMessage<Timeline>, now: Duration) -> PhaseChange {
        match message {
            BootScreenMessage::Changed(changes) => {
                let phase_before = self.boot_tracker.phase;
                self.boot_tracker.apply(changes);
                self.project(now);
                if self.boot_tracker.phase == phase_before {
                    PhaseChange::Unchanged
                } else {
                    PhaseChange::Entered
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
