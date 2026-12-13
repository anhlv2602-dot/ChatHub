#!/bin/bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
export JAVA_HOME="$HOME/Library/Android/sdk/jdk-17/Home"
export ANDROID_HOME="$HOME/Library/Android/sdk"
export ADB="$ANDROID_HOME/platform-tools/adb"
export PATH="/opt/homebrew/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$PATH"

cd "$ROOT_DIR"

echo "==> Building ChatHub Android debug APK..."
./gradlew assembleDebug

SERIAL="$("$ADB" devices | awk '$2=="device"{print $1; exit}')"
if [[ -z "$SERIAL" ]]; then
  echo "ERROR: Không thấy thiết bị Android nào đang kết nối qua ADB." >&2
  exit 1
fi

echo "==> Installing APK onto $SERIAL..."
"$ADB" -s "$SERIAL" install -r app/build/outputs/apk/debug/app-debug.apk

echo "==> Launching ChatHub..."
"$ADB" -s "$SERIAL" shell am start -n vn.chathub.android.debug/vn.chathub.android.MainActivity

if pgrep -f "(^|/)scrcpy .*--serial $SERIAL( |$)" >/dev/null 2>&1; then
  osascript -e 'tell application "System Events" to set frontmost of first process whose name is "scrcpy" to true' >/dev/null 2>&1 || true
else
  MODEL="$("$ADB" -s "$SERIAL" shell getprop ro.product.model 2>/dev/null | tr -d '\r\n')"
  TITLE="${MODEL:-Android} ($SERIAL)"
  nohup /opt/homebrew/bin/scrcpy --serial "$SERIAL" --window-title "$TITLE" --stay-awake </dev/null >/dev/null 2>&1 &
fi
