use std::process::ExitCode;

use bootvine::command_line::run_command_line;
#[cfg(feature = "openrc")]
use bootvine_openrc::OpenrcRunlevels;
#[cfg(feature = "systemd")]
use bootvine_systemd::boot_timelines::NixosStages;

#[cfg(all(feature = "systemd", feature = "openrc"))]
compile_error!("enable only one of the features systemd and openrc");
#[cfg(not(any(feature = "systemd", feature = "openrc")))]
compile_error!("enable one of the features systemd and openrc");

#[cfg(feature = "systemd")]
type CompiledTimeline = NixosStages;
#[cfg(all(feature = "openrc", not(feature = "systemd")))]
type CompiledTimeline = OpenrcRunlevels;

fn main() -> ExitCode {
    run_command_line::<CompiledTimeline>()
}
