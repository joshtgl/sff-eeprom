{
  lib,
  rustPlatform,
}:

let
  manifest = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = manifest.package.name;
  inherit (manifest.package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../README.md
      ../clippy.toml
      ../src
      ../testdata
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  # A library: build every target and test with every feature (doctests included).
  cargoBuildFlags = [
    "--all-targets"
    "--all-features"
  ];
  cargoTestFlags = [ "--all-features" ];

  # The library has no binaries to install; ship its documentation instead.
  postInstall = ''
    RUSTDOCFLAGS="-D warnings" cargo doc --offline --frozen --no-deps --all-features
    mkdir -p $out/share/doc
    cp -r target/doc $out/share/doc/${manifest.package.name}
  '';

  meta = {
    inherit (manifest.package) description;
    license = with lib.licenses; [
      mit
      asl20
    ];
    platforms = lib.platforms.all;
  };
}
