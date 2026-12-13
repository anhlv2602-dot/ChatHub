#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="ChatHub"
APP_BUNDLE="$ROOT_DIR/dist/${APP_NAME}.app"
CONTENTS_DIR="$APP_BUNDLE/Contents"
MACOS_DIR="$CONTENTS_DIR/MacOS"
RESOURCES_DIR="$CONTENTS_DIR/Resources"

cd "$ROOT_DIR"

APP_VERSION="$(awk -F'"' '/^version[[:space:]]*=/{print $2; exit}' "$ROOT_DIR/Cargo.toml")"
APP_VERSION="${APP_VERSION:-1.0.0}"
CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"

cargo build --release

rm -rf "$APP_BUNDLE"
mkdir -p "$MACOS_DIR" "$RESOURCES_DIR"

cp "$ROOT_DIR/target/release/${APP_NAME}" "$MACOS_DIR/${APP_NAME}"
cp "$ROOT_DIR/assets/icon.icns" "$RESOURCES_DIR/icon.icns"

cat > "$CONTENTS_DIR/Info.plist" << PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>vi</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>${APP_NAME}</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>local.chathub.mac.rust</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${APP_VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${APP_VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSCameraUsageDescription</key>
  <string>ChatHub cần quyền truy cập camera cho cuộc gọi video trên Messenger và Zalo.</string>
  <key>NSMicrophoneUsageDescription</key>
  <string>ChatHub cần quyền truy cập micro cho cuộc gọi thoại và ghi âm trên Messenger và Zalo.</string>
  <key>NSDownloadsFolderUsageDescription</key>
  <string>ChatHub cần quyền lưu tệp đính kèm từ Messenger và Zalo trực tiếp vào thư mục Downloads.</string>
</dict>
</plist>
PLIST

if command -v codesign >/dev/null 2>&1; then
  if [ "$CODESIGN_IDENTITY" = "-" ]; then
    codesign --force --deep --sign "-" "$APP_BUNDLE" || true
  else
    codesign --force --deep --sign "$CODESIGN_IDENTITY" "$APP_BUNDLE"
  fi
fi

echo "Built $APP_BUNDLE (v${APP_VERSION}, sign=${CODESIGN_IDENTITY})"
du -sh "$APP_BUNDLE"
