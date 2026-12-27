#!/usr/bin/env bash
# Makes the .ipa for phones, without signing, in $1. Needs ios/build.sh device and XcodeGen.
set -euo pipefail
to="$1"
cd "$(dirname "$0")"
xcodegen generate
rm -rf build/ipa
xcodebuild -project Camgrove.xcodeproj -target Camgrove -configuration Release -sdk iphoneos SYMROOT="$PWD/build/ipa" \
  CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO CODE_SIGN_IDENTITY="" build | tail -3
mkdir -p build/ipa/Payload
cp -R build/ipa/Release-iphoneos/Camgrove.app build/ipa/Payload/
(cd build/ipa && zip -qr "$to" Payload)
ls -l "$to"
