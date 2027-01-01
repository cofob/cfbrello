{
  description = "cfbrello: kanban board for you and your teams";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, rust-overlay, ... }:
    let
      systems = [ "aarch64-darwin" "x86_64-darwin" "aarch64-linux" "x86_64-linux" ];
      eachSystem = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      }));
    in
    {
      packages = eachSystem (pkgs: { default = pkgs.callPackage ./nix/package.nix { }; });

      nixosModules.default = import ./nix/module.nix self;

      checks = eachSystem (pkgs:
        { package = self.packages.${pkgs.stdenv.hostPlatform.system}.default; }
        // nixpkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          module = pkgs.testers.runNixOSTest (import ./nix/test.nix self);
        });

      devShells = eachSystem (pkgs: {
        android = import ./nix/android.nix { inherit nixpkgs; inherit (pkgs.stdenv.hostPlatform) system; };
        # Also has an emulator, which is a large download.
        android-emulator = import ./nix/android.nix {
          inherit nixpkgs;
          inherit (pkgs.stdenv.hostPlatform) system;
          emulator = true;
        };
        default = pkgs.mkShell {
          packages = [
            (pkgs.rust-bin.stable.latest.default.override {
              targets = [ "x86_64-unknown-linux-musl" "aarch64-unknown-linux-musl" "wasm32-unknown-unknown" ];
            })
            pkgs.cargo-zigbuild
            pkgs.zig
            pkgs.nodejs
          ];
        };
      });
    };
}
