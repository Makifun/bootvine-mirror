use std::{rc::Rc, time::Duration};

use ratatui_core::{buffer::Buffer, layout::Rect, style::Color, widgets::Widget};

use crate::{
    boot_model::{
        BootChange, BootTracker, BootvineJobEnding, BootvineOwnPhase, BootvinePhase, FinishedPhase,
        UnitDescription, UnitFacts, boot_origin::BootOrigin,
    },
    boot_test_fixtures::{
        INITRD_HOOK_UNIT, Phase, QueuedUnit, TestMilestone, TestTimeline, facts, queue_unit,
        queued_boot, running, waiting,
    },
    boot_view::{BootView, ScreenLook, ShownPrompt},
    phases::viewer_succession::CarriedPhases,
    screen_components::boot_screen::BootScreen,
    screen_glyphs::Glyphs,
    screen_settings::{color_scheme::Colors, config_file::Timing},
};

const MODULE_LOADER: &str = "systemd-modules-load.service";

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

fn finished_labels(state: &BootTracker<TestTimeline>) -> Vec<String> {
    state
        .finished_phases
        .iter()
        .map(|finished_phase| finished_phase.phase.to_string())
        .collect()
}

fn initrd_until_real_root() -> BootTracker<TestTimeline> {
    let mut state = BootTracker::new(Phase::InitrdModuleLoading);
    queue_unit(&mut state, waiting(MODULE_LOADER, &[]), Duration::ZERO);
    queue_unit(&mut state, waiting("udev.service", &[]), Duration::ZERO);
    state.apply(vec![BootChange::FinishJob {
        unit: MODULE_LOADER.to_owned(),
        result: BootvineJobEnding::Done,
        at: seconds(1),
    }]);
    state.apply(vec![
        BootChange::FinishJob {
            unit: "udev.service".to_owned(),
            result: BootvineJobEnding::Done,
            at: seconds(2),
        },
        BootChange::ReachMilestone {
            milestone: TestMilestone::SwitchRootStarted,
            at: seconds(3),
        },
    ]);
    state
}

#[test]
fn module_loading_ends_when_the_loader_finishes() {
    let mut state = BootTracker::new(Phase::InitrdModuleLoading);
    queue_unit(&mut state, waiting(MODULE_LOADER, &[]), Duration::ZERO);
    state.apply(Vec::new());
    assert_eq!(
        state.phase,
        BootvinePhase::OfTimeline(Phase::InitrdModuleLoading)
    );
    state.apply(vec![BootChange::FinishJob {
        unit: MODULE_LOADER.to_owned(),
        result: BootvineJobEnding::Done,
        at: seconds(1),
    }]);
    assert_eq!(state.phase, BootvinePhase::OfTimeline(Phase::InitrdStartup));
    assert_eq!(state.finished_phases[0].reached_at, seconds(1));
}

#[test]
fn every_phase_until_stage_two_leaves_a_row_with_its_own_unit_count() {
    let mut state = initrd_until_real_root();
    state.apply(vec![BootChange::ReachMilestone {
        milestone: TestMilestone::ManagerConnected,
        at: seconds(4),
    }]);
    assert_eq!(
        finished_labels(&state),
        ["Initrd: systemd-modules-load", "Initrd", "Root switch"]
    );
    let unit_counts: Vec<usize> = state
        .finished_phases
        .iter()
        .map(|finished_phase| finished_phase.finished_units)
        .collect();
    assert_eq!(unit_counts, [1, 1, 0]);
    assert_eq!(
        state.phase,
        BootvinePhase::OfTimeline(Phase::StageTwoModuleLoading)
    );
    assert_eq!(state.tally().done, 2);
}

#[test]
fn the_console_handover_closes_the_stage_two_row_once() {
    let mut state = BootTracker::new(Phase::StageTwoStartup);
    state.enter_console_handover(seconds(5));
    state.enter_console_handover(seconds(6));
    assert_eq!(finished_labels(&state), ["Stage 2"]);
    assert_eq!(
        state.phase,
        BootvinePhase::OfBootvine(BootvineOwnPhase::ConsoleHandover)
    );
}

