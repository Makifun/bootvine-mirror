use std::{
    fs::{self, File, OpenOptions},
    io, mem,
    os::{fd::AsFd, unix::fs::OpenOptionsExt},
};

use bootvine_screen::{boot_model::FinishedPhase, phases::viewer_succession::CarriedPhases};
use bootvine_service_manager::console_session_error::ConsoleSessionError;
use crossterm::{
    cursor::MoveTo,
    execute,
    terminal::{Clear, ClearType},
};
use rustix::fs::OFlags;
use serde::{Serialize, de::DeserializeOwned};
use tracing::{info, warn};

use crate::console_session::{
    console_takeover::{
        BOOTVINE_TERMINAL_NUMBER, ForegroundVt, HeldTerminal, VIRTUAL_TERMINAL_PREFIX,
    },
    virtual_console_ioctls::activate_virtual_console,
};

const EARLIER_TERMINAL_RECORD: &str = "/run/bootvine/earlier-terminal";
const FINISHED_PHASES_RECORD: &str = "/run/bootvine/finished-phases.toml";

pub(crate) fn record_finished_phases<Phase: Clone + Serialize>(
    finished_phases: &[FinishedPhase<Phase>],
) -> Result<(), ConsoleSessionError> {
    let carried = CarriedPhases {
        finished_phases: finished_phases.to_vec(),
    };
    fs::write(FINISHED_PHASES_RECORD, toml::to_string(&carried)?)?;
    Ok(())
}

pub(crate) fn recorded_finished_phases<Phase: DeserializeOwned>()
-> Result<CarriedPhases<Phase>, ConsoleSessionError> {
    let recorded = match fs::read_to_string(FINISHED_PHASES_RECORD) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(CarriedPhases {
                finished_phases: Vec::new(),
            });
        }
        read => read?,
    };
    fs::remove_file(FINISHED_PHASES_RECORD)?;
    Ok(toml::from_str(&recorded)?)
}

pub(crate) struct EarlierTerminal {
    own_terminal: File,
    earlier: u16,
}

pub(crate) enum HostedReturn {
    LeftToHost,
    ToEarlierTerminal(EarlierTerminal),
}

impl HostedReturn {
    pub(crate) fn recorded() -> io::Result<Self> {
        let recorded = match fs::read_to_string(EARLIER_TERMINAL_RECORD) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::LeftToHost),
            read => read?,
        };
        fs::remove_file(EARLIER_TERMINAL_RECORD)?;
        let mut own_terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(OFlags::NOCTTY.bits().cast_signed())
            .open(format!(
                "{VIRTUAL_TERMINAL_PREFIX}{BOOTVINE_TERMINAL_NUMBER}"
            ))?;
        execute!(own_terminal, Clear(ClearType::All), MoveTo(0, 0))?;
        info!(
            vt = BOOTVINE_TERMINAL_NUMBER,
            "cleared the earlier viewer's frame from the virtual terminal"
        );
        Ok(Self::ToEarlierTerminal(EarlierTerminal {
            own_terminal,
            earlier: recorded
                .trim()
                .parse()
                .expect("bootvine recorded the earlier virtual console as a number"),
        }))
    }
}

impl Drop for EarlierTerminal {
    fn drop(&mut self) {
        if let Err(error) = activate_virtual_console(self.own_terminal.as_fd(), self.earlier) {
            warn!(error = %error, vt = self.earlier, "could not switch back to the earlier virtual console");
        }
    }
}

pub(crate) fn record_earlier_terminal(earlier: u16) -> io::Result<()> {
    fs::write(EARLIER_TERMINAL_RECORD, earlier.to_string())
}

impl ForegroundVt {
    fn leave_to_following_viewer(self) -> io::Result<()> {
        record_earlier_terminal(self.previous)?;
        self.stay_switched();
        Ok(())
    }
}

impl HeldTerminal {
    pub(crate) fn leave_to_following_viewer(&mut self) -> io::Result<()> {
        match mem::replace(self, Self::StayingBehind) {
            Self::Holding(foreground) => foreground.leave_to_following_viewer(),
            kept @ (Self::Hosted(_) | Self::StayingBehind) => {
                *self = kept;
                Ok(())
            }
        }
    }
}
