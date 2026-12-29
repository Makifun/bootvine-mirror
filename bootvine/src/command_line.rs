use std::{
    env::{self, VarError},
    error::Error,
    fmt::Display,
    io::ErrorKind,
    panic,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

#[cfg(feature = "fontconfig")]
use bootvine_console::console_session::initrd_font_files::{CopyFontFilesOptions, copy_font_files};
use bootvine_console::{
    config_reading::{ConfigError, read_config_file},
    console_session::{
        live_runtime::hosted_console_look,
        replayed_preview::{
            PlaybackSpeed, PreviewSettings, SimulatedConsole, preview_replayed_run,
        },
        saved_console_state::{
            EarlierTerminalReturn, StatusOutputRestore, console_runtime, restore_console_state,
            save_console_state,
        },
        terminal_font_coverage::TerminalFontError,
        watch_loop::{Settings, run},
    },
    phases::{
        hibernation_resume::{close_resume_console, open_resume_console},
        system_shutdown::{EarlierTerminalRecord, take_shutdown_console},
    },
    system_install::{
        install_files::{InstallOptions, UninstallOptions, install_files, uninstall_files},
        install_health::{OverallHealth, report_health},
    },
};
#[cfg(feature = "sample-runs")]
use bootvine_sample_runs::{
    scenarios,
    scripted_run::{SampleAppearance, play},
};
use bootvine_screen::{
    boot_model::{BootProgress, RootRequest, RunRequest, Scope},
    boot_view::console_palette::ConsoleLook,
    screen_settings::config_file::{Config, Timing},
};
use bootvine_service_manager::{
    STARTING_MESSAGE,
    boot_timeline::BootTimeline,
    console_answers::StatusRelease,
    console_session_error::ConsoleSessionError,
    service_manager::{RunReplay, ServiceManager, SystemInstall, UnitVocabulary},
};
use clap::{Args, Parser, Subcommand, ValueEnum};
use jiff::fmt::friendly::SpanParser;
use ser_nix::Error as NixError;
use toml::ser::Error as TomlError;
use tracing::{error, info, info_span};
use tracing_subscriber::{filter::LevelFilter, layer::SubscriberExt, util::SubscriberInitExt};

#[derive(Parser)]
#[command(
    version,
    about = "Live dependency tree of boot jobs under systemd or OpenRC",
    long_about = "Live dependency tree of boot jobs under systemd or OpenRC.

Without a subcommand bootvine watches the boot (or, with --shutdown, the shutdown) that is in progress and draws it on the terminal it was started on. The units that `bootvine install` sets up start it that way; the subcommands below install it, check it and preview it.",
    after_help = "Examples:
  bootvine preview boot        Replay this boot in the terminal, with your settings
  bootvine --user              Watch your user service manager start its units
  bootvine health              Check that the next boot will show bootvine
  bootvine defaults            Print every setting with its default value",
    args_conflicts_with_subcommands = true,
    help_expected = true,
    propagate_version = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    watch: WatchOptions,
}

#[derive(Clone, Copy, ValueEnum)]
enum WatchedScope {
    #[value(help = "The system service manager, PID 1")]
    System,
    #[value(help = "The service manager of your user session")]
    User,
}

#[derive(Clone, Copy, ValueEnum)]
enum WatchedRun {
    #[value(help = "From the initrd up to the default target")]
    Boot,
    #[value(help = "From the request to power off or reboot until systemd leaves")]
    Shutdown,
}

