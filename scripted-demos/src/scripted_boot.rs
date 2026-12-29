use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    future::{Ready, pending},
    iter::once,
    mem,
    path::PathBuf,
    rc::Rc,
    time::Duration,
};

use bootvine_console::{
    console_session::{
        screen_loop::{Performed, ScreenInputs, run_screen},
        stream_sources::{FRAME_INTERVAL, key_inputs},
    },
    monotonic_clock::monotonic_now,
};
use bootvine_screen::{
    boot_model::{
        self, JournalExcerpt, JournalLine, LineSeverity, Phase, Scope, TimeLimit, TransitionTime,
        UnitDescription, UnitStateReport, UnitTimeouts,
        boot_origin::{BootOrigin, BootedGeneration, GenerationVariant, SystemName},
    },
    boot_view::console_palette::{ConsoleLook, ConsolePalette},
    screen_components::{
        boot_screen,
        console_claim::{ConsoleClaim, Foreground, MarkerPresence, OwnConsole},
        password_request::{
            PasswordRequest, PromptAsker, PromptDeadline, RequestHint, TypingDisplay,
        },
        prompt::{Prompt, PromptMessage},
        screen_application::{self, Command},
        watch_progress::WatchProgress,
    },
    screen_glyphs::Glyphs,
    screen_settings::{color_scheme::Colors, config_file::Timing},
};
use bootvine_service_manager::{
    console_session_error::ConsoleSessionError, unit_facts::BootvineJobDirection,
};
use bootvine_systemd::{
    FailureReason, MainStatus, ServiceFailure, ServiceResult, SystemdLink,
    systemd_terms::{
        ActiveState, Activity, BootChange, BootvineUnitKey, JobId, JobResult, JobType,
        ManagerInstance, UnitFacts, UserId,
    },
    systemd_vocabulary,
};

type BootTracker = boot_model::BootTracker<SystemdLink>;
type BootScreen = boot_screen::BootScreen<SystemdLink>;
type BootWatch = screen_application::BootWatch<SystemdLink>;
type Message = screen_application::Message<SystemdLink>;
use futures::{StreamExt, stream};
use ratatui::DefaultTerminal;
use tokio::{runtime::Builder, time::interval};

const FINAL_FRAME: Duration = Duration::from_secs(3);

pub const DEMO_PASSPHRASE: &str = "demo";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptedLogLine {
    pub severity: LineSeverity,
    pub text: &'static str,
}

#[must_use]
pub const fn error_line(text: &'static str) -> ScriptedLogLine {
    ScriptedLogLine {
        severity: LineSeverity::Error,
        text,
    }
}

#[must_use]
pub const fn info_line(text: &'static str) -> ScriptedLogLine {
    ScriptedLogLine {
        severity: LineSeverity::Other,
        text,
    }
}

#[derive(Clone, Copy)]
pub struct ScriptedFailure {
    pub exit_status: i32,
    pub log_lines: &'static [ScriptedLogLine],
}

#[derive(Clone, Copy)]
enum StepEnding {
    Succeeds,
    Fails(ScriptedFailure),
}

#[derive(Clone, Copy)]
enum StepGate {
    Immediate,
    Passphrase { message: &'static str },
}

pub struct Step {
    unit: &'static str,
    after: &'static [&'static str],
    work: Duration,
    ending: StepEnding,
    direction: JobType,
    gate: StepGate,
    timeout: TimeLimit,
    owner: StepOwner,
}

#[derive(Clone, Copy)]
enum StepOwner {
    SystemManager,
    UserManager { numeric_user: u32 },
}

impl Step {
    #[must_use]
    pub const fn in_user_manager(self, numeric_user: u32) -> Self {
        Self {
            owner: StepOwner::UserManager { numeric_user },
            ..self
        }
    }

