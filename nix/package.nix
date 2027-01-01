{ lib, rustPlatform, buildNpmPackage, importNpmLock }:

let
  inherit (lib) fileset;
  version = (lib.importTOML ../Cargo.toml).package.version;

  web = buildNpmPackage {
    pname = "cfbrello-web";
    inherit version;
    src = ../web;
    npmDeps = importNpmLock { npmRoot = ../web; };
    npmConfigHook = importNpmLock.npmConfigHook;
    installPhase = "cp -r dist $out";
  };
in
rustPlatform.buildRustPackage {
  pname = "cfbrello";
  inherit version;
  src = fileset.toSource {
    root = ../.;
    fileset = fileset.unions [ ../Cargo.toml ../Cargo.lock ../build.rs ../src ../migrations ../cloudflare/Cargo.toml ../cloudflare/src ];
  };
  cargoLock.lockFile = ../Cargo.lock;
  # The hook for Cargo asks for the SQLite of nixpkgs. All other builds have the bundled one.
  preBuild = ''
    export LIBSQLITE3_SYS_USE_PKG_CONFIG=0
    mkdir -p web && cp -r ${web} web/dist
  '';
  # The CI runs the tests.
  doCheck = false;

  meta = {
    description = "Kanban board for you and your teams, with an MCP server";
    homepage = "https://github.com/cofob/cfbrello";
    mainProgram = "cfbrello";
  };
}
