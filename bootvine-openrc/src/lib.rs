#![deny(unreachable_pub)]

mod boot_feed;
mod dependency_tree;
mod monotonic_clock;
mod openrc_error;
mod openrc_install;
mod openrc_link;
mod openrc_terms;
mod openrc_vocabulary;
mod phases;
mod state_directory;

pub use crate::{
    openrc_error::OpenrcError,
    openrc_install::{FilePresence, OpenrcHealthFinding, OpenrcInstallError},
    openrc_link::OpenrcLink,
    openrc_terms::OpenrcUnit,
    openrc_vocabulary::openrc_vocabulary,
    state_directory::ServiceState,
};
