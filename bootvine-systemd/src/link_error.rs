use std::{
    convert::Infallible,
    io::{self, ErrorKind},
};

use bootvine_service_manager::console_session_error::ConsoleSessionError;
use rustix::io::Errno;
use tokio::time::error::Elapsed;
use zbus::DBusError;

use crate::password_agent::PasswordAgentError;

const NO_SUCH_UNIT: &str = "org.freedesktop.systemd1.NoSuchUnit";
const NO_SUCH_JOB: &str = "org.freedesktop.systemd1.NoSuchJob";
const UNKNOWN_OBJECT: &str = "org.freedesktop.DBus.Error.UnknownObject";
const ACCESS_DENIED: &str = "org.freedesktop.DBus.Error.AccessDenied";

#[derive(Debug, thiserror::Error)]
pub(crate) enum LinkFailure {
    #[error("systemd bus: {0}")]
    Bus(zbus::Error),
    #[error("systemd has no such unit")]
    NoSuchUnit,
    #[error("systemd has no such job")]
    NoSuchJob,
    #[error("systemd does not know the object")]
    UnknownObject,
    #[error("systemd denied the call")]
    AccessDenied,
    #[error("connecting to the private socket of systemd: {0}")]
    PrivateSocket(io::Error),
    #[error("the service manager closed the connection")]
    Disconnected,
    #[error("watching for the private socket of systemd: {0}")]
    SocketWatch(io::Error),
    #[error("the service manager did not answer in time")]
    CallTimedOut,
    #[error("entering the new root: {0}")]
    RootSwitch(#[from] Errno),
    #[error("the service manager did not come back: {0}")]
    ManagerUnreachable(Box<LinkFailure>),
    #[error(transparent)]
    PasswordAgent(#[from] PasswordAgentError),
    #[error("listening for SIGTERM: {0}")]
    TerminationSignal(io::Error),
    #[error(transparent)]
    ConsoleSession(#[from] ConsoleSessionError),
}

#[derive(Debug, thiserror::Error)]
#[error(transparent)]
pub struct LinkError(#[from] LinkFailure);

impl From<ConsoleSessionError> for LinkError {
    fn from(console_session_error: ConsoleSessionError) -> Self {
        Self(LinkFailure::from(console_session_error))
    }
}

impl From<zbus::Error> for LinkFailure {
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "only zbus method errors carry a refusal name; zbus::Error is non-exhaustive"
    )]
    fn from(error: zbus::Error) -> Self {
        let refusal = match &error {
            zbus::Error::MethodError(name, ..) => Some(name.as_str().to_owned()),
            zbus::Error::FDO(standard_error) => Some(standard_error.name().to_string()),
            _ => None,
        };
        let closed = match &error {
            zbus::Error::InputOutput(io_error) => matches!(
                io_error.kind(),
                ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof
            ),
            _ => false,
        };
        match refusal.as_deref() {
            Some(NO_SUCH_UNIT) => Self::NoSuchUnit,
            Some(NO_SUCH_JOB) => Self::NoSuchJob,
            Some(UNKNOWN_OBJECT) => Self::UnknownObject,
            Some(ACCESS_DENIED) => Self::AccessDenied,
            _ if closed => Self::Disconnected,
            _ => Self::Bus(error),
        }
    }
}

impl From<Elapsed> for LinkFailure {
    fn from(_elapsed: Elapsed) -> Self {
        Self::CallTimedOut
    }
}

impl From<Infallible> for LinkFailure {
    fn from(never: Infallible) -> Self {
        match never {}
    }
}

#[cfg(test)]
mod tests {
    use zbus::fdo;

    use super::LinkFailure;

    #[test]
    fn a_call_the_security_policy_denies_is_told_apart_from_other_bus_errors() {
        let denied = zbus::Error::FDO(Box::new(fdo::Error::AccessDenied(
            "SELinux policy denies access: Permission denied".to_owned(),
        )));
        assert!(matches!(
            LinkFailure::from(denied),
            LinkFailure::AccessDenied
        ));
        let failed = zbus::Error::FDO(Box::new(fdo::Error::Failed("other".to_owned())));
        assert!(matches!(LinkFailure::from(failed), LinkFailure::Bus(_)));
    }
}