    fn unit_key(&self) -> BootvineUnitKey {
        match self.owner {
            StepOwner::SystemManager => ManagerInstance::System,
            StepOwner::UserManager { numeric_user } => {
                ManagerInstance::User(UserId::from(numeric_user))
            }
        }
        .unit_named(self.unit)
    }

    #[must_use]
    pub const fn timing_out_after(self, limit: Duration) -> Self {
        Self {
            timeout: TimeLimit::Within(limit),
            ..self
        }
    }
}

#[must_use]
pub const fn step(unit: &'static str, after: &'static [&'static str], work: Duration) -> Step {
    Step {
        unit,
        after,
        work,
        ending: StepEnding::Succeeds,
        direction: JobType::Start,
        gate: StepGate::Immediate,
        timeout: TimeLimit::Unlimited,
        owner: StepOwner::SystemManager,
    }
}

#[must_use]
pub const fn failing(
    unit: &'static str,
    after: &'static [&'static str],
    work: Duration,
    failure: ScriptedFailure,
) -> Step {
    Step {
        ending: StepEnding::Fails(failure),
        ..step(unit, after, work)
    }
}

#[must_use]
pub const fn stopping(unit: &'static str, after: &'static [&'static str], work: Duration) -> Step {
    Step {
        direction: JobType::Stop,
        ..step(unit, after, work)
    }
}

#[must_use]
pub const fn unlocking(
    unit: &'static str,
    after: &'static [&'static str],
    message: &'static str,
    key_derivation: Duration,
) -> Step {
    Step {
        gate: StepGate::Passphrase { message },
        ..step(unit, after, key_derivation)
    }
}

pub struct Scenario {
    pub phase: Phase,
    pub steps: &'static [Step],
    pub after_switch_root: &'static [Step],
    pub describe: fn(&str) -> Option<&'static str>,
}

struct ScriptedJob {
    id: u32,
    step: &'static Step,
}

impl ScriptedJob {
    fn units_waited_for(&self, steps: &[Step]) -> Vec<BootvineUnitKey> {
        let own_direction = BootvineJobDirection::from(self.step.direction);
        self.step
            .after
            .iter()
            .filter_map(
                |ordered_unit| match steps.iter().find(|step| step.unit == *ordered_unit) {
                    Some(ordered_step)
                        if own_direction != BootvineJobDirection::Stop
                            || ordered_step.direction == JobType::Stop =>
                    {
                        Some(ordered_step.unit_key())
                    }
                    Some(_) => None,
                    None if own_direction == BootvineJobDirection::Stop => None,
                    None => Some(ManagerInstance::System.unit_named(ordered_unit)),
                },
            )
            .collect()
    }

    fn facts(&self, describe: fn(&str) -> Option<&'static str>) -> UnitFacts {
        let name = self.step.unit_key();
        UnitFacts {
            name,
            description: describe(self.step.unit).map_or(UnitDescription::Missing, |description| {
                UnitDescription::Text(description.to_owned())
            }),
            timeouts: UnitTimeouts {
                job_running: self.step.timeout,
                ..UnitTimeouts::default()
            },
        }
    }

    fn outcome(&self) -> JobResult {
        match self.step.ending {
            StepEnding::Fails(_) => JobResult::Failed,
            StepEnding::Succeeds => JobResult::Done,
        }
    }

    fn explanation(&self) -> Option<BootChange> {
        let StepEnding::Fails(failure) = self.step.ending else {
            return None;
        };
        Some(BootChange::ExplainFailure {
            unit: self.step.unit_key(),
            reason: FailureReason::Service(ServiceFailure {
                result: ServiceResult::ExitCode,
                main_status: MainStatus::Reported(failure.exit_status),
                status_text: String::new(),
            }),
            journal_excerpt: JournalExcerpt::Lines(
                failure
                    .log_lines
                    .iter()
                    .map(|log_line| JournalLine::classified(log_line.text, log_line.severity))
                    .collect(),
            ),
        })
    }

