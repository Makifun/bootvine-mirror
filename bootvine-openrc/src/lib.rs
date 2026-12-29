#![deny(unreachable_pub)]

mod boot_feed;
mod dependency_tree;
mod monotonic_clock;
mod openrc_error;
mod openrc_install;
mod openrc_link;
mod openrc_runlevels;
mod openrc_terms;
mod openrc_vocabulary;
mod phases;
mod state_directory;

pub use crate::{
    openrc_error::OpenrcError,
    openrc_install::{FilePresence, OpenrcHealthFinding, OpenrcInstallError},
    openrc_link::OpenrcLink,
    openrc_runlevels::{OpenrcPhase, OpenrcRunlevels, OpenrcStage, UnknownOpenrcPhase},
    openrc_terms::OpenrcUnit,
    state_directory::ServiceState,
};
