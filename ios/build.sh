#!/usr/bin/env bash
# What Xcode needs that is not Swift: the core as a library, and the texts.
#   ios/build.sh sim|device [arguments for cargo]
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:?sim or device}" in
  sim) target=aarch64-apple-ios-sim ;;
  device) target=aarch64-apple-ios ;;
  *) echo "sim or device" >&2; exit 1 ;;
esac
export IPHONEOS_DEPLOYMENT_TARGET=16.0
cargo build -p camgrove-ios --lib --release --target "$target" "${@:2}"
mkdir -p ios/build/lib
cp "target/$target/release/libcamgrove_ios.a" ios/build/lib/
python3 ios/texts.py
