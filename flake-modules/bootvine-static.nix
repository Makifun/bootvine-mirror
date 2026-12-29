{
  perSystem =
    {
      lib,
      muslCraneLib,
      craneSourceArgs,
      ...
    }:
    let
      staticBootvineFor =
        cargoFeature:
        muslCraneLib.buildPackage {
          inherit (craneSourceArgs) src strictDeps version;
          pname = "bootvine-static-${cargoFeature}";
          CARGO_BUILD_TARGET = "x86_64-unknown-linux-musl";
          CARGO_BUILD_RUSTFLAGS = "-C target-feature=+crt-static";
          cargoExtraArgs = "-p bootvine --no-default-features --features ${cargoFeature}";
          doCheck = false;
          meta.mainProgram = "bootvine";
        };
    in
    {
      packages = lib.genAttrs' [ "systemd" "dracut" "openrc" ] (
        cargoFeature:
        lib.nameValuePair "bootvine-static-${cargoFeature}" (
          staticBootvineFor cargoFeature
        )
      );
    };
}
