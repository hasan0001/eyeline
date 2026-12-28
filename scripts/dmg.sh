#!/bin/bash
# Make dist-app/Eyeline.dmg from target/Eyeline.app, which scripts/macos-app.sh has built. In it are the app and a link to the
# folder Applications, to drag the app there. Usage: [EYELINE_SIGN_IDENTITY="name"] scripts/dmg.sh [--without-models]
#
# Everybody who gets the dmg can read the name of the certificate that it is signed with. Without EYELINE_SIGN_IDENTITY it has none,
# also when the app in target/ has one.
#
# The models of the ear and of the voice go into the app, because nobody else's Mac has them. They come from this user's
# ~/Library/Application Support/Eyeline, where scripts/ear.sh and scripts/voice.sh have put them. Without them the dmg is
# small, and the eye listens and speaks with what macOS has.
#
# The app is not notarized, which needs a paid account with Apple. So macOS refuses it the first time, and one has to press
# "Open Anyway" in System Settings, Privacy & Security.
set -euo pipefail
cd "$(dirname "$0")/.."
. packaging/only.sh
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
# -X: without the marks that macOS puts on files, such as the page that one was loaded from.
cp -RX "$APP" "$NEW/Eyeline/Eyeline.app"
APP="$NEW/Eyeline/Eyeline.app"
BAR="$APP/Contents/Helpers/Eyeline Bar.app"

if [ $MODELS = yes ]; then
  FROM="$HOME/Library/Application Support/Eyeline"
  # The files that Models.swift looks for.
  for file in ear/parakeet_vocab.json voice/phonon/model.q8.gguf who/README.md; do
    [ -r "$FROM/$file" ] || { echo "$FROM/$file is missing: run scripts/ear.sh, scripts/voice.sh and scripts/voice-check.py first" >&2; exit 1; }
  done
  mkdir "$BAR/Contents/Resources/voice"
  cp -RX "$FROM/ear" "$BAR/Contents/Resources/ear"
  cp -RX "$FROM/who" "$BAR/Contents/Resources/who"
  cp -RX "$FROM/voice/phonon" "$BAR/Contents/Resources/voice/phonon"
  { cat packaging/mac/LICENSES.txt; python3 -I packaging/licenses.py mac; } > "$BAR/Contents/Resources/LICENSES.txt"
fi

# What scripts/macos-app.sh, ear.sh, voice.sh and voice-check.py make, and nothing else.
inner='Contents/Helpers/Eyeline Bar\.app/Contents'
known="(Contents|$inner)/(Info\.plist|Resources/Eyeline\.icns|_CodeSignature/CodeResources)|Contents/MacOS/eyeline"
known+="|$inner/MacOS/eyeline-(bar|voice|mind)|$inner/Resources/(LICENSES\.txt|ear/(README\.md|parakeet_vocab\.json)|who/(README\.md|last\.bin)"
known+="|voice/phonon/(LICENSE|config\.json|model\.q8\.gguf|tokenizer\.json|$VOICES)"
known+='|(ear/(Preprocessor|Encoder|Decoder|JointDecisionv3)|who/voice)\.mlmodelc/((analytics|model|neural_network_optionals|weights)/)?'
known+='(metadata\.json|model\.mil|weight\.bin|coremldata\.bin|model\.espresso\.(net|shape|weights)))'
only "$APP" "$known"

# All is signed again as scripts/macos-app.sh does it, from the inside out: what is in the app is sealed by its signature, and the
# programs from target/ can carry a certificate.
sign() { codesign --force --sign "${EYELINE_SIGN_IDENTITY:--}" --identifier "$1" "$2"; }
for program in voice mind; do
  [ ! -e "$BAR/Contents/MacOS/eyeline-$program" ] || sign "dev.eyeline.$program" "$BAR/Contents/MacOS/eyeline-$program"
done
sign dev.eyeline.bar "$BAR"
sign dev.eyeline.engine "$APP"
codesign --verify --deep --strict "$APP"
# A line for each program with the names in its certificate, and an empty one when it has none. All have to be the same.
signers=$(find "$APP" -type f -perm +111 -print0 | while IFS= read -r -d '' program; do
  codesign -dvv "$program" 2>&1 | sed -n 's/^Authority=//p' | tr '\n' ' '
  echo
done | sort -u)
if [ -z "${EYELINE_SIGN_IDENTITY:-}" ] && [ -n "$signers" ]; then
  echo "a program in the app is still signed with a certificate, and everybody could read its name" >&2; exit 1
elif [ "$(printf '%s\n' "$signers" | wc -l)" -ne 1 ]; then
  echo "not all programs in the app are signed with the same certificate" >&2; exit 1
fi

ln -s /Applications "$NEW/Eyeline/Applications"
hdiutil create -quiet -volname Eyeline -srcfolder "$NEW/Eyeline" -format ULFO "$NEW/Eyeline.dmg"
mv "$NEW/Eyeline.dmg" dist-app/Eyeline.dmg
echo "made dist-app/Eyeline.dmg ($(du -h dist-app/Eyeline.dmg | cut -f1 | tr -d ' '))"