#[test]
fn a_following_viewer_keeps_the_rows_of_earlier_phases() {
    let leaving_viewer = initrd_until_real_root();
    let mut following_viewer = BootTracker::new(Phase::StageTwoModuleLoading);
    following_viewer.carry_phases(CarriedPhases {
        finished_phases: leaving_viewer.finished_phases,
    });
    assert_eq!(
        following_viewer.phase,
        BootvinePhase::OfTimeline(Phase::RealRootSwitch)
    );
    following_viewer.apply(vec![BootChange::ReachMilestone {
        milestone: TestMilestone::ManagerConnected,
        at: seconds(4),
    }]);
    assert_eq!(
        finished_labels(&following_viewer),
        ["Initrd: systemd-modules-load", "Initrd", "Root switch"]
    );
    assert_eq!(following_viewer.tally().done, 2);
}

#[test]
fn a_shutdown_viewer_carries_no_boot_rows() {
    let mut shutdown_viewer = BootTracker::<TestTimeline>::new(Phase::SystemShutdown);
    shutdown_viewer.carry_phases(CarriedPhases {
        finished_phases: vec![FinishedPhase {
            phase: BootvinePhase::OfTimeline(Phase::StageTwoStartup),
            finished_units: 3,
            failed_units: 0,
            started_at: seconds(1),
            reached_at: seconds(2),
        }],
    });
    assert_eq!(finished_labels(&shutdown_viewer), [""; 0]);
}

#[test]
fn labels_of_earlier_versions_still_name_a_phase() {
    let parsed: Vec<Phase> = ["Initrd", "Stage 2", "Shutdown", "User"]
        .into_iter()
        .map(|label| label.parse().expect("an earlier version logged this label"))
        .collect();
    assert_eq!(
        parsed,
        [
            Phase::InitrdStartup,
            Phase::StageTwoStartup,
            Phase::SystemShutdown,
            Phase::UserSessionStartup
        ]
    );
}

fn drawn_rows(state: &BootTracker<TestTimeline>, now: Duration, screen_height: u16) -> Vec<String> {
    drawn_rows_on_width(state, now, screen_height, 120)
}

fn drawn_rows_on_width(
    state: &BootTracker<TestTimeline>,
    now: Duration,
    screen_height: u16,
    screen_width: u16,
) -> Vec<String> {
    let area = Rect::new(0, 0, screen_width, screen_height);
    let drawn = drawn_frame(state, now, area, Colors::default());
    area.rows()
        .map(|row| {
            row.columns()
                .map(|cell| drawn[(cell.x, cell.y)].symbol().to_owned())
                .collect()
        })
        .collect()
}

fn drawn_frame(
    state: &BootTracker<TestTimeline>,
    now: Duration,
    area: Rect,
    screen_colors: Colors,
) -> Buffer {
    let mut boot_screen = BootScreen::new(state.clone(), Timing::default(), now);
    boot_screen.project(now);
    let mut drawn = Buffer::empty(area);
    BootView {
        boot_tracker: &boot_screen.boot_tracker,
        boot_projection: boot_screen.boot_projection(),
        screen_timing: &boot_screen.screen_timing,
        screen_look: ScreenLook {
            screen_colors,
            glyph_table: Rc::new(Glyphs::default()),
        },
        drawn_at: now,
        boot_origin: &BootOrigin::default(),
        password_prompt: ShownPrompt::Hidden,
    }
    .render(area, &mut drawn);
    drawn
}

