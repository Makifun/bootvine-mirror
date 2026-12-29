use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    iter,
    rc::Rc,
    time::Duration,
};

use bootvine_screen::screen_components::{
    console_claim::ConsoleMessage, passphrase_input::KeyPress, screen_application::Message,
};
use bootvine_service_manager::{boot_timeline::BootTimeline, service_manager::ServiceManager};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use futures::{Stream, StreamExt, stream};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::pread,
};
use tokio::{
    io::{Interest, unix::AsyncFd},
    signal::unix::{SignalKind, signal},
};
use tracing::info;

use crate::console_session::stable_descriptor_registration::{
    StableDescriptor, register_descriptor,
};

pub const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const FOREGROUND_TERMINAL_STATE: &str = "/sys/class/tty/tty0/active";

fn rearm_attribute(attribute: &mut File) -> io::Result<String> {
    attribute.seek(SeekFrom::Start(0))?;
    let mut contents = String::new();
    attribute.read_to_string(&mut contents)?;
    Ok(contents)
}

fn active_console_number(attribute: &str) -> u16 {
    attribute
        .trim()
        .strip_prefix("tty")
        .expect("the foreground console attribute names a ttyN device")
        .parse()
        .expect("virtual console numbers fit in sixteen bits")
}

fn watched_foreground_terminal() -> io::Result<AsyncFd<File>> {
    let mut attribute = File::open(FOREGROUND_TERMINAL_STATE)?;
    rearm_attribute(&mut attribute)?;
    register_descriptor(attribute, Interest::PRIORITY)
}

#[derive(PartialEq, Eq)]
enum ConsoleOverwrite {
    Overwritten,
    Untouched,
}

pub struct ConsoleContentWatch {
    contents: AsyncFd<File>,
}

impl ConsoleContentWatch {
    pub fn open(console_number: u16) -> io::Result<Rc<Self>> {
        let contents = File::open(format!("/dev/vcs{console_number}"))?;
        let watch = Self {
            contents: register_descriptor(contents, Interest::PRIORITY)?,
        };
        watch.forget_own_writes();
        Ok(Rc::new(watch))
    }

    pub fn forget_own_writes(&self) {
        pread(self.contents.get_ref(), &mut [0_u8; 1], 0)
            .expect("the contents of bootvine's console stay readable");
    }

    fn overwrite_since_forgotten(&self) -> ConsoleOverwrite {
        let mut watched = [PollFd::new(self.contents.get_ref(), PollFlags::PRI)];
        poll(&mut watched, Some(&Timespec::default()))
            .expect("polling the contents of bootvine's console succeeds");
        let [console_contents] = watched;
        if console_contents.revents().contains(PollFlags::PRI) {
            ConsoleOverwrite::Overwritten
        } else {
            ConsoleOverwrite::Untouched
        }
    }
}

pub fn console_overwrite_inputs<Timeline: BootTimeline<Manager: ServiceManager>>(
    watch: Rc<ConsoleContentWatch>,
) -> impl Stream<Item = Message<Timeline>> {
    stream::unfold(watch, |watch| async move {
        loop {
            let mut readiness = watch
                .contents
                .ready(Interest::PRIORITY)
                .await
                .expect("the runtime keeps polling the contents of bootvine's console");
            readiness.clear_ready();
            drop(readiness);
            if watch.overwrite_since_forgotten() == ConsoleOverwrite::Overwritten {
                return Some((Message::Console(ConsoleMessage::Overwritten), watch));
            }
        }
    })
}

pub fn foreground_terminal_switches() -> io::Result<Option<impl Stream<Item = io::Result<u16>>>> {
    let watched = match watched_foreground_terminal() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            info!("the kernel has no virtual consoles, not following console switches");
            return Ok(None);
        }
        opened => opened?,
    };
    Ok(Some(stream::unfold(watched, |mut watched| async move {
        let attribute = async {
            let mut readiness = watched.ready_mut(Interest::PRIORITY).await?;
            readiness.clear_ready();
            rearm_attribute(readiness.get_inner_mut())
        }
        .await;
        Some((
            attribute.map(|attribute| active_console_number(&attribute)),
            watched,
        ))
    })))
}

pub fn terminal_switch_inputs<Timeline: BootTimeline<Manager: ServiceManager>>()
-> io::Result<Option<impl Stream<Item = io::Result<Message<Timeline>>>>> {
    Ok(foreground_terminal_switches()?
        .map(|switches| switches.map(|switched| switched.map(Message::TerminalActivated))))
}

fn items_when_readable<Source: StableDescriptor, Item>(
    source: Source,
    read: impl Fn(&Source) -> Item,
) -> io::Result<impl Stream<Item = Item>> {
    let readiness = register_descriptor(source, Interest::READABLE)?;
    Ok(stream::poll_fn(move |context| {
        readiness.poll_read_ready(context).map(|ready| {
            let mut guard = ready.expect("the runtime keeps polling a registered descriptor");
            guard.clear_ready();
            Some(read(readiness.get_ref()))
        })
    }))
}

fn drain_terminal_events() -> io::Result<Vec<Event>> {
    iter::from_fn(|| match event::poll(Duration::ZERO) {
        Ok(true) => Some(event::read()),
        Ok(false) => None,
        Err(error) => Some(Err(error)),
    })
    .collect()
}

#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "the prompt reads a few crossterm keys and ignores the rest"
)]
fn pressed_key(event: &Event) -> Option<KeyPress> {
    let Event::Key(KeyEvent {
        code,
        modifiers,
        kind: KeyEventKind::Press,
        ..
    }) = event
    else {
        return None;
    };
    let control = modifiers.contains(KeyModifiers::CONTROL);
    Some(match *code {
        KeyCode::Enter => KeyPress::Enter,
        KeyCode::Backspace => KeyPress::Backspace,
        KeyCode::Esc => KeyPress::Escape,
        KeyCode::Char('u') if control => KeyPress::ClearLine,
        KeyCode::Char('c') if control => KeyPress::Interrupt,
        KeyCode::Char(_) if control => KeyPress::Other,
        KeyCode::Char(character) => KeyPress::Character(character),
        _ => KeyPress::Other,
    })
}

fn key_messages<Timeline: BootTimeline<Manager: ServiceManager>>(
    events: &[Event],
) -> Vec<Message<Timeline>> {
    events
        .iter()
        .filter_map(pressed_key)
        .map(Message::KeyPressed)
        .collect()
}

pub fn key_inputs<Timeline: BootTimeline<Manager: ServiceManager>>()
-> io::Result<impl Stream<Item = io::Result<Vec<Message<Timeline>>>>> {
    Ok(
        items_when_readable(io::stdin(), |_| drain_terminal_events())?
            .map(|drained| drained.map(|events| key_messages(&events))),
    )
}

pub fn termination_inputs<Timeline: BootTimeline<Manager: ServiceManager>>()
-> io::Result<impl Stream<Item = Message<Timeline>>> {
    let mut terminate = signal(SignalKind::terminate())?;
    Ok(stream::once(async move {
        terminate.recv().await;
        Message::Terminated
    }))
}
