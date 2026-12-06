#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
app="${1:-$PWD/Product Library.app}"
mkdir -p "$app/Contents/MacOS"
cp Info.plist "$app/Contents/Info.plist"
swiftc -disable-sandbox -module-cache-path "${TMPDIR:-/tmp}/product-library-swift-cache" -O -target "$(uname -m)-apple-macos14.0" -parse-as-library Library.swift TextIndex.swift GrillReview.swift Handoff.swift App.swift -o "$app/Contents/MacOS/ProductLibrary"
codesign --force --sign - "$app"
