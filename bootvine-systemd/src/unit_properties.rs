use std::time::Duration;

use bootvine_screen::boot_model::{
    TimeLimit, TransitionTime, UnitDescription, UnitStateReport, UnitTimeouts,
};
use zbus::{DeserializeDict, Type};

use crate::systemd_terms::{
    ActiveState, Activity, UnitFacts, UnitKind, UnitName, UnrecognisedActiveState,
};

const SERVICE_INTERFACE: &str = "org.freedesktop.systemd1.Service";
const MOUNT_INTERFACE: &str = "org.freedesktop.systemd1.Mount";
const SWAP_INTERFACE: &str = "org.freedesktop.systemd1.Swap";
const SOCKET_INTERFACE: &str = "org.freedesktop.systemd1.Socket";

#[derive(Debug, Default, DeserializeDict, Type)]
#[zbus(signature = "dict", rename_all = "PascalCase")]
pub(crate) struct UnitProperties {
    pub(crate) id: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) after: Option<Vec<String>>,
    pub(crate) before: Option<Vec<String>>,
    pub(crate) active_state: Option<String>,
    pub(crate) inactive_exit_timestamp_monotonic: Option<u64>,
    pub(crate) active_enter_timestamp_monotonic: Option<u64>,
    pub(crate) active_exit_timestamp_monotonic: Option<u64>,
    pub(crate) job_timeout_u_sec: Option<u64>,
    pub(crate) job_running_timeout_u_sec: Option<u64>,
}

#[derive(Debug, Default, DeserializeDict, Type)]
#[zbus(signature = "dict", rename_all = "PascalCase")]
pub(crate) struct UnitKindProperties {
    pub(crate) timeout_start_u_sec: Option<u64>,
    pub(crate) timeout_stop_u_sec: Option<u64>,
    pub(crate) timeout_u_sec: Option<u64>,
    pub(crate) result: Option<String>,
    pub(crate) exec_main_status: Option<i32>,
    pub(crate) status_text: Option<String>,
}

pub(crate) fn unit_id(name: &UnitName, properties: &UnitProperties) -> UnitName {
    properties
        .id
        .as_deref()
        .map_or_else(|| name.clone(), UnitName::from)
}

fn ordered_units(listed_names: Vec<String>) -> Vec<UnitName> {
    listed_names.into_iter().map(UnitName::from).collect()
}

pub(crate) fn kind_interface(kind: UnitKind) -> Option<&'static str> {
    match kind {
        UnitKind::Service => Some(SERVICE_INTERFACE),
        UnitKind::Mount => Some(MOUNT_INTERFACE),
        UnitKind::Swap => Some(SWAP_INTERFACE),
        UnitKind::Socket => Some(SOCKET_INTERFACE),
        UnitKind::Target
        | UnitKind::Automount
        | UnitKind::Device
        | UnitKind::Path
        | UnitKind::Timer
        | UnitKind::Slice
        | UnitKind::Scope
        | UnitKind::Other => None,
    }
}

fn time_limit(micros: u64) -> TimeLimit {
    match micros {
        0 | u64::MAX => TimeLimit::Unlimited,
        limited => TimeLimit::Within(Duration::from_micros(limited)),
    }
}

fn transition_time(micros: u64) -> TransitionTime {
    match micros {
        0 => TransitionTime::Unreported,
        reported => TransitionTime::At(Duration::from_micros(reported)),
    }
}

fn timeouts_from(
    kind: UnitKind,
    unit: &UnitProperties,
    kind_specific: &UnitKindProperties,
) -> UnitTimeouts {
    let (start, stop) = if kind == UnitKind::Service {
        (
            kind_specific.timeout_start_u_sec,
            kind_specific.timeout_stop_u_sec,
        )
    } else {
        (kind_specific.timeout_u_sec, kind_specific.timeout_u_sec)
    };
    UnitTimeouts {
        start: start.map_or(TimeLimit::Unlimited, time_limit),
        stop: stop.map_or(TimeLimit::Unlimited, time_limit),
        job: unit
            .job_timeout_u_sec
            .map_or(TimeLimit::Unlimited, time_limit),
        job_running: unit
            .job_running_timeout_u_sec
            .map_or(TimeLimit::Unlimited, time_limit),
    }
}

pub(crate) fn unit_facts_from(
    name: &UnitName,
    properties: UnitProperties,
    kind_properties: &UnitKindProperties,
) -> UnitFacts {
    let id = unit_id(name, &properties);
    UnitFacts {
        timeouts: timeouts_from(id.kind(), &properties, kind_properties),
        name: id,
        description: match properties.description.as_deref() {
            None | Some("") => UnitDescription::Missing,
            Some(description) => UnitDescription::Text(description.to_owned()),
        },
        after: ordered_units(properties.after.unwrap_or_default()),
        before: ordered_units(properties.before.unwrap_or_default()),
    }
}

impl From<&UnitProperties> for Activity {
    fn from(properties: &UnitProperties) -> Self {
        Activity {
            state: properties.active_state.as_deref().map_or(
                UnitStateReport::Unreported,
                |state_name| match ActiveState::try_from(state_name) {
                    Ok(state) => UnitStateReport::Reported(state),
                    Err(UnrecognisedActiveState) => UnitStateReport::Unreported,
                },
            ),
            inactive_exit: properties
                .inactive_exit_timestamp_monotonic
                .map_or(TransitionTime::Unreported, transition_time),
            active_enter: properties
                .active_enter_timestamp_monotonic
                .map_or(TransitionTime::Unreported, transition_time),
            active_exit: properties
                .active_exit_timestamp_monotonic
                .map_or(TransitionTime::Unreported, transition_time),
        }
    }
}
