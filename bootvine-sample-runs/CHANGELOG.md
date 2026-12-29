# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.7.0](https://codeberg.org/wvhulle/bootvine/compare/bootvine-sample-runs-v0.6.0...bootvine-sample-runs-v0.7.0) - 2026-12-29

### Added

- follow shutdowns on the boot console
- move install commands from xtask into clap subcommands
- show why units failed, with their last journal lines
- support OpenRC behind one ServiceManager trait
- build without libdbus or libsystemd headers

### Changed

- reorganise flake, tests and repo tasks
- keep recordings on an orphan branch
- [**breaking**] keep init-system code in the init crates behind one trait
- use ratatui layout where possible instead of raw in arithmetic
- play the sample runs through bootvine preview --sample
- deduplicate version numbers in subcrates
- name elements with patterns instead of literal indexes, and forbid the indexes with an ast-grep rule

### Documentation

- compact README, move workflow to CONTRIBUTING
- add boot screenshots
- GIFs and install steps
- automate gif generation
- improve documentation of settings using a subcommand
- add metadata for crates.io
- diagrams architecture
- improve phrasing
- give each operating system its own install and configuration page
- lead with the console look and give kmscon its own page
- point the guide, readme and development notes at bootvine preview

### Fixed

- separation of tree and timeline
- arrow glyph
- add luks prompt to fix broken on external keyboard
- make prompt LUKS more visible
- add license
- handover too early
- deal with scripted initrd changes in nixos unstable
- bootvine shows up too late during shutdown
- [**breaking**] completely handover choice of colors or theme to the terminal running the screen
- *(systemd)* hand over to a restarted viewer when SELinux denies the one from the initrd

### Other

- libdbus feed thread, dedicated VT, stage sections, bead timeline, demo example
- portable unit, dracut and mkinitcpio hooks, self-quieting console, minimal NixOS module
- palette options, finished-run timeline, readable unit names, repaint on reconnect, handover frame
- rename boot-tree to bootvine
- Update README.md

### Testing

- shutdown demo
- name VM checks after the flow and the machine it runs on