    fn initial_activity(&self) -> Activity {
        Activity {
            state: match BootvineJobDirection::from(self.step.direction) {
                BootvineJobDirection::Stop => UnitStateReport::Reported(ActiveState::Active),
                BootvineJobDirection::Start | BootvineJobDirection::Unknown => {
                    UnitStateReport::Unreported
                }
            },
            ..Activity::default()
        }
    }

    fn started_activity(&self, now: Duration) -> Activity {
        match BootvineJobDirection::from(self.step.direction) {
            BootvineJobDirection::Stop => Activity {
                state: UnitStateReport::Reported(ActiveState::Deactivating),
                active_exit: TransitionTime::At(now),
                ..Activity::default()
            },
            BootvineJobDirection::Start | BootvineJobDirection::Unknown => Activity {
                state: UnitStateReport::Reported(ActiveState::Activating),
                inactive_exit: TransitionTime::At(now),
                ..Activity::default()
            },
        }
    }

    fn settled_activity(&self, now: Duration) -> Activity {
        Activity {
            state: match (
                self.step.ending,
                BootvineJobDirection::from(self.step.direction),
            ) {
                (StepEnding::Fails(_), _) => UnitStateReport::Reported(ActiveState::Failed),
                (StepEnding::Succeeds, BootvineJobDirection::Stop) => {
                    UnitStateReport::Reported(ActiveState::Inactive)
                }
                (
                    StepEnding::Succeeds,
                    BootvineJobDirection::Start | BootvineJobDirection::Unknown,
                ) => UnitStateReport::Reported(ActiveState::Active),
            },
            active_enter: match BootvineJobDirection::from(self.step.direction) {
                BootvineJobDirection::Stop => TransitionTime::Unreported,
                BootvineJobDirection::Start | BootvineJobDirection::Unknown => {
                    TransitionTime::At(now)
                }
            },
            ..Activity::default()
        }
    }
}

struct Script {
    steps: &'static [Step],
    jobs: Vec<ScriptedJob>,
    started: HashMap<&'static str, Duration>,
    finished: HashSet<&'static str>,
    passphrase_check: PassphraseCheck,
    passphrase_attempt: u32,
}

