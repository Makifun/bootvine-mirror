use std::{
    cell::RefCell,
    collections::VecDeque,
    future::{Ready, pending},
    rc::Rc,
    time::Duration,
};

use bootvine_screen::{
    boot_model::{BootTracker, Scope},
    boot_view::console_palette::{ConsoleLook, ConsolePalette},
    screen_components::{
        boot_screen::BootScreen,
        console_claim::{ConsoleClaim, Foreground, MarkerPresence, OwnConsole},
        prompt::Prompt,
        screen_application::{BootWatch, Command, Message},
        watch_progress::WatchProgress,
    },
    screen_glyphs::Glyphs,
    screen_settings::{color_scheme::Colors, config_file::Timing},
};
use bootvine_service_manager::{
    boot_timeline::{BootTimeline, ManagerOf},
    console_session_error::ConsoleSessionError,
    replayed_run::{ReplayedRun, ReplayedStep},
    service_manager::{ServiceManager, UnitVocabulary},
};
use clap::ValueEnum;
use futures::{StreamExt, stream};
use tokio::time::interval;
use tracing::{info, warn};

use crate::{
    console_session::{
        origin_reading::read_boot_origin,
        screen_loop::{Performed, ScreenInputs, run_screen},
        stream_sources::{FRAME_INTERVAL, key_inputs},
    },
    monotonic_clock::monotonic_now,
};

const LONGEST_FITTED_PREVIEW: Duration = Duration::from_secs(30);

const TERMINUS_CONSOLE_GLYPHS: &str =
    "•‼←↑→↓↔↕↨√∟≈≤≥⌂⌠⌡─│┌┐└┘├┤┬┴┼═║╒╔╗╘╙╚╛╝╞╟╠╡╣╦╧╨╩╪╬▀▄█▌▐░▒▓■▬▲▶►▼◀◄◆○◘◙☺☻☼♀♂♠♣♥♦♪♫♬·";

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SimulatedConsole {
    #[value(help = "The kernel console: 16 colours and the glyphs of its Terminus font")]
    VirtualTerminal,
    #[value(help = "kmscon with a Nerd Font: full colour and every glyph")]
    Kmscon,
}

