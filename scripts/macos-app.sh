#!/bin/bash
# Build target/Eyeline.app, ready to copy to /Applications. As an app of its own, macOS grants
# permissions to Eyeline itself (Screen Recording, System & App Protection Override), not to the
# terminal that launched it. Usage: [EYELINE_SIGN_IDENTITY="name"] scripts/macos-app.sh
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/plain-paths.sh
cargo build --release
# Made and signed beside the old one, and moved into its place at the end.
APP=target/new/Eyeline.app
rm -rf target/new
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/eyeline "$APP/Contents/MacOS/eyeline"

ICONS=target/Eyeline.iconset
rm -rf "$ICONS"
mkdir "$ICONS"
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    pixels=$((size * scale))
    [ $scale = 1 ] && name="icon_${size}x${size}" || name="icon_${size}x${size}@2x"
    sips -s format png -z $pixels $pixels scripts/icon.svg --out "$ICONS/$name.png" > /dev/null
  done
done
iconutil -c icns "$ICONS" -o "$APP/Contents/Resources/Eyeline.icns"
rm -r "$ICONS"

VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
# describe CONTENTS_DIR BUNDLE_ID NAME PROGRAM [MORE_KEYS]
describe() {
  cat > "$1/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$2</string>
  <key>CFBundleName</key><string>$3</string>
  <key>CFBundleDisplayName</key><string>$3</string>
  <key>CFBundleExecutable</key><string>$4</string>
  <key>CFBundleIconFile</key><string>Eyeline</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>LSUIElement</key><true/>
  ${5:-}
</dict></plist>
PLIST
}
# Ad-hoc signatures change on every build, and macOS then forgets the permissions.
# Sign with a stable identity (EYELINE_SIGN_IDENTITY, e.g. a self-signed code-signing
# certificate) so the grants survive rebuilds.
sign() { codesign --force --sign "${EYELINE_SIGN_IDENTITY:--}" --identifier "$1" "$2"; }

# macOS asks for the microphone in the name of the outer app, also when it is the bar inside that listens. Without the
# reason in both, it ends the bar at once.
LISTENS="<key>NSMicrophoneUsageDescription</key><string>Eyeline listens to you while its microphone is on. Your voice is turned into text on this Mac.</string>
  <key>NSSpeechRecognitionUsageDescription</key><string>Eyeline turns your voice into text on this Mac.</string>
  <key>NSCameraUsageDescription</key><string>Eyeline finds out where you look, so that you can click with your eyes. The pictures stay on this Mac and are not kept.</string>"

describe "$APP/Contents" dev.eyeline.engine Eyeline eyeline \
  "<key>NSScreenCaptureUsageDescription</key><string>Eyeline shows your screen to the AI assistant you connect.</string>
  $LISTENS"

# The floating bar, an app inside the app. It needs Swift 6.2 and runs on macOS 26 and later.
if swift build --package-path bar -c release --product EyelineBar; then
  BAR="$APP/Contents/Helpers/Eyeline Bar.app"
  mkdir -p "$BAR/Contents/MacOS" "$BAR/Contents/Resources"
  cp "$(swift build --package-path bar -c release --show-bin-path)/EyelineBar" "$BAR/Contents/MacOS/eyeline-bar"
  # The table for debuggers holds the folders of whoever builds it.
  strip -S "$BAR/Contents/MacOS/eyeline-bar"
  cp "$APP/Contents/Resources/Eyeline.icns" "$BAR/Contents/Resources/"
  describe "$BAR/Contents" dev.eyeline.bar "Eyeline Bar" eyeline-bar \
    "<key>LSMinimumSystemVersion</key><string>26.0</string>
  $LISTENS"
  # The natural voice is a program of its own beside the bar. Its model comes from scripts/voice.sh.
  if cargo build --release --manifest-path voice/Cargo.toml; then
    cp voice/target/release/eyeline-voice "$BAR/Contents/MacOS/"
    sign dev.eyeline.voice "$BAR/Contents/MacOS/eyeline-voice"
  else
    echo "the natural voice was left out: it could not be built" >&2
  fi
  # Every AI but Claude and Codex is used through this program, and it knows which ones are on this Mac.
  if cargo build --release --manifest-path app/Cargo.toml --target-dir app/target -p eye-mind; then
    cp app/target/release/eyeline-mind "$BAR/Contents/MacOS/"
    sign dev.eyeline.mind "$BAR/Contents/MacOS/eyeline-mind"
  else
    echo "all AIs but Claude and Codex were left out: eyeline-mind could not be built" >&2
  fi
  sign dev.eyeline.bar "$BAR"
else
  echo "the floating bar was left out: it could not be built" >&2
fi
sign dev.eyeline.engine "$APP"
scripts/swap.sh "$APP" target/Eyeline.app
echo "built target/Eyeline.app"
