{
  perSystem =
    {
      config,
      craneLib,
      craneSourceArgs,
      ...
    }:
    {
      checks.lint-clippy = craneLib.cargoClippy (
        craneSourceArgs
        // {
          cargoArtifacts = config.packages.bootvine-dependencies;
          cargoClippyExtraArgs = "--workspace --all-targets -- --deny warnings";
        }
      );
      checks.lint-clippy-systemd = craneLib.cargoClippy (
        craneSourceArgs
        // {
          pname = "bootvine-systemd";
          cargoArtifacts = config.packages.bootvine-dependencies;
          cargoClippyExtraArgs = "-p bootvine --all-targets --no-default-features --features systemd -- --deny warnings";
        }
      );
      checks.lint-clippy-dracut = craneLib.cargoClippy (
        craneSourceArgs
        // {
          pname = "bootvine-dracut";
          cargoArtifacts = config.packages.bootvine-dependencies;
          cargoClippyExtraArgs = "-p bootvine --all-targets --no-default-features --features dracut -- --deny warnings";
        }
      );
      checks.lint-clippy-openrc = craneLib.cargoClippy (
        craneSourceArgs
        // {
          pname = "bootvine-openrc";
          cargoArtifacts = config.packages.bootvine-dependencies;
          cargoClippyExtraArgs = "-p bootvine --all-targets --no-default-features --features openrc -- --deny warnings";
        }
      );
    };
}