impl From<SimulatedConsole> for ConsoleLook {
    fn from(console: SimulatedConsole) -> Self {
        match console {
            SimulatedConsole::Kmscon => Self {
                glyph_table: Rc::new(Glyphs::fitting(|_| true)),
                console_palette: ConsolePalette::Terminal,
            },
            SimulatedConsole::VirtualTerminal => Self {
                glyph_table: Rc::new(Glyphs::fitting(|symbol| {
                    symbol.is_ascii() || TERMINUS_CONSOLE_GLYPHS.contains(symbol)
                })),
                console_palette: ConsolePalette::SixteenColorVt,
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PlaybackSpeed {
    FittedToHalfMinute,
    TimesRealTime(f64),
}

pub struct PreviewSettings {
    pub colors: Colors,
    pub timing: Timing,
    pub look: ConsoleLook,
    pub speed: PlaybackSpeed,
}

#[derive(Clone, Copy)]
struct ReplayClock {
    replay_started_at: Duration,
    playback_started_at: Duration,
    speed_factor: f64,
}

impl ReplayClock {
    fn replay_time(self) -> Duration {
        self.replay_started_at
            + monotonic_now()
                .checked_sub(self.playback_started_at)
                .expect("the monotonic clock moves forward")
                .mul_f64(self.speed_factor)
    }
}

fn speed_factor<Manager: UnitVocabulary>(speed: PlaybackSpeed, run: &ReplayedRun<Manager>) -> f64 {
    match speed {
        PlaybackSpeed::TimesRealTime(factor) => factor,
        PlaybackSpeed::FittedToHalfMinute => {
            let run_length = run
                .ended_at()
                .checked_sub(run.started_at)
                .expect("a replayed run ends after it starts");
            run_length.div_duration_f64(LONGEST_FITTED_PREVIEW).max(1.0)
        }
    }
}

struct RemainingReplay<Timeline: BootTimeline<Manager: ServiceManager>> {
    steps: VecDeque<ReplayedStep<ManagerOf<Timeline>>>,
    leaves_at: Duration,
}

impl<Timeline: BootTimeline<Manager: ServiceManager>> RemainingReplay<Timeline> {
    fn due_messages(&mut self, replay_time: Duration) -> Vec<Message<Timeline>> {
        let due_count = self
            .steps
            .iter()
            .take_while(|step| step.at <= replay_time)
            .count();
        let due_changes: Vec<_> = self
            .steps
            .drain(..due_count)
            .flat_map(|step| step.changes)
            .collect();
        let boot_message = if due_changes.is_empty() {
            None
        } else {
            Some(Message::Boot(due_changes))
        };
        let leaving =
            (self.steps.is_empty() && replay_time >= self.leaves_at).then_some(Message::Terminated);
        boot_message.into_iter().chain(leaving).collect()
    }
}

type PreviewMessages<Timeline> = Ready<Result<Vec<Message<Timeline>>, ConsoleSessionError>>;

fn perform_preview_command<Timeline: BootTimeline<Manager: ServiceManager>>(
    command: &Command,
) -> Performed<Timeline, PreviewMessages<Timeline>> {
    Performed::Now(match command {
        Command::ReadOrigin => vec![Message::OriginRead(read_boot_origin())],
        Command::SendAnswer { .. }
        | Command::TakeForeground
        | Command::ActivateOwnTerminal
        | Command::QuietKernel
        | Command::InspectConsole
        | Command::AskConsoleSuccessor
        | Command::AskDisplayManagerState
        | Command::StayInFront
        | Command::LeaveFrameToFollowingViewer
        | Command::LeaveKernelLevelToStopHook
        | Command::StepAside => Vec::new(),
    })
}

pub async fn preview_replayed_run<Timeline: BootTimeline<Manager: ServiceManager>>(
    run: ReplayedRun<ManagerOf<Timeline>>,
    settings: PreviewSettings,
) -> Result<(), ConsoleSessionError> {
    let speed_factor = speed_factor(settings.speed, &run);
    let leaves_at = run.ended_at() + settings.timing.keep_final_frame_for.mul_f64(speed_factor);
    info!(
        steps = run.steps.len(),
        stage = %run.starting_stage,
        speed = speed_factor,
        "replaying a logged run"
    );
    let mut boot_tracker =
        BootTracker::<Timeline>::new(Timeline::starting_phase(run.starting_stage));
    boot_tracker.apply(run.opening_changes);
    let mut model = BootWatch {
        boot_screen: BootScreen::new(boot_tracker, settings.timing, run.started_at),
        boot_origin: read_boot_origin(),
        screen_colors: settings.colors,
        watch_scope: Scope::System,
        password_prompt: Prompt::default(),
        console_claim: ConsoleClaim::new(
            OwnConsole::Elsewhere,
            Foreground::Holding,
            MarkerPresence::Absent,
            settings.look,
        ),
        watch_progress: WatchProgress::Watching,
    };
    let remaining_replay = Rc::new(RefCell::new(RemainingReplay {
        steps: run.steps.into(),
        leaves_at,
    }));
    let replay_clock = ReplayClock {
        replay_started_at: run.started_at,
        playback_started_at: monotonic_now(),
        speed_factor,
    };
    let mut ticks = interval(FRAME_INTERVAL);
    let replayed_messages =
        stream::poll_fn(move |context| ticks.poll_tick(context).map(|_| Some(()))).flat_map(
            move |()| {
                stream::iter(
                    remaining_replay
                        .borrow_mut()
                        .due_messages(replay_clock.replay_time()),
                )
            },
        );
    let inputs = ScreenInputs {
        batches: key_inputs()?.map(|batch| batch.map_err(ConsoleSessionError::from)),
        messages: replayed_messages,
    };
    let mut terminal = ratatui::try_init()?;
    let outcome = run_screen(
        &mut model,
        inputs,
        |command| perform_preview_command(&command),
        |_, _| pending::<Result<(), ConsoleSessionError>>(),
        || replay_clock.replay_time(),
        || {},
        &mut terminal,
    )
    .await;
    let restored = ratatui::try_restore();
    match outcome {
        Err(cause) => {
            restored
                .inspect_err(|error| {
                    warn!(error = %error, "could not restore the terminal after the preview failed");
                })
                .ok();
            Err(cause)
        }
        Ok(()) => Ok(restored?),
    }
}
