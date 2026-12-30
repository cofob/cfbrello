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
  preBuild = "mkdir -p web && cp -r ${web} web/dist";
  # The CI runs the tests.
  doCheck = false;

  meta = {
    description = "Kanban board for one person, with an MCP server";
    homepage = "https://github.com/cofob/cfbrello";
    mainProgram = "cfbrello";
  };
}