#[derive(Args)]
struct WatchOptions {
    #[arg(
        long = "user",
        num_args = 0,
        default_value = "system",
        default_missing_value = "user",
        help = "Watch the user service manager instead of PID 1"
    )]
    scope: WatchedScope,
    #[arg(
        long = "shutdown",
        num_args = 0,
        default_value = "boot",
        default_missing_value = "shutdown",
        help = "Follow a shutdown instead of a boot; started by bootvine-shutdown.service"
    )]
    request: WatchedRun,
    #[arg(
        long,
        value_name = "UNIT",
        help = "Root unit of the tree; defaults to the manager's default target"
    )]
    target: Option<String>,
    #[arg(
        long,
        value_name = "DURATION",
        value_parser = |raw: &str| SpanParser::new().parse_unsigned_duration(raw),
        help = "How long the final frame stays on screen, e.g. 1s or 500ms; overrides timing.keep-final-frame-for"
    )]
    hold: Option<Duration>,
    #[arg(
        long,
        value_name = "FILE",
        default_value = "/etc/bootvine.toml",
        help = "TOML file with [colors.*] and [timing] tables; see `bootvine defaults`"
    )]
    config: PathBuf,
}

#[derive(Subcommand)]
enum Command {
    #[command(about = "Print every setting with its default value")]
    Defaults(DefaultsOptions),
    #[command(about = "Exit with an error if a config file is unreadable or invalid")]
    Check(CheckOptions),
    #[command(
        about = "Install this binary and the systemd units or OpenRC script, and enable them; asks sudo when needed"
    )]
    Install(InstallOptions),
    #[command(about = "Disable and remove what install put in place")]
    Uninstall(UninstallOptions),
    #[command(
        about = "Check that the units, the config, the initramfs and this boot's run of bootvine are in order, with a fix for each problem"
    )]
    Health,
    #[command(
        about = "Let the kernel's image loading progress reach the console; started before systemd-hibernate-resume.service"
    )]
    OpenResumeConsole,
    #[command(
        about = "Exit 0 while the boot is in progress and 1 once it has finished; run as ExecCondition of bootvine.service"
    )]
    BootInProgress,
    #[command(about = "Undo open-resume-console when no hibernated image was restored")]
    CloseResumeConsole,
    #[command(
        about = "Remember the kernel console level before the viewer silences it; run as ExecStartPre of the bootvine units"
    )]
    SaveConsoleState,
    #[command(
        about = "Save the console state, bring bootvine's terminal forward and silence the status output of the service manager before the viewer starts; run as ExecStartPre of bootvine-shutdown.service"
    )]
    TakeShutdownConsole(TakeConsoleOptions),
    #[command(
        about = "Restore the kernel console level and systemd's status output however the viewer ended; run as ExecStopPost of the bootvine units"
    )]
    RestoreConsoleState(RestoreConsoleOptions),
    #[command(
        about = "Replay the last boot or shutdown from the journal, or play a sample run, with the current settings",
        long_about = "Replay the last boot or shutdown from the journal, or play a sample run, with the current settings.

The replay is rebuilt from the jobs the system manager logged: which units started or stopped, when, and how they ended. It shows them with the colours, glyphs and timing of the config file, so a change to the settings can be judged without rebooting. Orderings and descriptions come from the units as they are now; units of the initrd hang directly under their phase, and the time a job waited in the queue is not logged. A boot is replayed up to its default target. Reading the journal of the system manager needs root or membership of the systemd-journal group.

With --sample the run is an invented one instead: a desktop machine with slow and failing units, or a boot that asks for a passphrase. It needs no journal and no systemd, so it shows bootvine on any machine. It is left out of builds without the sample-runs feature.

--look draws the kernel console's 16 colours and bitmap-font glyphs, or kmscon's look with a Nerd Font, in whatever terminal the preview runs in. The kmscon look needs a Nerd Font Mono in that terminal.

With --on-console a shutdown is shown where a real one shows: bootvine-preview-shutdown.service takes bootvine's virtual terminal as bootvine-shutdown.service does, runs inside kmscon where configured, and returns to the terminal it came from when the replay ends, at the latest after two minutes. A graphical session gives up the display for that time, which makes it a quick check for a blank screen or a change of display mode.

