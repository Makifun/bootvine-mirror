{
  perSystem =
    {
      config,
      lib,
      pkgs,
      system,
      ...
    }:
    {
      checks = lib.optionalAttrs (system == "x86_64-linux") {
        vm-alpine-openrc = import ../vm-tests/distributions/alpine-openrc/check.nix {
          inherit lib pkgs;
          staticBootvine = config.packages.bootvine-static-openrc;
        };
        vm-arch-mkinitcpio = import ../vm-tests/distributions/arch-mkinitcpio/check.nix {
          inherit lib pkgs;
          staticBootvine = config.packages.bootvine-static-systemd;
        };
        vm-fedora-dracut = import ../vm-tests/distributions/fedora-dracut/check.nix {
          inherit lib pkgs;
          staticBootvine = config.packages.bootvine-static-dracut;
        };
        vm-ubuntu-dracut = import ../vm-tests/distributions/ubuntu-dracut/check.nix {
          inherit lib pkgs;
          staticBootvine = config.packages.bootvine-static-dracut;
        };
      };
    };
}
