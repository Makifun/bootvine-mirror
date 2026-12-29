use nf_icons::nf;

use crate::boot_model::{Phase, boot_origin::OriginRole};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NerdIcons {
    Covered,
    Missing,
}

const HOST_ICON: &str = nf!("nf-fa-desktop");
const NIXOS_ICON: &str = nf!("nf-linux-nixos");
const LINUX_ICON: &str = nf!("nf-fa-linux");
const GENERATION_ICON: &str = nf!("nf-oct-git_commit");
const KERNEL_ICON: &str = nf!("nf-linux-tux");
const RUNNING_ICON: &str = nf!("nf-fa-play");
const WAITING_ICON: &str = nf!("nf-fa-hourglass_half");
const LOCK_ICON: &str = nf!("nf-fa-lock");
pub const SOCKET_ICON: &str = nf!("nf-fa-plug");
pub const MOUNT_ICON: &str = nf!("nf-fa-folder");
pub const AUTOMOUNT_ICON: &str = nf!("nf-fa-folder_open");
pub const DEVICE_ICON: &str = nf!("nf-fa-hard_drive");
pub const SWAP_ICON: &str = nf!("nf-md-swap_horizontal");
pub const PATH_ICON: &str = nf!("nf-fa-file");
pub const TIMER_ICON: &str = nf!("nf-fa-clock");
pub const SLICE_ICON: &str = nf!("nf-fa-sitemap");
pub const SERVICE_ICON: &str = nf!("nf-fa-gear");
pub const TARGET_ICON: &str = nf!("nf-fa-bullseye");
pub const SCOPE_ICON: &str = nf!("nf-fa-cube");
const MODULE_LOADING_ICON: &str = nf!("nf-fa-microchip");
const INITRD_STARTUP_ICON: &str = nf!("nf-fa-rocket");
const ROOT_SWITCH_ICON: &str = nf!("nf-oct-arrow_switch");
const STAGE_TWO_STARTUP_ICON: &str = nf!("nf-fa-gears");
const CONSOLE_HANDOVER_ICON: &str = nf!("nf-fa-terminal");
const SHUTDOWN_ICON: &str = nf!("nf-fa-power_off");
const USER_SESSION_ICON: &str = nf!("nf-fa-user");
const ALL_ICONS: [&str; 26] = [
    MODULE_LOADING_ICON,
    INITRD_STARTUP_ICON,
    ROOT_SWITCH_ICON,
    STAGE_TWO_STARTUP_ICON,
    CONSOLE_HANDOVER_ICON,
    SHUTDOWN_ICON,
    USER_SESSION_ICON,
    HOST_ICON,
    NIXOS_ICON,
    LINUX_ICON,
    GENERATION_ICON,
    KERNEL_ICON,
    RUNNING_ICON,
    WAITING_ICON,
    LOCK_ICON,
    SOCKET_ICON,
    MOUNT_ICON,
    AUTOMOUNT_ICON,
    DEVICE_ICON,
    SWAP_ICON,
    PATH_ICON,
    TIMER_ICON,
    SLICE_ICON,
    SERVICE_ICON,
    TARGET_ICON,
    SCOPE_ICON,
];

impl NerdIcons {
    #[must_use]
    pub fn shown(self, icon: &str) -> String {
        match self {
            Self::Covered => format!("{icon} "),
            Self::Missing => String::new(),
        }
    }

    #[must_use]
    pub fn origin_icon(self, role: OriginRole, text: &str) -> String {
        self.shown(match role {
            OriginRole::Host => HOST_ICON,
            OriginRole::System if text.starts_with("NixOS") => NIXOS_ICON,
            OriginRole::System => LINUX_ICON,
            OriginRole::Generation => GENERATION_ICON,
            OriginRole::Kernel => KERNEL_ICON,
        })
    }

    #[must_use]
    pub fn running_icon(self) -> String {
        self.shown(RUNNING_ICON)
    }

    #[must_use]
    pub fn waiting_icon(self) -> String {
        self.shown(WAITING_ICON)
    }

    #[must_use]
    pub fn lock_icon(self) -> String {
        self.shown(LOCK_ICON)
    }

    #[must_use]
    pub fn phase_icon(self, phase: Phase) -> String {
        self.shown(match phase {
            Phase::InitrdModuleLoading | Phase::StageTwoModuleLoading => MODULE_LOADING_ICON,
            Phase::InitrdStartup => INITRD_STARTUP_ICON,
            Phase::RealRootSwitch => ROOT_SWITCH_ICON,
            Phase::StageTwoStartup => STAGE_TWO_STARTUP_ICON,
            Phase::ConsoleHandover => CONSOLE_HANDOVER_ICON,
            Phase::SystemShutdown => SHUTDOWN_ICON,
            Phase::UserSessionStartup => USER_SESSION_ICON,
        })
    }

    pub(super) fn drawn_symbols(self) -> impl Iterator<Item = char> {
        let icons: &[&str] = match self {
            Self::Covered => &ALL_ICONS,
            Self::Missing => &[],
        };
        icons.iter().flat_map(|icon| icon.chars())
    }
}