#[derive(Clone, Copy)]
enum PassphraseCheck {
    NotSubmitted,
    Accepted { checked_at: Duration },
    Rejected { checked_at: Duration },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScriptedJobState {
    Blocked,
    Ready,
    Running,
    Due,
    Finished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScriptProgress {
    Running,
    Finished,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ListedPrompt {
    Asking(PasswordRequest),
    Nothing,
}

struct AskingStep {
    step: &'static Step,
    message: &'static str,
}

impl Script {
    fn begin(steps: &'static [Step], first_job: u32) -> Self {
        Self {
            steps,
            jobs: steps
                .iter()
                .zip(first_job..)
                .map(|(step, id)| ScriptedJob { id, step })
                .collect(),
            started: HashMap::new(),
            finished: HashSet::new(),
            passphrase_check: PassphraseCheck::NotSubmitted,
            passphrase_attempt: 1,
        }
    }

    fn opening_changes(
        &self,
        describe: fn(&str) -> Option<&'static str>,
        now: Duration,
    ) -> Vec<BootChange> {
        once(BootChange::SetRoot(self.steps[0].unit_key()))
            .chain(self.jobs.iter().map(|job| BootChange::TrackUnit {
                facts: job.facts(describe),
                activity: job.initial_activity(),
            }))
            .chain(self.jobs.iter().map(|job| BootChange::QueueJob {
                id: JobId::from(job.id),
                unit: job.step.unit_key(),
                kind: job.step.direction,
                at: now,
            }))
            .chain(self.jobs.iter().map(|job| BootChange::OrderJob {
                waiter: job.step.unit_key(),
                waits_for: job.units_waited_for(self.steps),
            }))
            .collect()
    }

    fn asking_step(&self) -> Option<AskingStep> {
        self.jobs
            .iter()
            .map(|job| job.step)
            .filter(|step| {
                self.started.contains_key(step.unit) && !self.finished.contains(step.unit)
            })
            .find_map(|step| match step.gate {
                StepGate::Passphrase { message } => Some(AskingStep { step, message }),
                StepGate::Immediate => None,
            })
    }

    fn ask_again_after_rejection(&mut self, now: Duration) {
        if let PassphraseCheck::Rejected { checked_at } = self.passphrase_check
            && now >= checked_at
        {
            self.passphrase_check = PassphraseCheck::NotSubmitted;
            self.passphrase_attempt += 1;
        }
    }

    fn asked_request(&self) -> ListedPrompt {
        let Some(asking) = self.asking_step() else {
            return ListedPrompt::Nothing;
        };
        ListedPrompt::Asking(PasswordRequest {
            file: PathBuf::from(format!(
                "{}.attempt-{}",
                asking.step.unit, self.passphrase_attempt
            )),
            message: asking.message.to_owned(),
            socket: PathBuf::new(),
            typing_display: TypingDisplay::Masked,
            not_after: PromptDeadline::Never,
            asker: PromptAsker::Unnamed,
            hint: RequestHint::Shown(format!(
                r#"This demo unlocks with the passphrase "{DEMO_PASSPHRASE}""#
            )),
        })
    }

    fn answer(&mut self, submitted: &str, now: Duration) {
        let Some(asking) = self.asking_step() else {
            return;
        };
        let checked_at = now + asking.step.work;
        self.passphrase_check = if submitted == DEMO_PASSPHRASE {
            PassphraseCheck::Accepted { checked_at }
        } else {
            PassphraseCheck::Rejected { checked_at }
        };
    }

    fn progress(&self) -> ScriptProgress {
        if self.finished.len() == self.jobs.len() {
            ScriptProgress::Finished
        } else {
            ScriptProgress::Running
        }
    }

    fn job_state(&self, job: &ScriptedJob, now: Duration) -> ScriptedJobState {
        if self.finished.contains(job.step.unit) {
            return ScriptedJobState::Finished;
        }
        let Some(started_at) = self.started.get(job.step.unit) else {
            let unblocked = job
                .step
                .after
                .iter()
                .all(|dependency| self.finished.contains(dependency));
            return if unblocked {
                ScriptedJobState::Ready
            } else {
                ScriptedJobState::Blocked
            };
        };
        match (job.step.gate, self.passphrase_check) {
            (StepGate::Immediate, _) if now >= *started_at + job.step.work => ScriptedJobState::Due,
            (StepGate::Passphrase { .. }, PassphraseCheck::Accepted { checked_at })
                if now >= checked_at =>
            {
                ScriptedJobState::Due
            }
            (StepGate::Immediate | StepGate::Passphrase { .. }, _) => ScriptedJobState::Running,
        }
    }

    fn advance(&mut self, now: Duration) -> Vec<BootChange> {
        self.ask_again_after_rejection(now);
        let starting: HashSet<&'static str> = self
            .jobs
            .iter()
            .filter(|job| self.job_state(job, now) == ScriptedJobState::Ready)
            .map(|job| job.step.unit)
            .collect();
        starting.iter().for_each(|unit| {
            self.started.insert(unit, now);
        });
        let due: HashSet<&'static str> = self
            .jobs
            .iter()
            .filter(|job| self.job_state(job, now) == ScriptedJobState::Due)
            .map(|job| job.step.unit)
            .collect();
        let changes = self
            .jobs
            .iter()
            .filter(|job| starting.contains(job.step.unit))
            .map(|job| BootChange::UpdateActivity {
                unit: job.step.unit_key(),
                activity: job.started_activity(now),
            })
            .chain(
                self.jobs
                    .iter()
                    .filter(|job| due.contains(job.step.unit))
                    .flat_map(|job| {
                        [
                            BootChange::UpdateActivity {
                                unit: job.step.unit_key(),
                                activity: job.settled_activity(now),
                            },
                            BootChange::FinishJob {
                                unit: job.step.unit_key(),
                                id: JobId::from(job.id),
                                result: job.outcome(),
                                at: now,
                            },
                        ]
                        .into_iter()
                        .chain(job.explanation())
                    }),
            )
            .collect();
        self.finished.extend(due);
        changes
    }
}

struct DemoBoot {
    script: Script,
    describe: fn(&str) -> Option<&'static str>,
    next_stage: &'static [Step],
    settled: SettledState,
    listed: ListedPrompt,
    root_switch: RootSwitchPause,
}

const ROOT_SWITCH_PAUSE: Duration = Duration::from_millis(800);

#[derive(Clone, Copy)]
enum RootSwitchPause {
    InOneRoot,
    SwitchingSince(Duration),
}

#[derive(Clone, Copy)]
enum SettledState {
    Running,
    SettledAt(Duration),
}

impl DemoBoot {
    fn enter_next_stage(&mut self, now: Duration) -> Vec<BootChange> {
        match self.root_switch {
            RootSwitchPause::InOneRoot => {
                if self.script.progress() == ScriptProgress::Running || self.next_stage.is_empty() {
                    return Vec::new();
                }
                self.root_switch = RootSwitchPause::SwitchingSince(now);
                vec![BootChange::SwitchRoot { at: now }]
            }
            RootSwitchPause::SwitchingSince(since) if now >= since + ROOT_SWITCH_PAUSE => {
                self.root_switch = RootSwitchPause::InOneRoot;
                self.script = Script::begin(mem::take(&mut self.next_stage), 1000);
                once(BootChange::ManagerConnected { at: now })
                    .chain(self.script.opening_changes(self.describe, now))
                    .collect()
            }
            RootSwitchPause::SwitchingSince(_) => Vec::new(),
        }
    }

    fn advance(&mut self, now: Duration) -> Vec<Message> {
        let changes: Vec<BootChange> = self
            .script
            .advance(now)
            .into_iter()
            .chain(self.enter_next_stage(now))
            .collect();
        let asked = self.script.asked_request();
        let listing = if asked == self.listed {
            Vec::new()
        } else {
            self.listed = asked;
            vec![Message::PasswordRequestsListed(match &self.listed {
                ListedPrompt::Asking(request) => vec![request.clone()],
                ListedPrompt::Nothing => Vec::new(),
            })]
        };
        let boot_changes = if changes.is_empty() {
            Vec::new()
        } else {
            vec![Message::Boot(changes)]
        };
        boot_changes
            .into_iter()
            .chain(listing)
            .chain(self.ending(now))
            .collect()
    }

    fn ending(&mut self, now: Duration) -> Vec<Message> {
        if let RootSwitchPause::SwitchingSince(_) = self.root_switch {
            return Vec::new();
        }
        match (self.script.progress(), self.settled) {
            (ScriptProgress::Running, _) => Vec::new(),
            (ScriptProgress::Finished, SettledState::Running) => {
                self.settled = SettledState::SettledAt(now);
                Vec::new()
            }
            (ScriptProgress::Finished, SettledState::SettledAt(settled_at)) => {
                let shown_for = now
                    .checked_sub(settled_at)
                    .expect("frame times only move forward");
                if shown_for >= FINAL_FRAME {
                    vec![Message::Terminated]
                } else {
                    Vec::new()
                }
            }
        }
    }
}

fn demo_now(epoch: Duration) -> Duration {
    monotonic_now()
        .checked_sub(epoch)
        .expect("the demo clock starts before its first frame")
}

fn perform_demo_command(
    boot: &RefCell<DemoBoot>,
    epoch: Duration,
    command: Command,
) -> Performed<SystemdLink, Ready<Result<Vec<Message>, ConsoleSessionError>>> {
    Performed::Now(match command {
        Command::SendAnswer { file, answer } => {
            boot.borrow_mut()
                .script
                .answer(answer.passphrase.expose(), demo_now(epoch));
            vec![Message::Prompt(PromptMessage::AnswerDelivered(file))]
        }
        Command::ReadOrigin => vec![Message::OriginRead(demo_origin())],
        Command::TakeForeground
        | Command::ActivateOwnTerminal
        | Command::QuietKernel
        | Command::InspectConsole
        | Command::AskConsoleSuccessor
        | Command::AskDisplayManagerState
        | Command::StayInFront
        | Command::LeaveFrameToFollowingViewer
        | Command::StepAside => Vec::new(),
    })
}

fn demo_origin() -> BootOrigin {
    BootOrigin {
        host: "demo".to_owned(),
        system: SystemName::NixOs {
            version: "26.11.20261007.39ad350".to_owned(),
        },
        generation: BootedGeneration::Known {
            number: 42,
            variant: GenerationVariant::Base,
        },
        kernel: "Linux 7.2.9".to_owned(),
    }
}

const TERMINUS_CONSOLE_GLYPHS: &str =
    "•‼←↑→↓↔↕↨√∟≈≤≥⌂⌠⌡─│┌┐└┘├┤┬┴┼═║╒╔╗╘╙╚╛╝╞╟╠╡╣╦╧╨╩╪╬▀▄█▌▐░▒▓■▬▲▶►▼◀◄◆○◘◙☺☻☼♀♂♠♣♥♦♪♫♬·";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoConsole {
    VirtualTerminal,
    Kmscon,
}

impl From<DemoConsole> for ConsoleLook {
    fn from(console: DemoConsole) -> Self {
        match console {
            DemoConsole::Kmscon => Self {
                glyph_table: Rc::new(Glyphs::fitting(|_| true)),
                console_palette: ConsolePalette::Terminal,
            },
            DemoConsole::VirtualTerminal => Self {
                glyph_table: Rc::new(Glyphs::fitting(|symbol| {
                    symbol.is_ascii() || TERMINUS_CONSOLE_GLYPHS.contains(symbol)
                })),
                console_palette: ConsolePalette::SixteenColorVt,
            },
        }
    }
}

async fn play_scenario(
    terminal: &mut DefaultTerminal,
    scenario: &Scenario,
    console: DemoConsole,
) -> Result<(), ConsoleSessionError> {
    let script = Script::begin(scenario.steps, 1);
    let mut boot = BootTracker::new(scenario.phase, &systemd_vocabulary());
    boot.apply(script.opening_changes(scenario.describe, Duration::ZERO));
    let mut model = BootWatch {
        boot_screen: BootScreen::new(
            boot,
            Timing {
                keep_final_frame_for: FINAL_FRAME,
                ..Timing::default()
            },
            Duration::ZERO,
        ),
        boot_origin: demo_origin(),
        screen_colors: Colors::default(),
        watch_scope: Scope::System,
        password_prompt: Prompt::default(),
        console_claim: ConsoleClaim::new(
            OwnConsole::Elsewhere,
            Foreground::Holding,
            MarkerPresence::Absent,
            ConsoleLook::from(console),
        ),
        watch_progress: WatchProgress::Watching,
    };
    let boot = Rc::new(RefCell::new(DemoBoot {
        script,
        describe: scenario.describe,
        next_stage: scenario.after_switch_root,
        settled: SettledState::Running,
        listed: ListedPrompt::Nothing,
        root_switch: RootSwitchPause::InOneRoot,
    }));
    let epoch = monotonic_now();
    let advancing_boot = Rc::clone(&boot);
    let mut ticks = interval(FRAME_INTERVAL);
    let boot_messages = stream::poll_fn(move |context| ticks.poll_tick(context).map(|_| Some(())))
        .flat_map(move |()| stream::iter(advancing_boot.borrow_mut().advance(demo_now(epoch))));
    let inputs = ScreenInputs {
        batches: key_inputs()?.map(|batch| batch.map_err(ConsoleSessionError::from)),
        messages: boot_messages,
    };
    run_screen(
        &mut model,
        inputs,
        |command| perform_demo_command(&boot, epoch, command),
        |_, _| pending::<Result<(), ConsoleSessionError>>(),
        || demo_now(epoch),
        || {},
        terminal,
    )
    .await
}

pub fn play(
    terminal: &mut DefaultTerminal,
    scenario: &Scenario,
    console: DemoConsole,
) -> Result<(), ConsoleSessionError> {
    Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()?
        .block_on(play_scenario(terminal, scenario, console))
}

#[cfg(test)]
mod tests {
    use bootvine_screen::boot_model::BootTreeNode;

    use super::*;
    use crate::scenarios::shutdown;

    const KEY_DERIVATION: Duration = Duration::from_millis(500);
    const UNLOCK_ONLY: &[Step] = &[unlocking(
        "systemd-cryptsetup@root.service",
        &[],
        "Please enter passphrase for disk root:",
        KEY_DERIVATION,
    )];

    fn node_labelled<'tree>(
        nodes: &'tree [BootTreeNode],
        label: &str,
    ) -> Option<&'tree BootTreeNode> {
        nodes.iter().find_map(|node| {
            if node.summary().display_label == label {
                Some(node)
            } else {
                node_labelled(node.child_nodes(), label)
            }
        })
    }

    #[test]
    fn the_shutdown_demo_nests_user_units_under_their_user_manager() {
        let script = Script::begin(shutdown::SCENARIO.steps, 1);
        let mut tracker = BootTracker::new(Phase::SystemShutdown, &systemd_vocabulary());
        tracker.apply(script.opening_changes(shutdown::SCENARIO.describe, Duration::ZERO));
        let forest = tracker.waiting_forest(Duration::ZERO);
        let user_manager = node_labelled(&forest, "user@1000")
            .expect("the shutdown tree shows the user manager service");
        assert!(
            node_labelled(user_manager.child_nodes(), "syncthing").is_some(),
            "the user unit hangs under the service of its user manager"
        );
    }

    fn asking_demo() -> Script {
        let mut script = Script::begin(UNLOCK_ONLY, 1);
        script.advance(Duration::ZERO);
        script
    }

    #[test]
    fn a_wrong_answer_is_checked_then_asked_again() {
        let mut script = asking_demo();
        let ListedPrompt::Asking(first_request) = script.asked_request() else {
            panic!("the demo asks for its passphrase");
        };
        assert!(
            matches!(&first_request.hint, RequestHint::Shown(hint) if hint.contains(DEMO_PASSPHRASE)),
            "the hint names the demo passphrase"
        );
        script.answer("wrong", Duration::ZERO);
        script.advance(KEY_DERIVATION / 2);
        assert_eq!(
            script.asked_request(),
            ListedPrompt::Asking(first_request.clone()),
            "the request stays while the key is checked"
        );
        script.advance(KEY_DERIVATION);
        let ListedPrompt::Asking(second_request) = script.asked_request() else {
            panic!("the demo asks again after a wrong passphrase");
        };
        assert_ne!(second_request.file, first_request.file);
        assert_eq!(script.progress(), ScriptProgress::Running);
    }

    #[test]
    fn the_right_answer_unlocks_and_closes_the_prompt() {
        let mut script = asking_demo();
        script.answer(DEMO_PASSPHRASE, Duration::ZERO);
        script.advance(KEY_DERIVATION);
        assert_eq!(script.progress(), ScriptProgress::Finished);
        assert_eq!(script.asked_request(), ListedPrompt::Nothing);
    }
}
