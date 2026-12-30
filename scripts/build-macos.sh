#!/bin/bash
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"
export TMPDIR="$ROOT/.build/tmp"
export CARGO_TARGET_DIR="$ROOT/.build/rust"
export CARGO_HOME="${CARGO_HOME:-$ROOT/.build/cargo}"
mkdir -p "$TMPDIR" "$CARGO_TARGET_DIR" "$CARGO_HOME" "$ROOT/.build/products"
profile=debug
for arg in "$@"; do if [ "$arg" = "--release" ]; then profile=release; fi; done
cargo build --locked --features desktop --manifest-path desktop/src-tauri/Cargo.toml "$@"
APP="$ROOT/.build/products/Universal Models Adapter.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$CARGO_TARGET_DIR/$profile/universal-models-adapter" "$APP/Contents/MacOS/uma"
cp desktop/src-tauri/icons/icon.icns "$APP/Contents/Resources/icon.icns"
cp desktop/src-tauri/PrivacyInfo.xcprivacy "$APP/Contents/Resources/PrivacyInfo.xcprivacy"
cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.universalmodels.adapter</string>
<key>CFBundleName</key><string>Universal Models Adapter</string>
<key>CFBundleDisplayName</key><string>Universal Models Adapter</string>
<key>CFBundleExecutable</key><string>uma</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleIconFile</key><string>icon.icns</string>
<key>LSMinimumSystemVersion</key><string>12.0</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>Connect explicitly paired mobile devices to your local model library.</string>
</dict></plist>
PLIST
plutil -lint "$APP/Contents/Info.plist"
# Rebuilding replaces the executable inside a previously signed local bundle.
# Refresh its development signature so macOS can launch the updated app.
codesign --force --sign - "$APP"
printf 'Built local application: %s\n' "$APP"
