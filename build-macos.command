#!/bin/bash
set -euo pipefail

root="$(cd "$(dirname "$0")" && pwd -P)"
if [ "$(/usr/bin/uname -s)" != Darwin ]; then
    echo "Этот скрипт собирает приложение в macOS." >&2
    exit 1
fi
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v cargo >/dev/null || ! /usr/bin/xcode-select -p >/dev/null 2>&1; then
    echo "Для сборки нужны Rust и Xcode Command Line Tools. См. README.md." >&2
    exit 1
fi
archive="${1:-}"
if [[ -n "$archive" && "$archive" != /* ]]; then
    archive="$PWD/$archive"
fi
cd "$root/native"
export CARGO_TARGET_DIR="$PWD/target"
export MACOSX_DEPLOYMENT_TARGET=13.0
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-3}"
cargo build --release --locked --workspace
if [ -n "$archive" ]; then
    "$CARGO_TARGET_DIR/release/w22-pack" with-core "$archive"
else
    "$CARGO_TARGET_DIR/release/w22-pack" local
fi
if [ -z "${CI:-}${W22_NONINTERACTIVE:-}" ]; then
    open "$root/out"
fi
