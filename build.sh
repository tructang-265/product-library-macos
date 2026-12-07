#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
app="${1:-$PWD/Product Library.app}"
swift build -c release --product ProductLibrary
mkdir -p "$app/Contents/MacOS"
cp Info.plist "$app/Contents/Info.plist"
cp "$(swift build -c release --show-bin-path)/ProductLibrary" "$app/Contents/MacOS/ProductLibrary"
codesign --force --sign - "$app"