q quits. In the sample with an encrypted root the passphrase is demo, and Esc quits while it asks.",
        after_help = "Examples:
  bootvine preview boot                           Replay this boot
  bootvine preview shutdown                       Replay the shutdown before this boot
  bootvine preview boot --speed 4                 Four times as fast as it happened
  bootvine preview boot --config ./draft.toml     Try settings before installing them
  bootvine preview boot --sample                  An invented boot, on any machine
  bootvine preview boot --sample=encrypted-root   The same, asking for a passphrase
  bootvine preview boot --look virtual-terminal   With the kernel console's colours and glyphs
  sudo bootvine preview shutdown --on-console     Show it where a shutdown shows, then return"
    )]
    Preview(PreviewOptions),
    #[cfg(feature = "fontconfig")]
    #[command(
        about = "Copy the regular and bold files of a font family into a directory, for an initramfs that runs bootvine inside kmscon; warns when the font lacks Nerd Font glyphs"
    )]
    CopyFontFiles(CopyFontFilesOptions),
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum PreviewPlace {
    #[value(help = "Draw in the terminal the command runs in")]
    ThisTerminal,
    #[value(help = "Take bootvine's virtual terminal through bootvine-preview-shutdown.service")]
    Console,
}

#[cfg(feature = "sample-runs")]
#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum SampleScenario {
    #[value(help = "Invented units of a desktop machine, some of them failing")]
    Plain,
    #[value(
        help = "A boot that asks for the passphrase of an encrypted root; the passphrase is demo"
    )]
    EncryptedRoot,
}

fn positive_speed_factor(raw: &str) -> Result<f64, String> {
    match raw.parse() {
        Ok(factor) if factor > 0.0 && f64::is_finite(factor) => Ok(factor),
        Ok(_) => Err("the speed is a positive number, such as 2 or 0.5".to_owned()),
        Err(error) => Err(format!("{error}")),
    }
}

#[derive(Args)]
struct PreviewOptions {
    #[arg(value_enum, value_name = "RUN", help = "Which run to replay")]
    run: WatchedRun,
    #[arg(
        long = "on-console",
        num_args = 0,
        default_value = "this-terminal",
        default_missing_value = "console",
        help = "Show the shutdown the way the machine does: start bootvine-preview-shutdown.service, which takes bootvine's virtual terminal, runs inside kmscon where configured, and returns to this terminal afterwards. Needs root"
    )]
    place: PreviewPlace,
    #[cfg(feature = "sample-runs")]
    #[arg(
        long,
        value_enum,
        value_name = "SCENARIO",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "plain",
        conflicts_with_all = ["place", "boots_back", "speed"],
        help = "Play an invented sample run instead of this machine's journal; works on any machine, without systemd"
    )]
    sample: Option<SampleScenario>,
    #[arg(
        long,
        value_enum,
        value_name = "CONSOLE",
        help = "Draw with the colours and glyphs of this console, whatever terminal the preview runs in; by default those of the terminal it runs in"
    )]
    look: Option<SimulatedConsole>,
    #[arg(
        long = "boots-back",
        value_name = "COUNT",
        help = "Replay from an earlier boot: 0 is this boot, 1 the one before. Defaults to this boot for a boot and the one before for a shutdown"
    )]
    boots_back: Option<usize>,
    #[arg(
        long,
        value_name = "FACTOR",
        value_parser = positive_speed_factor,
        help = "Play this many times faster than it happened; by default real time, sped up so the replay takes at most half a minute"
    )]
    speed: Option<f64>,
    #[arg(
        long,
        value_name = "DURATION",
        value_parser = |raw: &str| SpanParser::new().parse_unsigned_duration(raw),
        help = "How long the final frame stays on screen, e.g. 1s or 500ms; overrides timing.keep-final-frame-for"
    )]
    hold: Option<Duration>,
    #[arg(
        long,
        value_name = "FILE",
        default_value = "/etc/bootvine.toml",
        help = "TOML file with [colors.*] and [timing] tables; see `bootvine defaults`"
    )]
    config: PathBuf,
}

#[derive(Args)]
struct TakeConsoleOptions {
    #[arg(
        long,
        value_enum,
        default_value_t = EarlierTerminalRecord::Forget,
        help = "Whether to record the terminal that was in front, for restore-console-state to return to; a preview records it"
    )]
    earlier_terminal: EarlierTerminalRecord,
}

