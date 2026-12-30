#!/bin/sh
# Builds the frontend and the Worker. Wrangler runs it before `dev` and `deploy`.
set -eu
cd "$(dirname "$0")"

(cd ../web && npm ci --silent && npm run --silent build)
cargo install --quiet --root ../target/tools "worker-build@^0.10"
# wasm-bindgen needs a section that `strip` removes.
export CARGO_PROFILE_RELEASE_STRIP=false CARGO_TARGET_DIR="$PWD/../target/worker"
../target/tools/bin/worker-build --release
