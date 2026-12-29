use std::{fmt::Debug, hash::Hash, path::PathBuf, rc::Rc, time::Duration};

use bootvine_service_manager::boot_timeline::BootTimeline;
use derive_where::derive_where;

use crate::{
    boot_model::{BootChange, BootProgress, RunEnding, Scope, boot_origin::BootOrigin},
    boot_view::{BootView, ScreenLook},
    phases::{
        console_handover::DisplayManager,
        maintenance_shell::shell_handover_summary::ShellHandoverSummary,
        viewer_succession::ConsoleSuccessor,
    },
    screen_components::{
        boot_screen::{BootScreen, BootScreenMessage, PhaseChange},
        component::{Component, Viewed},
        console_claim::{
            ConsoleClaim, ConsoleMessage, Foreground, ForegroundMove, Lending, OwnTerminalSwitch,
        },
        passphrase_input::KeyPress,
        password_request::{PasswordAnswer, PasswordRequest, PromptAsker, PromptDeadline},
        prompt::{Prompt, PromptAction, PromptMessage},
        watch_progress::{WatchEnding, WatchProgress, WatchProgressMessage},
    },
    screen_settings::color_scheme::Colors,
};

pub struct BootWatch<Timeline: BootTimeline> {
    pub boot_screen: BootScreen<Timeline>,
    pub boot_origin: BootOrigin,
    pub screen_colors: Colors,
    pub watch_scope: Scope,
    pub password_prompt: Prompt,
    pub console_claim: ConsoleClaim,
    pub watch_progress: WatchProgress,
}

#[derive_where(Debug)]
pub enum Message<Timeline: BootTimeline> {
    Boot(Vec<BootChange<Timeline::Manager>>),
    Tick,
    KeyPressed(KeyPress),
    PasswordRequestsListed(Vec<PasswordRequest>),
    TerminalActivated(u16),
    OriginRead(BootOrigin),
    ConsoleSuccessorAnswered(ConsoleSuccessor),
    DisplayManagerAnswered(DisplayManager),
    Terminated,
    Prompt(PromptMessage),
    Console(ConsoleMessage),
    WatchProgress(WatchProgressMessage),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    TakeForeground,
    ActivateOwnTerminal,
    QuietKernel,
    InspectConsole,
    ReadOrigin,
    SendAnswer {
        file: PathBuf,
        answer: PasswordAnswer,
    },
    AskConsoleSuccessor,
    AskDisplayManagerState,
    StayInFront,
    LeaveFrameToFollowingViewer,
    LeaveKernelLevelToStopHook,
    StepAside,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Subscription {
    AbandonmentOf {
        file: PathBuf,
        deadline: PromptDeadline,
        asker: PromptAsker,
    },
    FrameTicks,
    DeadlineAt(Duration),
}

const _: () = {
    fn plain_data<Value: Clone + Eq + Debug>() {}
    fn diffable<Value: Clone + Eq + Hash + Debug>() {}
    let _ = plain_data::<Command>;
    let _ = diffable::<Subscription>;
};

pub enum ScreenView<'a, Timeline: BootTimeline> {
    Boot(BootView<'a, Timeline>),
    ShellSummary(ShellHandoverSummary<'a, Timeline>),
    Unchanged,
}

impl<Timeline: BootTimeline> Component for BootWatch<Timeline> {
    type Message = Message<Timeline>;
    type Action = Vec<Command>;

    fn update(&mut self, message: Message<Timeline>, now: Duration) -> Vec<Command> {
        match message {
            Message::Boot(changes) => self.follow_boot_changes(changes, now),
            Message::Tick => {
                self.boot_screen.update(BootScreenMessage::Tick, now);
                Vec::new()
            }
            Message::KeyPressed(key) => self.press_key(key, now),
            Message::PasswordRequestsListed(listed) => self.follow_requests(listed, now),
            Message::TerminalActivated(active) => self.switch_terminal(active),
            Message::OriginRead(origin) => {
                self.boot_origin = origin;
                Vec::new()
            }
            Message::ConsoleSuccessorAnswered(successor) => {
                self.console_successor_answered(successor, now)
            }
            Message::DisplayManagerAnswered(display_manager) => {
                self.display_manager_answered(display_manager)
            }
            Message::Terminated => self.terminate(),
            Message::Prompt(prompt_message) => {
                self.password_prompt.update(prompt_message, now);
                Vec::new()
            }
            Message::Console(console_message) => self.console_claim.update(console_message, now),
            Message::WatchProgress(progress_message) => {
                self.watch_progress.update(progress_message, now)
            }
        }
    }
}

impl<Timeline: BootTimeline> Viewed for BootWatch<Timeline> {
    type View<'view> = ScreenView<'view, Timeline>;

    fn view(&self, now: Duration) -> ScreenView<'_, Timeline> {
        let now = self.boot_screen.boot_tracker.screen_clock(now);
        let look = ScreenLook {
            screen_colors: self.screen_colors,
            glyph_table: Rc::clone(&self.console_claim.console_look.glyph_table),
        };
        match &self.watch_progress {
            WatchProgress::Ended(WatchEnding::ShellTookOver) => {
                ScreenView::ShellSummary(ShellHandoverSummary {
                    boot_tracker: &self.boot_screen.boot_tracker,
                    screen_look: look,
                    drawn_at: now,
                    boot_origin: &self.boot_origin,
                })
            }
            WatchProgress::Watching | WatchProgress::HandingOver { .. }
                if self.console_claim.console_lending != Lending::Lent =>
            {
                ScreenView::Boot(BootView {
                    boot_tracker: &self.boot_screen.boot_tracker,
                    boot_projection: self.boot_screen.boot_projection(),
                    screen_look: look,
                    screen_timing: &self.boot_screen.screen_timing,
                    drawn_at: now,
                    boot_origin: &self.boot_origin,
                    password_prompt: self.password_prompt.view(now),
                })
            }
            WatchProgress::Watching
            | WatchProgress::HandingOver { .. }
            | WatchProgress::SettlingForShell { .. }
            | WatchProgress::Ended(_) => ScreenView::Unchanged,
        }
    }
}

impl<Timeline: BootTimeline> BootWatch<Timeline> {
    #[must_use]
    pub fn subscriptions(&self) -> Vec<Subscription> {
        let animating = matches!(
            self.watch_progress,
            WatchProgress::Watching | WatchProgress::HandingOver { .. }
        ) && self.console_claim.console_lending != Lending::Lent
            && self.boot_screen.boot_tracker.progress() == BootProgress::InProgress;
        self.password_prompt
            .subscriptions()
            .chain(animating.then_some(Subscription::FrameTicks))
            .chain(self.watch_progress.subscriptions())
            .collect()
    }

