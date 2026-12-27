#!/usr/bin/env bash
# Makes target/Camgrove.app from what scripts/build-desktop.sh and cargo built. Without the paid account of
# Apple it is signed only for the computer to accept it: the first time it is opened with Control and a click.
set -euo pipefail
cd "$(dirname "$0")/.."

version="$(sed -nE '/^\[workspace.package\]/,/^\[/s/^version = "(.*)"/\1/p' Cargo.toml)"
app=target/Camgrove.app
rm -rf "$app" target/camgrove.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" target/camgrove.iconset
cp target/release/camgrove-desktop target/release/camgrove "$app/Contents/MacOS/"
cp LICENSE THIRD_PARTY.md "$app/Contents/Resources/"
for size in 16 32 128 256 512; do
  sips -z $size $size assets/logo/camgrove-1024.png --out "target/camgrove.iconset/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) assets/logo/camgrove-1024.png --out "target/camgrove.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns target/camgrove.iconset -o "$app/Contents/Resources/camgrove.icns"
cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Camgrove</string>
  <key>CFBundleDisplayName</key><string>Camgrove</string>
  <key>CFBundleIdentifier</key><string>io.github.pablosoage.camgrove</string>
  <key>CFBundleExecutable</key><string>camgrove-desktop</string>
  <key>CFBundleIconFile</key><string>camgrove</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>CFBundleDevelopmentRegion</key><string>en</string>
  <key>CFBundleLocalizations</key><array><string>en</string><string>es</string></array>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSMicrophoneUsageDescription</key><string>To talk through a camera when you press the button.</string>
  <key>NSLocalNetworkUsageDescription</key><string>To reach your cameras, which are in this network.</string>
</dict>
</plist>
PLIST
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
echo "$app"
