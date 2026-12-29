# Richer look with kmscon

By default bootvine draws on the kernel's virtual terminal with the console's
bitmap font: 16 colours, square tree lines and bracketed marks such as `[ ]`
and a `| / - \` spinner. That is what you get after installing it, and what
the [README](../README.md) and the [guide](guide.md) show first.

[kmscon](https://github.com/kmscon/kmscon) is an optional terminal that draws
on the screen with an anti-aliased TrueType font. bootvine can run inside it,
in the initrd, in stage 2 and at shutdown, and then shows a richer look. You
have to turn it on and pick a font yourself.

## What changes

The terminal and its font decide which of three looks bootvine has:

| Terminal and font | Look | Recordings |
| --- | --- | --- |
| Virtual terminal, bitmap font such as Terminus (the default) | 16 colours, or 8 with a 512-glyph font, square tree lines, `[ ]` marks, a `\| / - \` spinner | [boot](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/boot-on-vt.gif), [greetd-login](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/greetd-login.webp), [failing-units](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/failing-units.webp) |
| kmscon, TrueType font without Nerd Font glyphs | kmscon's palette, with rounded tree lines, round stage marks and progress bars; a `\| / - \` spinner | [kmscon-luks-volume](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/kmscon-luks-volume.webp) |
| kmscon, the "Mono" variant of a [Nerd Font](https://www.nerdfonts.com) | the same, with icons, a round spinner and powerline segments | [kmscon-getty-login](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/kmscon-getty-login.webp), and the scripted [boot](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/boot-on-kmscon.gif) and [shutdown](https://codeberg.org/wvhulle/bootvine/raw/branch/recordings/shutdown-on-kmscon.gif) |

bootvine asks fontconfig which characters the font named in
`BOOTVINE_TERMINAL_FONT` and its fallbacks cover, and draws with the richest
glyph set the font covers completely: Nerd Font, Unicode, code page or ASCII.
With a Nerd Font it draws its check, cross, play and stage marks
with the font's icons, puts an icon before the host, system, generation and
kernel in the header, before the running and waiting counts, before unit kinds
such as sockets and mounts, and in the password prompt, spins a Nerd Font
spinner for running units, and divides text with a powerline chevron. The
[guide](guide.md#marks-per-font) lists each mark per font.

## Before you switch

- kmscon and its libraries (pango, cairo, Mesa's GBM) add tens of megabytes to
  the initramfs, unless you
  [start kmscon in stage 2](#or-start-kmscon-in-stage-2).
- bootvine no longer switches terminals or repaints after other programs
  write to `tty12`; kmscon brings `tty12` forward and covers the kernel's
  text. bootvine shows passphrase prompts itself, and stops systemd's console
  password agent while it runs, since the agent would read the same keys
  behind kmscon. bootvine starts it again when it exits.
- kmscon reads the keyboard through evdev and xkbcommon, so the initramfs
  needs the `evdev` module, and kmscon needs the xkb layout passed with
  `--xkb-layout`. It ignores the kernel keymap that `console.keyMap` or
  `loadkeys` sets, so without the right xkb layout a passphrase is typed in
  the US layout.
- A bootvine built without its `fontconfig` feature, such as the static
  build, cannot read the font's coverage and draws the Unicode glyph set,
  without Nerd Font icons.

## Pick a font

For the full look, pick the "Mono" variant of a Nerd Font; the other variants
draw icons wider than one cell. Some popular ones:

| Family name | nixpkgs | Arch Linux |
| --- | --- | --- |
| `JetBrainsMono Nerd Font Mono` | `nerd-fonts.jetbrains-mono` | `ttf-jetbrains-mono-nerd` |
| `FiraCode Nerd Font Mono` | `nerd-fonts.fira-code` | `ttf-firacode-nerd` |
| `Hack Nerd Font Mono` | `nerd-fonts.hack` | `ttf-hack-nerd` |
| `DejaVuSansM Nerd Font Mono` | `nerd-fonts.dejavu-sans-mono` | `ttf-dejavu-nerd` |

Name the Nerd Font family, not the font it was patched from: `JetBrains Mono`
is the original font without icons, even when the Nerd Font is installed next
to it. `fc-list : family | grep 'Nerd Font Mono'` lists the families you have.

kmscon picks the font size from the screen resolution unless you set one.

## On NixOS

bootvine follows NixOS's own `services.kmscon` options into the initrd,
stage 2 and shutdown, so you configure kmscon in one place.

1. Turn it on, in one of two ways:

   - **kmscon everywhere**: kmscon also replaces the text logins on the
     virtual terminals, and bootvine follows it without further options.

     ```nix
     services.kmscon.enable = true;
     ```

   - **kmscon only for bootvine**: the text logins stay on the kernel's
     terminals.

     ```nix
     services.bootvine.kmscon.enable = true;
     ```

2. Add the font to `fonts.packages` and name its family:

   ```nix
   fonts.packages = [ pkgs.nerd-fonts.jetbrains-mono ];
   services.kmscon.config.font-name = "JetBrainsMono Nerd Font Mono";
   ```

   Only the regular and bold files of that family go into the initrd, a few
   megabytes even for a Nerd Font package of hundreds of megabytes. A font in
   home-manager's `home.packages` is not seen. The build fails when
   `font-name` names no family in `fonts.packages`, and prints a warning when
   the font has no Nerd Font glyphs; `nixos-rebuild` only shows that warning
   with `-L`, or later with `nix log`. Without `font-name`, kmscon uses
   fontconfig's `monospace`. Other kmscon settings in
   `services.kmscon.config`, such as `font-size` or `palette`, apply to
   bootvine too; `hwaccel` and `libseat` are left off in the initrd.

3. Set your keyboard layout if it is not US, so a disk passphrase is not typed
   in the US layout:

   ```nix
   services.xserver.xkb.layout = "be";
   services.kmscon.useXkbConfig = true;
   ```

   Or set `services.kmscon.config.xkb-layout` directly.

4. If kmscon comes from git after 10.1.2, with the rewritten configuration in
   `kmscon.toml`, tell the module so:

   ```nix
   services.bootvine.kmscon.configFormat = "toml";
   ```

   That kmscon ignores `--configdir` and `--no-reset-env`, still reports
   version 10.1.2, and resets the environment bootvine reads its font from,
   so bootvine draws Nerd Font glyphs the font may lack. With `toml` the
   module writes a `kmscon.toml` instead, translating `font-name`,
   `font-size`, `font-engine`, `palette`, `hwaccel`, `drm` and the `xkb-*`
   keys, and warns about the other keys in `services.kmscon.config`. Releases
   after 10.1.2 get `toml` by default.

5. [Load the graphics driver in the initrd](#load-the-graphics-driver-in-the-initrd),
   or [start kmscon in stage 2](#or-start-kmscon-in-stage-2), so the screen
   does not go black after the switch to the real root.

The module adds what kmscon needs in the initrd by itself: kmscon and its
libraries, the `evdev` module for the keyboard, the two font files, xkb's
layouts and fontconfig. bootvine draws with kmscon's palette; set it in
`services.kmscon.config`, as
[Setting the 16 colours](configuration.md#nixos-kmscon) shows.

## On other distributions

The drop-ins in `bootvine-systemd/system-files/systemd/kmscon/` run bootvine inside
kmscon in stage 2 once copied to `/etc/systemd/system/`. They use fontconfig's
`monospace`; to name a font, override `BOOTVINE_TERMINAL_FONT` in another
drop-in:

```ini
[Service]
Environment=BOOTVINE_TERMINAL_FONT="JetBrainsMono Nerd Font Mono"
```

bootvine does not yet add kmscon to a dracut or mkinitcpio initramfs, so the
initrd part of the boot keeps the default look.

## Load the graphics driver in the initrd

Load the driver of your graphics card in the initrd, whether the card is
integrated or discrete. Otherwise the screen goes black for a few seconds in
the middle of the boot, shortly after the switch to the real root.

Before a graphics driver is loaded, kmscon draws on the framebuffer the
firmware left behind, through the kernel's `simpledrm`. When the driver
loads, the kernel removes that framebuffer, kmscon moves to the card's own
display, and the monitor syncs to the mode the driver sets. The screen is
black while that happens. A driver loaded in stage 2 does this while the tree
is on screen; one loaded in the initrd does it before the tree is first
drawn:

| Graphics card | Modules |
| --- | --- |
| NVIDIA | `nvidia`, `nvidia_modeset`, `nvidia_drm` |
| AMD | `amdgpu` |
| Intel | `i915` or `xe` |

On NixOS:

```nix
boot.initrd.kernelModules = [ "nvidia" "nvidia_modeset" "nvidia_drm" ];
```

`systemd-modules-load.service` loads these, which takes a few seconds for
NVIDIA. kmscon has to stay off the screen until it has finished, so it starts
on the card's display, with the tree on the virtual terminal in the default
look during that time. When `boot.initrd.kernelModules` lists `nvidia_drm`
the module chooses this by itself; for another driver loaded this way, set it:

```nix
services.bootvine.phases.initrdModuleLoading.terminal = "virtual-terminal";
```

`bootvine-virtual-terminal.service` then runs bootvine on the virtual
terminal from the start of the initrd, and the kmscon unit, ordered after
`systemd-modules-load.service`, stops it once the driver is loaded. Its last frame stays in front until kmscon draws. The
monitor may still go black for a moment when the driver sets its mode.

Until bootvine starts, an error the driver logs brings up the kernel console
as a black screen. Lower the console log level to keep the boot loader's
screen instead, with `boot.consoleLogLevel = 3;` on NixOS.

The driver and its firmware make every initrd larger, for NVIDIA by about
70 MB. Each kernel and initrd is copied to the boot partition, so fewer
generations fit on it. The NixOS module therefore does not add the driver by
itself.

To see whether the driver loads in the initrd, compare its time with the
switch:

```sh
journalctl -b -o short-monotonic | grep -E 'Initialized .* on minor|Switching root'
```

### Or start kmscon in stage 2

To keep the driver out of the initrd, leave kmscon out of it as well:

```nix
services.bootvine.phases = {
  initrdModuleLoading.terminal = "virtual-terminal";
  initrdStartup.terminal = "virtual-terminal";
};
```

bootvine then draws on the virtual terminal in the initrd, with the default
look, and stays there through the switch to the real root. In stage 2,
`bootvine-kmscon-takeover.service` restarts it inside kmscon once
`systemd-modules-load.service` has loaded the driver. This costs:

- the initrd part of the boot in the default look;
- a moment of black between the two viewers: the last frame of the first
  stays in front until kmscon has the display, which is black until the
  second has drawn.

kmscon, its libraries and the font stay out of the initrd too, which makes it
smaller than with kmscon everywhere. The rows of the finished phases carry
over to the viewer inside kmscon.

### One terminal per phase

Each [phase](architecture.md#phases) of the boot that can draw has its own
option, `"virtual-terminal"` or `"kmscon"`:

| Option under `services.bootvine.phases` | Phase | Default |
| --- | --- | --- |
| `initrdModuleLoading.terminal` | the initrd until `systemd-modules-load.service` has finished | kmscon when `services.bootvine.kmscon.enable`, unless `boot.initrd.kernelModules` lists `nvidia_drm` |
| `initrdStartup.terminal` | the rest of the initrd, through the switch to the real root | the same |
| `stageTwoModuleLoading.terminal` | stage 2 until `systemd-modules-load.service` has finished | what `initrdStartup` has |
| `stageTwoStartup.terminal` | the rest of stage 2, through the hand-over | kmscon when `services.bootvine.kmscon.enable` |
| `systemShutdown.terminal` | the shutdown | the same |

During one boot the terminal can change from the virtual terminal to kmscon,
not back; the module rejects the other order.

## Display mode at shutdown

`sudo bootvine preview shutdown --on-console` runs the same console take-over
and the same kmscon as a shutdown and then returns to the desktop, so what
follows can be checked without shutting down; see
[Preview in your terminal](guide.md#preview-in-your-terminal).

A monitor that changes mode goes black while it re-syncs, for several seconds
on some. That happens at shutdown when the desktop runs another mode than the
kernel console, for example 7680x2160 at 120 Hz against the monitor's preferred
3840x1080.

- **Bootvine keeps the mode.** `take-shutdown-console` puts bootvine's terminal
  in graphics mode before bringing it forward, so the kernel console does not
  restore its own mode, and the desktop's last frame stays on screen until
  kmscon draws.
- **kmscon keeps the mode.** On NixOS with the TOML config format, bootvine
  sets `video.keep-mode = true`. On other distributions, set it in
  `kmscon.toml` if your kmscon has the option.
- **Text is smaller at a higher mode** unless kmscon scales the font; set the
  font size for the shutdown unit if it is.

If kmscon fails to start at shutdown, the desktop's last frame stays on screen
until the machine powers off.

## Check

After a reboot, see which glyphs bootvine picked:

```sh
journalctl -b -t bootvine -o verbose --grep picked | grep -E 'MESSAGE|TIER'
```

`TIER=NerdFont` means the font has every Nerd Font glyph bootvine draws. `TIER=Unicode` means
it lacks some of them and bootvine draws without icons; check that
`font-name` names the Nerd Font family.
