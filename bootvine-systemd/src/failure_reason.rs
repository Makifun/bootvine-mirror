use std::fmt::{self, Display, Formatter};

use crate::{systemd_terms::JobResult, unit_properties::UnitKindProperties};

enum ExitSignal {
    Named(&'static str),
    Numbered(i32),
}

impl From<i32> for ExitSignal {
    fn from(number: i32) -> Self {
        match number {
            1 => Self::Named("SIGHUP"),
            2 => Self::Named("SIGINT"),
            3 => Self::Named("SIGQUIT"),
            4 => Self::Named("SIGILL"),
            5 => Self::Named("SIGTRAP"),
            6 => Self::Named("SIGABRT"),
            7 => Self::Named("SIGBUS"),
            8 => Self::Named("SIGFPE"),
            9 => Self::Named("SIGKILL"),
            11 => Self::Named("SIGSEGV"),
            13 => Self::Named("SIGPIPE"),
            14 => Self::Named("SIGALRM"),
            15 => Self::Named("SIGTERM"),
            other => Self::Numbered(other),
        }
    }
}

impl Display for ExitSignal {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Named(name) => formatter.write_str(name),
            Self::Numbered(number) => write!(formatter, "signal {number}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServiceResult {
    ExitCode,
    Signal,
    CoreDump,
    Timeout,
    Watchdog,
    StartLimitHit,
    OomKill,
    Resources,
    Protocol,
    Unrecognised(String),
}

impl From<&str> for ServiceResult {
    fn from(result_name: &str) -> Self {
        match result_name {
            "exit-code" => Self::ExitCode,
            "signal" => Self::Signal,
            "core-dump" => Self::CoreDump,
            "timeout" => Self::Timeout,
            "watchdog" => Self::Watchdog,
            "start-limit-hit" => Self::StartLimitHit,
            "oom-kill" => Self::OomKill,
            "resources" => Self::Resources,
            "protocol" => Self::Protocol,
            unrecognised => Self::Unrecognised(unrecognised.to_owned()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainStatus {
    Reported(i32),
    Unreported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceFailure {
    pub result: ServiceResult,
    pub main_status: MainStatus,
    pub status_text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureReason {
    Service(ServiceFailure),
    JobEnded(JobResult),
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReportedFailure {
    Service(ServiceFailure),
    NotReported,
}

impl Display for ServiceFailure {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match (&self.result, self.main_status) {
            (ServiceResult::ExitCode, MainStatus::Reported(status)) if status != 0 => {
                write!(formatter, "status {status}")
            }
            (ServiceResult::ExitCode, _) => formatter.write_str("exit error"),
            (ServiceResult::Signal, MainStatus::Reported(signal)) => {
                write!(formatter, "{}", ExitSignal::from(signal))
            }
            (ServiceResult::Signal, MainStatus::Unreported) => formatter.write_str("signal"),
            (ServiceResult::CoreDump, MainStatus::Reported(signal)) => {
                write!(formatter, "core dump, {}", ExitSignal::from(signal))
            }
            (ServiceResult::CoreDump, MainStatus::Unreported) => formatter.write_str("core-dump"),
            (ServiceResult::Timeout, _) => formatter.write_str("timed out"),
            (ServiceResult::Watchdog, _) => formatter.write_str("watchdog"),
            (ServiceResult::StartLimitHit, _) => formatter.write_str("restart limit"),
            (ServiceResult::OomKill, _) => formatter.write_str("out of memory"),
            (ServiceResult::Resources, _) => formatter.write_str("resources"),
            (ServiceResult::Protocol, _) => formatter.write_str("protocol"),
            (ServiceResult::Unrecognised(result_name), _) => formatter.write_str(result_name),
        }?;
        if self.status_text.is_empty() {
            Ok(())
        } else {
            write!(formatter, ": {}", self.status_text)
        }
    }
}

impl Display for FailureReason {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Service(service_failure) => service_failure.fmt(formatter),
            Self::JobEnded(JobResult::Timeout) => formatter.write_str("timed out"),
            Self::JobEnded(_) => formatter.write_str("failed"),
        }
    }
}

impl From<&UnitKindProperties> for ReportedFailure {
    fn from(properties: &UnitKindProperties) -> Self {
        let Some(result) = properties
            .result
            .as_deref()
            .filter(|result| *result != "success")
        else {
            return Self::NotReported;
        };
        Self::Service(ServiceFailure {
            result: ServiceResult::from(result),
            main_status: properties
                .exec_main_status
                .map_or(MainStatus::Unreported, MainStatus::Reported),
            status_text: properties.status_text.clone().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told_reason(properties: &UnitKindProperties) -> String {
        match ReportedFailure::from(properties) {
            ReportedFailure::Service(service_failure) => service_failure.to_string(),
            ReportedFailure::NotReported => String::new(),
        }
    }

    fn reason_properties(result: &str, status: i32, status_text: &str) -> UnitKindProperties {
        UnitKindProperties {
            result: Some(result.to_owned()),
            exec_main_status: Some(status),
            status_text: Some(status_text.to_owned()),
            ..UnitKindProperties::default()
        }
    }

    #[test]
    fn exit_codes_and_signals_become_a_reason() {
        assert_eq!(
            told_reason(&reason_properties("exit-code", 1, "")),
            "status 1"
        );
        assert_eq!(told_reason(&reason_properties("signal", 11, "")), "SIGSEGV");
    }

    #[test]
    fn unnamed_signals_keep_their_number() {
        assert_eq!(
            told_reason(&reason_properties("signal", 42, "")),
            "signal 42"
        );
    }

    #[test]
    fn status_text_follows_the_reason() {
        assert_eq!(
            told_reason(&reason_properties("timeout", 0, "waiting for the disk")),
            "timed out: waiting for the disk"
        );
    }

    #[test]
    fn success_has_no_reason() {
        assert_eq!(
            ReportedFailure::from(&reason_properties("success", 0, "")),
            ReportedFailure::NotReported
        );
    }
}
