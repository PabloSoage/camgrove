#!/usr/bin/env bash
# Opens target/Camgrove.app with simulated cameras, and leaves pictures of the screen in $1.
set -euo pipefail
cd "$(dirname "$0")/.."
out="${1:-target/check}"
mkdir -p "$out"
folder="$(mktemp -d)"
me="$PWD/target/Camgrove.app/Contents/MacOS"
"$me/camgrove" demo --port 9310 ${DEMO:-} >"$out/demo.txt" 2>&1 &
demo=$!
trap 'kill "$demo" "${app:-$demo}" 2>/dev/null || true; rm -rf "$folder"' EXIT
sleep 2
CAMGROVE_CONFIG="$folder/home" CAMGROVE_PASSWORD=secret "$me/camgrove" add 127.0.0.1 --port 9310
CAMGROVE_CONFIG="$folder/home" CAMGROVE_PASSWORD=secret "$me/camgrove" add 127.0.0.1 --port 9311
CAMGROVE_FOLDER="$folder" CAMGROVE_LOG=debug "$me/camgrove-desktop" >"$out/app.log" 2>&1 &
app=$!
sleep 12
screencapture -x "$out/macos.png"
kill -0 "$app" || { echo "it did not stay open" >&2; tail -40 "$out/app.log"; exit 1; }
ps -o %cpu=,rss= -p "$app"
grep -iE "warn|error" "$out/app.log" || true