#[test]
fn a_phase_row_puts_its_name_and_kind_in_the_columns_of_the_units() {
    let mut state = initrd_until_real_root();
    state.apply(vec![BootChange::ReachMilestone {
        milestone: TestMilestone::ManagerConnected,
        at: seconds(4),
    }]);
    queue_unit(
        &mut state,
        waiting("multi-user.target", &["app.service"]),
        seconds(4),
    );
    queue_unit(&mut state, waiting("app.service", &[]), seconds(4));
    state.set_root(String::from("multi-user.target"));
    let rows = drawn_rows(&state, seconds(5), 16);
    let column_of = |row_text: &str, cell_text: &str| {
        rows.iter()
            .find(|row| row.contains(row_text))
            .and_then(|row| {
                row.find(cell_text)
                    .map(|start| row[..start].chars().count())
            })
            .unwrap_or_else(|| panic!("{cell_text} in the row of {row_text}, drawn {rows:#?}"))
    };
    assert_eq!(
        column_of("Root switch", "Phase"),
        column_of("[ ] app", "Service"),
        "drawn {rows:#?}"
    );
    assert_eq!(
        column_of("Stage 2: systemd-modules-load", "Phase"),
        column_of("[ ] app", "Service"),
        "drawn {rows:#?}"
    );
    assert_eq!(
        column_of("Kind", "Unit"),
        column_of("multi-user.target", "multi-user.target"),
        "drawn {rows:#?}"
    );
    assert_eq!(
        column_of("Kind", "Phase"),
        column_of(
            "Initrd: systemd-modules-load",
            "Initrd: systemd-modules-load"
        ),
        "drawn {rows:#?}"
    );
}

#[test]
fn a_finished_phase_keeps_its_units_below_its_row_on_a_tall_screen() {
    let mut state = initrd_until_real_root();
    state.apply(vec![BootChange::ReachMilestone {
        milestone: TestMilestone::ManagerConnected,
        at: seconds(4),
    }]);
    queue_unit(&mut state, waiting("app.service", &[]), seconds(4));
    let rows = drawn_rows(&state, seconds(5), 40);
    let row_of = |row_text: &str| {
        rows.iter()
            .position(|row| row.contains(row_text))
            .unwrap_or_else(|| panic!("a row with {row_text}, drawn {rows:#?}"))
    };
    assert_eq!(
        row_of("[√] systemd-modules-load"),
        row_of("Initrd: systemd-modules-load (1 unit)") + 1,
        "drawn {rows:#?}"
    );
    assert_eq!(
        row_of("[√] udev"),
        row_of("Initrd (1 unit)") + 1,
        "drawn {rows:#?}"
    );
    assert_eq!(
        row_of("Root switch"),
        row_of("[√] udev") + 1,
        "drawn {rows:#?}"
    );
    let short_rows = drawn_rows(&state, seconds(5), 8);
    assert!(
        short_rows.iter().all(|row| !row.contains("[√] udev")),
        "drawn {short_rows:#?}"
    );
    assert!(
        short_rows.iter().any(|row| row.contains("Root switch")),
        "drawn {short_rows:#?}"
    );
}

#[test]
fn the_header_shows_what_the_service_manager_reports_about_itself() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::StageTwoStartup);
    queue_unit(&mut state, waiting("app.service", &[]), seconds(1));
    let unreported = drawn_rows(&state, seconds(2), 12);
    assert!(
        !unreported[0].contains("SystemState"),
        "drawn {unreported:#?}"
    );
    state.apply(vec![BootChange::ReportManager(String::from(
        "SystemState=starting NJobs=1",
    ))]);
    let reported = drawn_rows(&state, seconds(2), 12);
    assert!(
        reported[0].contains("SystemState=starting NJobs=1"),
        "drawn {reported:#?}"
    );
}

#[test]
fn a_wide_screen_shows_the_job_type_in_the_words_of_the_service_manager() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::StageTwoStartup);
    queue_unit(&mut state, waiting("app.service", &[]), seconds(1));
    let narrow_rows = drawn_rows(&state, seconds(2), 12);
    assert!(
        !narrow_rows.iter().any(|row| row.contains("State")),
        "drawn {narrow_rows:#?}"
    );
    let rows = drawn_rows_on_width(&state, seconds(2), 12, 200);
    let unit_row = rows
        .iter()
        .find(|row| row.contains("app"))
        .unwrap_or_else(|| panic!("a row for app, drawn {rows:#?}"));
    assert!(unit_row.contains("Service   start"), "drawn {rows:#?}");
    assert!(
        rows.iter().any(|row| row.contains("State")),
        "drawn {rows:#?}"
    );
}

