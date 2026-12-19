#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_PATH="/Applications/Archer T3U Manager.app"

cd "$ROOT_DIR"

echo "==> Building Rust backend (release)..."
cargo build --release

echo "==> Building native macOS AppKit/WebKit shell..."
swiftc -O src/mac_shell.swift -framework Cocoa -framework WebKit -o target/release/archer-t3u-shell

echo "==> Packaging $APP_PATH..."
pkill -f "Archer T3U Manager" 2>/dev/null || true
pkill -f "archer-t3u-server" 2>/dev/null || true
sleep 0.3

rm -rf "$APP_PATH"
mkdir -p "$APP_PATH/Contents/MacOS" "$APP_PATH/Contents/Resources"
cp target/release/archer-t3u-manager "$APP_PATH/Contents/MacOS/archer-t3u-server"
cp target/release/archer-t3u-shell "$APP_PATH/Contents/MacOS/archer-t3u-manager"
cp assets/AppIcon.icns "$APP_PATH/Contents/Resources/AppIcon.icns"

cat > "$APP_PATH/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>Archer T3U Manager</string>
  <key>CFBundleExecutable</key>
  <string>archer-t3u-manager</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>io.github.archer-t3u-manager</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>Archer T3U Manager</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>1.0.0</string>
  <key>CFBundleVersion</key>
  <string>1</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSAppTransportSecurity</key>
  <dict>
    <key>NSAllowsLocalNetworking</key>
    <true/>
  </dict>
</dict>
</plist>
PLIST

echo "==> Ad-hoc code signing..."
codesign --force --deep --sign - "$APP_PATH"
touch "$APP_PATH"

echo "==> Done! Launch with: open \"$APP_PATH\""
