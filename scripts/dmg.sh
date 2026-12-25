#!/bin/bash
# Make dist-app/Eyeline.dmg from target/Eyeline.app, which scripts/macos-app.sh has built. In it are the app and a link to the
# folder Applications, to drag the app there. Usage: [EYELINE_SIGN_IDENTITY="name"] scripts/dmg.sh [--without-models]
#
# The models of the ear and of the voice go into the app, because nobody else's Mac has them. They come from this user's
# ~/Library/Application Support/Eyeline, where scripts/ear.sh and scripts/voice.sh have put them. Without them the dmg is
# small, and the eye listens and speaks with what macOS has.
#
# The app is not notarized, which needs a paid account with Apple. So macOS refuses it the first time, and one has to press
# "Open Anyway" in System Settings, Privacy & Security.
set -euo pipefail
cd "$(dirname "$0")/.."
MODELS=yes
case "${1:-}" in
  "") ;;
  --without-models) MODELS=no ;;
  *) echo "usage: scripts/dmg.sh [--without-models]" >&2; exit 2 ;;
esac
APP=target/Eyeline.app
[ -d "$APP/Contents/Helpers/Eyeline Bar.app" ] || { echo "there is no $APP with the eye in it: run scripts/macos-app.sh first" >&2; exit 1; }

# Whatever happens, neither the app in target/ nor an older dmg is touched before the new one is complete.
NEW=target/new-dmg
rm -rf "$NEW"
trap 'rm -rf "$NEW"' EXIT
mkdir -p "$NEW/Eyeline" dist-app
cp -R "$APP" "$NEW/Eyeline/Eyeline.app"
APP="$NEW/Eyeline/Eyeline.app"
BAR="$APP/Contents/Helpers/Eyeline Bar.app"

if [ $MODELS = yes ]; then
  FROM="$HOME/Library/Application Support/Eyeline"
  # The files that Models.swift looks for.
  for file in ear/parakeet_vocab.json voice/phonon/model.q8.gguf who/README.md; do
    [ -r "$FROM/$file" ] || { echo "$FROM/$file is missing: run scripts/ear.sh, scripts/voice.sh and scripts/voice-check.py first" >&2; exit 1; }
  done
  mkdir "$BAR/Contents/Resources/voice"
  cp -R "$FROM/ear" "$BAR/Contents/Resources/ear"
  cp -R "$FROM/who" "$BAR/Contents/Resources/who"
  cp -R "$FROM/voice/phonon" "$BAR/Contents/Resources/voice/phonon"
  { cat packaging/mac/LICENSES.txt; python3 -I packaging/licenses.py mac; } > "$BAR/Contents/Resources/LICENSES.txt"
  # What is in the app is sealed by its signature, so both are signed again as scripts/macos-app.sh does it.
  codesign --force --sign "${EYELINE_SIGN_IDENTITY:--}" --identifier dev.eyeline.bar "$BAR"
  codesign --force --sign "${EYELINE_SIGN_IDENTITY:--}" --identifier dev.eyeline.engine "$APP"
fi
codesign --verify --deep --strict "$APP"

ln -s /Applications "$NEW/Eyeline/Applications"
hdiutil create -quiet -volname Eyeline -srcfolder "$NEW/Eyeline" -format ULFO "$NEW/Eyeline.dmg"
mv "$NEW/Eyeline.dmg" dist-app/Eyeline.dmg
echo "made dist-app/Eyeline.dmg ($(du -h dist-app/Eyeline.dmg | cut -f1 | tr -d ' '))"
