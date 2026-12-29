# Development

## Layout

| Folder | Holds |
| --- | --- |
| `bootvine/` | the published crate: the `bootvine` binary, which is the command line only |
| `bootvine-console/` | the console session: taking over the terminal, the live runtime and the screen loop |
| `bootvine-screen/` | the screen as data and pure functions |
| `bootvine-service-manager/` | the `ServiceManager` traits the init crates implement and the `BootTimeline` trait, with the types and errors it shares and the install and health procedures written against it |
| `bootvine-systemd/`, `bootvine-openrc/` | the systemd and OpenRC sides |
| `bootvine-sample-runs/` | the invented sample runs behind `bootvine preview --sample`, an optional feature of `bootvine` |
| `recording-tapes/` | the VHS tapes that record the sample runs |
| `vm-tests/` | the VM checks: `nixos/` with sample machines, the flows that run on them and shared features and helpers, and `distributions/` for other distributions |
| `tasks/` | repository tasks as Nushell scripts, run from the dev shell with `nu tasks/<file>.nu <task>` |
| `flake-modules/` | the flake, one [flake-parts](https://flake.parts) module per feature; every file here is loaded |
| `nix/` | what works without flakes, through `default.nix`: the package, the NixOS module and the overlay, plus the source and metadata the flake's build shares with them |

## Setup

Work inside the dev shell (`direnv allow` once, with
[direnv](https://direnv.net)). Version control is
[jj](https://github.com/jj-vcs/jj), not the `git` CLI.

`cargo build` and `cargo test` act on every crate. The service manager and the
boot timeline are chosen at compile time, by features of `bootvine`:

| Features | Service manager | Phases named after |
| --- | --- | --- |
| default (`nixos`, which enables `systemd`) | systemd | NixOS: `Stage 2`, `Root switch` |
| `--no-default-features --features systemd` | systemd | systemd: `Userspace`, `Switch root` |
| `--no-default-features --features dracut` | systemd | dracut's hook points in the initrd, then systemd's |
| `--no-default-features --features openrc` | OpenRC | OpenRC: `Runlevels` |

`systemd` and `openrc` exclude each other, and so do `nixos` and `dracut`;
lint all four builds before committing.

## Before committing

```sh
cargo clippy --workspace --all-targets
cargo clippy -p bootvine --all-targets --no-default-features --features systemd
cargo clippy -p bootvine --all-targets --no-default-features --features dracut
cargo clippy -p bootvine --all-targets --no-default-features --features openrc
ast-grep scan --error
cargo fmt --all
nu tasks/release-tasks.nu check-commit-messages origin/main..HEAD
```

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org).
jj runs no git hooks; git users can install them with `prek install`.
See the [code style](style.md) for the conventions these enforce.

## Tests

| What | Command |
| --- | --- |
| Unit tests | `cargo test --workspace` |
| Sample runs | `cargo run -- preview boot --sample` (also `shutdown`, `--sample=encrypted-root`, `--look virtual-terminal` or `kmscon`) |
| Your own last boot | `cargo run -- preview boot`; see `--help` |
| A sample machine in a window | `nix run .#sample-vm-<machine>` |
| One VM check | `nix build .#checks.x86_64-linux.vm-<flow>-on-<machine>` |
| A group of VM checks | `nu tasks/vm-checks.nu run <group>`, with `quick`, `desktop`, `power`, `distributions` or `all`. It refuses a working copy with uncommitted changes unless you pass `--with-uncommitted-changes` |
| The VM checks and what each does | `nu tasks/vm-checks.nu list` |
| A VM check against an older release | `nu tasks/vm-checks.nu compare v0.1.6 vm-<flow>-on-<machine>` |
| Every check | `nix flake check` |

The `vm-*` checks need KVM. Codeberg's CI has none, so run them locally before
pushing a change to the console, the units or the initramfs hooks. Prefix VM
commands with `env -u LD_LIBRARY_PATH` if your shell exports libraries that
clash with [QEMU](https://www.qemu.org).

### Debugging a VM check

- A failed check leaves its log in `nix log <drv>`; the serial console and
  bootvine's journal lines are in it.
- Step through a NixOS check by hand:
  `nix run .#checks.x86_64-linux.vm-<flow>-on-<machine>.driverInteractive`, then call
  `test_script()`.
- The checks record the console: frames land in the check's output under
  `recording/`.
- To see bootvine on your own user manager without a VM, start the sample
  units and watch them:

  ```sh
  units=$(nix build --no-link --print-out-paths .#sample-unit-files)
  systemctl --user link --runtime $units/*
  systemctl --user start --no-block bootvine-sample-services.target
  cargo run --bin bootvine -- --user --target bootvine-sample-services.target --hold 3s
  systemctl --user stop $(ls $units)
  systemctl --user disable --runtime $(ls $units)
  ```

### Adding a NixOS VM check

1. Pick a machine in `vm-tests/nixos/machines/`, or add one there with its name
   and a one-line description in `vm-tests/nixos/default.nix`. That creates the
   app `sample-vm-<machine>`.
2. Add the flow and machine to `flowPairs` in the same file. That creates the
   check `vm-<flow>-on-<machine>`. Describe a new flow in `flowDescriptions`.
3. Write `flows/<flow>/<machine>.py`, with units only this check needs in
   `flows/<flow>/<machine>.nix`. The helpers in `vm-tests/nixos/helpers/` are in
   scope: `wait_for_screen("Initrd", "unit")` waits for text on bootvine's
   screen, `assert_bootvine_in_front()` checks the console, `bootvine_journal()`
   and `wait_for_bootvine_message()` read the journal.
4. Wait on held units or screen text, never on `sleep`. Hold a unit with
   `bootvineCheck.unitHolds.<unit> = "start"` (or `"stop"`, `"initrd-start"`),
   and release it with `release_unit("<unit>")`. While a passphrase prompt is
   open, run `systemctl` through `run_systemctl()`, which starts no password
   agent of its own.
5. End with `bootvine health` where it applies: it fails the check if the
   units, the initramfs or this boot's run are off.

### Checks on other distributions

The checks in `vm-tests/distributions/` boot a distribution image in QEMU and
read a report from its serial console. They use a static bootvine, since
those images have no Nix store, and each asserts the phases of the timeline
its build was compiled with:

| Check | Image | Static package | Timeline |
| --- | --- | --- | --- |
| `vm-fedora-dracut` | Fedora Cloud | `bootvine-static-dracut` | `DracutStages` |
| `vm-ubuntu-dracut` | Ubuntu cloud image | `bootvine-static-dracut` | `DracutStages` |
| `vm-arch-mkinitcpio` | Arch Linux cloud image | `bootvine-static-systemd` | `SystemdStages` |
| `vm-alpine-openrc` | Alpine | `bootvine-static-openrc` | `OpenrcRunlevels` |

They are NixOS driver tests without NixOS nodes: the test script starts the
distribution image with `create_machine`, waits for markers on the serial
console and asserts on the report between them. The three systemd checks
share `cloud-image-check.nix` and `cloud_image_flow.py`: cloud-init installs
bootvine and rebuilds the initramfs on a first boot, and a second boot prints
`bootvine health`, the unit's journal and the phases the viewer entered,
which the flow compares with the expected list. They are in the
`distributions` group only, so `nu tasks/vm-checks.nu run quick` and CI do
not run them. The driver prints the guest's serial console into the build
log, each line prefixed with the guest's name. To update one, change the release and hash of the image at the
top of its `check.nix`; `nix build` prints the new hash after a mismatch.
Arch's mirror keeps only recent image builds, so that one needs a new build
number now and then.

## Reading a boot from the journal

Bootvine logs to the journal through
[tracing-journald](https://docs.rs/tracing-journald), with the variable parts
of each event as journal fields. One command lines its events up with the
kernel's, kmscon's and PID 1's:

```sh
journalctl -b -o short-monotonic -t bootvine -t kmscon -t kernel -t systemd \
  --grep 'bootvine|kmscon|fbcon|Console:|drm|Switching root|modules-load'
```

For the fields of bootvine's own events, ask for JSON:

```sh
journalctl -b -t bootvine -o json --output-fields=MESSAGE,HOST,RUN,FINISHED_PHASE,NEXT_PHASE,TOOK_MS,UNITS,FAILED,VT,FROM
```

| Message | Fields | Marks |
| --- | --- | --- |
| `starting bootvine` | `VERSION` | the process started |
| `drew the first frame` | `TOOK_MS` | the end of the blank stretch before a viewer shows anything |
| `connected to the system manager` | `ATTEMPT`, `TOOK_MS` | units can be listed; `Again` follows a root switch |
| `watching the boot` | `UNIT`, `STAGE`, `PID`, `TRANSPORT` | the stage of systemd this viewer started in: `initrd`, `userspace`, `shutdown` or `user-manager` |
| `phase finished` | `FINISHED_PHASE`, `NEXT_PHASE`, `TOOK_MS`, `UNITS`, `FAILED` | every phase boundary |
| `lost the connection to the system manager` | | PID 1 re-executes at the root switch, or exits at shutdown |
| `another viewer follows, leaving the last frame in front` | | the virtual-terminal viewer makes way for kmscon |
| `cleared the earlier viewer's frame from the virtual terminal` | `VT` | the kmscon viewer took over |
| `reached, handing the console over` | `UNIT` | the hand-over started |
| `taking the console for the shutdown` | `VT`, `FROM` | `take-shutdown-console` switched terminals, before kmscon starts |
| `the watch ended, staying until systemd reports the boot as finished` | | the viewer left the screen but keeps systemd's status output quiet |

Every event of a viewer also carries `HOST` (`virtual-terminal` or
`hosted-terminal`), `SCOPE` and `RUN`, so `journalctl -b HOST=hosted-terminal`
lists only the kmscon viewer.

- **Level**: `BOOTVINE_LOG_LEVEL` in the unit's environment (`error`, `warn`,
  `info`, `debug`, `trace`; `info` when unset). On NixOS set
  `services.bootvine.logLevel`. `debug` adds the terminal font probe, each
  attempt to reach systemd and the handling of password prompts.
- **Root switch**: between the moment PID 1 moves `/run` and the moment
  bootvine enters the new root, the journal socket is out of reach and events
  are dropped. Bootvine therefore logs the lost connection only after it has
  entered the new root.

## Repository tasks

Run them from the repository root inside the dev shell (direnv, or `nix develop`).

| Task | Does |
| --- | --- |
| `nu tasks/recordings.nu record-screencasts` | re-records the demo animations and the VM check recordings into `recordings/` |
| `nu tasks/recordings.nu publish-recordings` | force-pushes `recordings/` to the `recordings` branch, which the README and the guide link to |
| `nu tasks/default-config.nu sync-default-config` | rewrites the defaults in [configuration](configuration.md#defaults) from `bootvine defaults` |

## CI and releases

Every push and pull request builds and tests bootvine, runs clippy and the
pre-commit hooks, and evaluates the flake. CI steps run the tasks in small
shells that hold only what they need: `nix develop .#ci` for the scripts and
`.#ci-cargo` when they also need the Rust toolchain, `.#ci-recordings` when they
record the screencasts. Builds on `main` go to the `wvhulle`
[Cachix](https://www.cachix.org) cache, which the flake offers as a
substituter.

[release-plz](https://release-plz.dev) keeps a pull request labelled `release`
open that bumps the version and the changelog; merging it publishes the crate,
tags `v<version>` and creates the Codeberg release. Preview it with
`release-plz update`. A weekly job opens a pull request that updates
`Cargo.lock` and `flake.lock`.

Pushes to `main` that touch the sources re-record the screencasts and the VM
check recordings, and force-push them to the `recordings` branch when they
changed. The job builds NixOS VM checks, so it runs only on a Woodpecker agent
labelled `kvm=true`, and the repository must be trusted in Woodpecker so that
the step can mount `/dev/kvm`.