    fn follow_boot_changes(
        &mut self,
        changes: Vec<BootChange<Timeline::Manager>>,
        now: Duration,
    ) -> Vec<Command> {
        let origin = match self
            .boot_screen
            .update(BootScreenMessage::Changed(changes), now)
        {
            PhaseChange::Entered => Some(Command::ReadOrigin),
            PhaseChange::Unchanged => None,
        };
        let pending_switch = match self.console_claim.own_terminal_switch() {
            OwnTerminalSwitch::Pending => Some(Command::ActivateOwnTerminal),
            OwnTerminalSwitch::Settled => None,
        };
        if self.boot_screen.boot_tracker.run_ending == RunEnding::ViewerDenied {
            return self.leave_to_restarted_viewer();
        }
        self.hand_console_over_when_reached(now);
        origin
            .into_iter()
            .chain(pending_switch)
            .chain([Command::InspectConsole])
            .chain(self.finish_when_settled())
            .collect()
    }

    fn press_key(&mut self, key: KeyPress, now: Duration) -> Vec<Command> {
        match self
            .password_prompt
            .update(PromptMessage::KeyPressed(key), now)
        {
            PromptAction::Quit => {
                self.watch_progress = WatchProgress::Ended(WatchEnding::ViewerLeft);
                Vec::new()
            }
            PromptAction::Submitted {
                request,
                passphrase,
            } => vec![Command::SendAnswer {
                file: request.file,
                answer: PasswordAnswer {
                    socket: request.socket,
                    passphrase,
                },
            }],
            PromptAction::Absorbed => Vec::new(),
        }
    }

    fn follow_requests(&mut self, listed: Vec<PasswordRequest>, now: Duration) -> Vec<Command> {
        if self.watch_scope != Scope::System {
            return Vec::new();
        }
        let foreground_move = self.console_claim.foreground_move(listed.len());
        let prompt_message = match self.console_claim.foreground_state {
            Foreground::Holding | Foreground::Switching => PromptMessage::RequestsListed(listed),
            Foreground::StayingBehind => PromptMessage::RequestsHidden(listed),
        };
        self.password_prompt.update(prompt_message, now);
        match foreground_move {
            ForegroundMove::TakeForeground => vec![Command::TakeForeground],
            ForegroundMove::Stay => Vec::new(),
        }
    }
}
