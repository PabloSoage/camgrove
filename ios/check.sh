#!/usr/bin/env bash
# Builds the app for a simulator and uses it there with simulated cameras. Leaves pictures and the log in $1.
# Needs ios/build.sh sim, XcodeGen, and `camgrove` in target/debug.
set -euo pipefail
cd "$(dirname "$0")"
out="$(mkdir -p "${1:-build/check}" && cd "${1:-build/check}" && pwd)"

device="$(xcrun simctl list devices available | sed -nE 's/^ +iPhone[^(]*\(([0-9A-F-]+)\) .*/\1/p' | head -1)"
[ -n "$device" ] || { echo "no simulator of an iPhone here" >&2; exit 1; }
where=(-project Camgrove.xcodeproj -scheme Camgrove -destination "platform=iOS Simulator,id=$device" -derivedDataPath build/test ARCHS=arm64)
xcodegen generate
xcodebuild build-for-testing "${where[@]}" -configuration Debug >"$out/build.log" 2>&1 || { grep -E "error:|failed" "$out/build.log" | sort -u | head -60; exit 1; }

xcrun simctl boot "$device" || true
xcrun simctl bootstatus "$device" -b
xcrun simctl addmedia "$device" UITests/qr.png
# The first time that a new simulator opens an app can take more than the minute that Xcode waits for it.
xcrun simctl install "$device" build/test/Build/Products/Debug-iphonesimulator/Camgrove.app
xcrun simctl launch "$device" io.github.pablosoage.camgrove
sleep 15
xcrun simctl terminate "$device" io.github.pablosoage.camgrove || true
# The simulator is in the same network as the Mac.
../target/debug/camgrove demo --port 9310 --alert-every 10 ${DEMO:-} >"$out/demo.txt" 2>&1 &
demo=$!
trap 'kill "$demo" 2>/dev/null || true; xcrun simctl shutdown "$device" || true' EXIT
TEST_RUNNER_CHECK_DIR="$out" xcodebuild test-without-building "${where[@]}" >"$out/test.log" 2>&1 || { tail -60 "$out/test.log"; exit 1; }
grep -E "Test Case|Executed" "$out/test.log"