#[test]
fn a_console_wide_screen_keeps_a_deep_unit_name_and_its_description_whole() {
    const DEEP_UNIT: &str = "sample-user-session-sync.service";
    const DEEP_DESCRIPTION: &str = "Boot held for the check";
    let state = queued_boot(
        Phase::StageTwoStartup,
        seconds(1),
        [
            waiting("multi-user.target", &["user@1000.service"]),
            waiting("user@1000.service", &["default.target"]),
            waiting("default.target", &["session-services.target"]),
            waiting("session-services.target", &[DEEP_UNIT]),
            QueuedUnit {
                facts: UnitFacts {
                    description: UnitDescription::Text(DEEP_DESCRIPTION.to_owned()),
                    ..facts(DEEP_UNIT)
                },
                ..running(DEEP_UNIT, &[], seconds(1))
            },
        ],
    );
    let rows = drawn_rows(&state, seconds(2), 16);
    let deep_row = rows
        .iter()
        .find(|row| row.contains("sample-user"))
        .unwrap_or_else(|| panic!("a row for the deep unit, drawn {rows:#?}"));
    assert!(
        deep_row.contains("sample-user-session-sync") && deep_row.contains(DEEP_DESCRIPTION),
        "drawn {rows:#?}"
    );
}

#[test]
fn a_unit_the_timeline_names_ends_the_phase_when_it_finishes() {
    let mut state = BootTracker::new(Phase::InitrdModuleLoading);
    queue_unit(&mut state, waiting(MODULE_LOADER, &[]), Duration::ZERO);
    queue_unit(&mut state, waiting(INITRD_HOOK_UNIT, &[]), Duration::ZERO);
    state.apply(Vec::new());
    assert_eq!(
        state.phase,
        BootvinePhase::OfTimeline(Phase::InitrdModuleLoading)
    );
    state.apply(vec![BootChange::FinishJob {
        unit: INITRD_HOOK_UNIT.to_owned(),
        result: BootvineJobEnding::Done,
        at: seconds(2),
    }]);
    assert_eq!(state.phase, BootvinePhase::OfTimeline(Phase::InitrdStartup));
    assert_eq!(finished_labels(&state), ["Initrd: systemd-modules-load"]);
}

#[test]
fn a_unit_the_timeline_names_never_moves_the_boot_back_to_an_earlier_phase() {
    let mut state = BootTracker::new(Phase::StageTwoStartup);
    queue_unit(&mut state, waiting("app.service", &[]), Duration::ZERO);
    queue_unit(&mut state, waiting(INITRD_HOOK_UNIT, &[]), Duration::ZERO);
    state.apply(vec![BootChange::FinishJob {
        unit: INITRD_HOOK_UNIT.to_owned(),
        result: BootvineJobEnding::Done,
        at: seconds(2),
    }]);
    assert_eq!(
        state.phase,
        BootvinePhase::OfTimeline(Phase::StageTwoStartup)
    );
}

#[test]
fn the_slot_of_the_running_role_colours_the_marker_the_bar_and_the_tally_alike() {
    let mut state = BootTracker::<TestTimeline>::new(Phase::StageTwoStartup);
    queue_unit(
        &mut state,
        running("app.service", &[], seconds(1)),
        seconds(1),
    );
    let area = Rect::new(0, 0, 120, 16);
    let recoloured = Colors {
        running: Color::LightMagenta,
        ..Colors::default()
    };
    let drawn = drawn_frame(&state, seconds(3), area, recoloured);
    let rows_in_the_running_slot: Vec<String> = area
        .rows()
        .map(|row| {
            row.columns()
                .map(|cell| &drawn[(cell.x, cell.y)])
                .filter(|cell| cell.fg == Color::LightMagenta)
                .map(|cell| cell.symbol().to_owned())
                .collect()
        })
        .filter(|row_text: &String| !row_text.trim().is_empty())
        .collect();
    assert!(
        rows_in_the_running_slot
            .iter()
            .any(|row_text| row_text.contains('[')),
        "no marker among {rows_in_the_running_slot:#?}"
    );
    assert!(
        rows_in_the_running_slot
            .iter()
            .any(|row_text| row_text.contains('━')),
        "no timeline bar among {rows_in_the_running_slot:#?}"
    );
    assert!(
        rows_in_the_running_slot
            .iter()
            .any(|row_text| row_text.contains("1 running")),
        "no tally among {rows_in_the_running_slot:#?}"
    );
}