#[derive(Args)]
struct RestoreConsoleOptions {
    #[arg(
        long,
        value_enum,
        default_value_t = EarlierTerminalReturn::UnlessCleanExit,
        help = "When to switch back to a recorded earlier terminal: unless the unit exited cleanly, or always, as after a preview"
    )]
    earlier_terminal: EarlierTerminalReturn,
    #[arg(
        long,
        value_enum,
        default_value_t = StatusOutputRestore::Always,
        help = "When to restore systemd's status output: always, or unless the unit exited cleanly (SERVICE_RESULT=success), which leaves it silenced for bootvine-shutdown.service to restore"
    )]
    status_output: StatusOutputRestore,
}

#[derive(Args)]
struct DefaultsOptions {
    #[arg(
        long,
        value_enum,
        default_value_t = DefaultsFormat::Toml,
        help = "The format to print the defaults in"
    )]
    format: DefaultsFormat,
}

#[derive(Args)]
struct CheckOptions {
    #[arg(
        value_name = "FILE",
        help = "Config file to check, such as /etc/bootvine.toml"
    )]
    path: PathBuf,
}

#[derive(Clone, Copy, ValueEnum)]
enum DefaultsFormat {
    #[value(help = "A config file for /etc/bootvine.toml")]
    Toml,
    #[value(help = "An attribute set for services.bootvine.settings on NixOS")]
    Nix,
}

pub fn run_command_line<Timeline: BootTimeline<Manager: ServiceManager + Default>>() -> ExitCode {
    let service_manager = Timeline::Manager::default();
    let cli = Cli::parse();
    match cli.command {
        Some(Command::Defaults(options)) => report_outcome(
            render_defaults(options.format).map(|text| println!("{}", text.trim_end())),
        ),
        Some(Command::Check(options)) => {
            report_outcome(read_config_file(&options.path).map(drop).map_err(|source| {
                ConfigFileError {
                    path: options.path,
                    source,
                }
            }))
        }
        Some(Command::Install(options)) => {
            report_outcome(install_files(&service_manager, &options))
        }
        Some(Command::Uninstall(options)) => {
            report_outcome(uninstall_files(&service_manager, &options))
        }
        Some(Command::Health) => match report_health(&service_manager, env!("CARGO_PKG_VERSION")) {
            Ok(OverallHealth::Healthy) => ExitCode::SUCCESS,
            Ok(OverallHealth::Unhealthy) => ExitCode::FAILURE,
            Err(error) => report_outcome(Err(error)),
        },
        Some(Command::BootInProgress) => match current_boot_progress(&service_manager) {
            Ok(BootProgress::InProgress) => ExitCode::SUCCESS,
            Ok(BootProgress::Finished) => ExitCode::FAILURE,
            Err(error) => {
                eprintln!("bootvine: {error}");
                ExitCode::from(255)
            }
        },
        Some(Command::OpenResumeConsole) => {
            log_to_journal();
            let _helper = info_span!("open_resume_console").entered();
            report_outcome(open_resume_console())
        }
        Some(Command::CloseResumeConsole) => {
            log_to_journal();
            let _helper = info_span!("close_resume_console").entered();
            report_outcome(close_resume_console())
        }
        Some(Command::SaveConsoleState) => {
            log_to_journal();
            let _helper = info_span!("save_console_state").entered();
            report_outcome(save_console_state())
        }
        Some(Command::TakeShutdownConsole(options)) => {
            log_to_journal();
            let _helper = info_span!("take_shutdown_console").entered();
            report_outcome(take_shutdown_console(
                &service_manager,
                options.earlier_terminal,
            ))
        }
        Some(Command::RestoreConsoleState(options)) => {
            log_to_journal();
            let _helper = info_span!("restore_console_state").entered();
            report_outcome(restore_console_state(
                &service_manager,
                options.status_output,
                options.earlier_terminal,
            ))
        }
        Some(Command::Preview(options)) => match (options.place, options.run) {
            (PreviewPlace::Console, WatchedRun::Shutdown) => {
                report_outcome(service_manager.preview_shutdown_on_console())
            }
            (PreviewPlace::Console, WatchedRun::Boot) => {
                eprintln!(
                    "bootvine: only a shutdown can be previewed on the console; leave out --on-console to replay the boot in this terminal"
                );
                ExitCode::FAILURE
            }
            (PreviewPlace::ThisTerminal, _) => {
                log_to_journal();
                let _preview = info_span!("preview").entered();
                report_outcome(preview_logged_run::<Timeline>(&service_manager, &options))
            }
        },
        #[cfg(feature = "fontconfig")]
        Some(Command::CopyFontFiles(options)) => report_outcome(copy_font_files(&options)),
        None => watch_boot::<Timeline>(service_manager, cli.watch),
    }
}

