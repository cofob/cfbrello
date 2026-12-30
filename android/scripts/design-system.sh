#!/usr/bin/env bash
# Fetches the Android kit of cofob/design-system at a fixed commit into android/build/design-system, where Gradle builds
# it (see settings.gradle.kts). Another Git repository can be the source: android/scripts/design-system.sh /path/to/clone
set -euo pipefail
commit=6fdf11a09b6ad183ec393d8e8559bc4c4798af01
source=${1:-https://github.com/cofob/design-system.git}
cd "$(dirname "$0")/.."
dir=$PWD/build/design-system
if [ "$(git --git-dir="$dir/.git" rev-parse -q --verify HEAD 2> /dev/null)" = "$commit" ]; then exit; fi
mkdir -p "$dir"
git -c init.defaultBranch=main init -q "$dir"
# Never the repository of cfbrello around it.
export GIT_DIR=$dir/.git GIT_WORK_TREE=$dir
git sparse-checkout set packages/design-system-android
# Git gets the files of a partial clone later, from the remote.
git remote remove origin 2> /dev/null || true
git remote add origin "$source"
git fetch -q --depth 1 --filter=blob:none origin "$commit"
git -c advice.detachedHead=false checkout -q --force "$commit"
