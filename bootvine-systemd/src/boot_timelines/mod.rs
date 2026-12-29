mod nixos_stages;
mod systemd_stages;

pub use nixos_stages::{NixosPhase, NixosStages, UnknownNixosPhase};
pub use systemd_stages::{SystemdPhase, SystemdStages, UnknownSystemdPhase};
