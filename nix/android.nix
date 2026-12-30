# The tools for the Android app. To use them, you accept the license of the Android SDK.
{ nixpkgs, system, emulator ? false }:

let
  pkgs = import nixpkgs {
    inherit system;
    config = { allowUnfree = true; android_sdk.accept_license = true; };
  };
  sdk = (pkgs.androidenv.composeAndroidPackages {
    # Android 37.1 has no images with 4 KB pages, which are quicker.
    platformVersions = [ "37.1" ] ++ pkgs.lib.optional emulator "37.0";
    buildToolsVersions = [ "36.0.0" "37.0.0" ];
    includeEmulator = emulator;
    includeSystemImages = emulator;
    systemImageTypes = [ "google_apis" ];
    abiVersions = [ (if pkgs.stdenv.hostPlatform.isAarch64 then "arm64-v8a" else "x86_64") ];
  }).androidsdk;
in
pkgs.mkShell {
  packages = [ pkgs.jdk21 sdk ];
  JAVA_HOME = pkgs.jdk21.home;
  ANDROID_HOME = "${sdk}/libexec/android-sdk";
}