fn current_boot_progress<Manager: ServiceManager>(
    service_manager: &Manager,
) -> Result<BootProgress, Manager::ManagerError> {
    console_runtime()?.block_on(service_manager.boot_progress())
}

fn report_outcome(outcome: Result<(), impl Display>) -> ExitCode {
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("bootvine: {error}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{}: {source}", path.display())]
struct ConfigFileError {
    path: PathBuf,
    source: ConfigError,
}

#[derive(Debug, thiserror::Error)]
enum DefaultsError {
    #[error(transparent)]
    Toml(#[from] TomlError),
    #[error(transparent)]
    Nix(#[from] NixError),
}

fn render_defaults(format: DefaultsFormat) -> Result<String, DefaultsError> {
    let defaults = toml::Table::try_from(Config::default())?;
    Ok(match format {
        DefaultsFormat::Toml => toml::to_string_pretty(&defaults)?,
        DefaultsFormat::Nix => ser_nix::to_string(&defaults)?,
    })
}

const LOG_LEVEL_VARIABLE: &str = "BOOTVINE_LOG_LEVEL";

fn log_to_journal() {
    let level = match env::var(LOG_LEVEL_VARIABLE) {
        Ok(named_level) => named_level.parse().unwrap_or_else(|error| {
            eprintln!("bootvine: {LOG_LEVEL_VARIABLE}={named_level}: {error}, logging at info");
            LevelFilter::INFO
        }),
        Err(VarError::NotPresent) => LevelFilter::INFO,
        Err(VarError::NotUnicode(named_level)) => {
            eprintln!(
                "bootvine: {LOG_LEVEL_VARIABLE}={} is not a level, logging at info",
                named_level.display()
            );
            LevelFilter::INFO
        }
    };
    match tracing_journald::layer() {
        Ok(journal_layer) => tracing_subscriber::registry()
            .with(journal_layer.with_field_prefix(None))
            .with(level)
            .init(),
        Err(error) => eprintln!("bootvine: cannot log to the journal: {error}"),
    }
}

const RESTART_EXIT_STATUS: u8 = 75;

fn watch_boot<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: Timeline::Manager,
    options: WatchOptions,
) -> ExitCode {
    log_to_journal();
    let default_panic_hook = panic::take_hook();
    panic::set_hook(Box::new(move |panic_info| {
        error!(panic = %panic_info, "the viewer panicked");
        default_panic_hook(panic_info);
    }));
    info!(version = env!("CARGO_PKG_VERSION"), "{STARTING_MESSAGE}");
    match watch_settings::<Timeline>(options) {
        Ok(settings) => match run(service_manager, &settings) {
            Ok(StatusRelease::ByRestartedViewer) => ExitCode::from(RESTART_EXIT_STATUS),
            watched => report_outcome(watched.map(drop)),
        },
        Err(preparation_error) => report_outcome(Err::<(), _>(preparation_error)),
    }
}

#[derive(Debug, thiserror::Error)]
enum WatchPreparationError {
    #[error(transparent)]
    ConfigFile(#[from] ConfigFileError),
    #[error("terminal font: {0}")]
    TerminalFont(#[from] TerminalFontError),
}

fn config_or_defaults(path: &Path) -> Result<Config, ConfigFileError> {
    match read_config_file(path) {
        Err(ConfigError::Unreadable(error)) if error.kind() == ErrorKind::NotFound => {
            Ok(Config::default())
        }
        Err(source) => Err(ConfigFileError {
            path: path.to_owned(),
            source,
        }),
        Ok(config) => Ok(config),
    }
}

#[derive(Debug, thiserror::Error)]
enum PreviewError<Replay: Error> {
    #[error(transparent)]
    Preparation(#[from] WatchPreparationError),
    #[error(transparent)]
    Replay(Replay),
    #[cfg(feature = "sample-runs")]
    #[error(
        "the sample with an encrypted root is a boot; run `bootvine preview boot --sample=encrypted-root`"
    )]
    SampleIsABoot,
    #[error(transparent)]
    ConsoleSession(#[from] ConsoleSessionError),
}

fn preview_logged_run<Timeline: BootTimeline<Manager: ServiceManager>>(
    service_manager: &Timeline::Manager,
    options: &PreviewOptions,
) -> Result<(), PreviewError<<Timeline::Manager as RunReplay>::ReplayError>> {
    let config = config_or_defaults(&options.config).map_err(WatchPreparationError::from)?;
    let look = match options.look {
        Some(console) => ConsoleLook::from(console),
        None => hosted_console_look().map_err(WatchPreparationError::from)?,
    };
    #[cfg(feature = "sample-runs")]
    if let Some(sample) = options.sample {
        let scenario = match (options.run, sample) {
            (WatchedRun::Boot, SampleScenario::Plain) => &scenarios::boot::SCENARIO,
            (WatchedRun::Boot, SampleScenario::EncryptedRoot) => &scenarios::luks_unlock::SCENARIO,
            (WatchedRun::Shutdown, SampleScenario::Plain) => &scenarios::shutdown::SCENARIO,
            (WatchedRun::Shutdown, SampleScenario::EncryptedRoot) => {
                return Err(PreviewError::SampleIsABoot);
            }
        };
        let appearance = SampleAppearance {
            look,
            colors: config.colors,
        };
        return Ok(play(scenario, appearance)?);
    }
    let request = match options.run {
        WatchedRun::Boot => RunRequest::Boot,
        WatchedRun::Shutdown => RunRequest::Shutdown,
    };
    let boots_back = options.boots_back.unwrap_or(match request {
        RunRequest::Boot => 0,
        RunRequest::Shutdown => 1,
    });
    let settings = PreviewSettings {
        colors: config.colors,
        timing: Timing {
            keep_final_frame_for: options.hold.unwrap_or(config.timing.keep_final_frame_for),
            ..config.timing
        },
        look,
        speed: options.speed.map_or(
            PlaybackSpeed::FittedToHalfMinute,
            PlaybackSpeed::TimesRealTime,
        ),
    };
    console_runtime()?.block_on(async {
        let replayed_run = service_manager
            .replayed_run(request, boots_back)
            .await
            .map_err(PreviewError::Replay)?;
        Ok(preview_replayed_run::<Timeline>(replayed_run, settings).await?)
    })
}

fn watch_settings<Timeline: BootTimeline<Manager: ServiceManager>>(
    options: WatchOptions,
) -> Result<Settings<Timeline>, WatchPreparationError> {
    let config = config_or_defaults(&options.config)?;
    Ok(Settings {
        scope: match options.scope {
            WatchedScope::User => Scope::User,
            WatchedScope::System => Scope::System,
        },
        request: match options.request {
            WatchedRun::Shutdown => RunRequest::Shutdown,
            WatchedRun::Boot => RunRequest::Boot,
        },
        target: options
            .target
            .map_or(RootRequest::ManagerDefault, |target| {
                RootRequest::Named(Timeline::Manager::named_unit(&target))
            }),
        timing: Timing {
            keep_final_frame_for: options.hold.unwrap_or(config.timing.keep_final_frame_for),
            ..config.timing
        },
        colors: config.colors,
        hosted_look: hosted_console_look()?,
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Cli;

    #[test]
    fn command_line_definition_passes_clap_checks() {
        Cli::command().debug_assert();
    }
}
