#!/bin/bash
# Give Eyeline its natural voice, for this user of this Mac: put the files of Phonon where the bar looks for them.
# Usage: scripts/voice.sh MODEL VOICES. It downloads nothing. Both come from huggingface.co and are under Apache 2.0:
#   MODEL   the folder of gradium/phonon-31m-en: config.json, tokenizer.json, model.q8.gguf, LICENSE
#   VOICES  the folder of gradium/phonon-voices: voices.jsonl and voices/
# The program that speaks is voice/ in this repository. scripts/macos-app.sh puts it into the app, beside the bar.
# Without them the bar speaks with the voice of macOS.
set -euo pipefail
MODEL=$(cd "${1:?give the folder of the model}" && pwd)
VOICES=$(cd "${2:?give the folder of the voices}" && pwd)
cd "$(dirname "$0")/.."
TO="$HOME/Library/Application Support/Eyeline/voice"
# The same names as in NaturalVoice.swift.
SPEAKERS="Easton Miles Trevor Micah Russell Harper Hadley Marlowe Zoey Everly"

mkdir -p "$TO"
NEW=$(mktemp -d "$TO/new.XXXXXX")
trap 'rm -rf "$NEW"' EXIT
for file in config.json tokenizer.json model.q8.gguf LICENSE; do cp "$MODEL/$file" "$NEW/"; done
mkdir "$NEW/voices"
for speaker in $SPEAKERS; do
  file=$(sed -n "s/^{\"filename\": \"\([^\"]*\)\", \"name\": \"$speaker\",.*/\1/p" "$VOICES/voices.jsonl" | head -1)
  [ -n "$file" ] || { echo "$speaker is not in $VOICES/voices.jsonl" >&2; exit 1; }
  cp -L "$VOICES/$file" "$NEW/voices/$(echo "$speaker" | tr '[:upper:]' '[:lower:]').safetensors"
done

cargo build --release --manifest-path voice/Cargo.toml
voice/target/release/eyeline-voice --file "$NEW/ready.wav" "$NEW" easton "Your voice is ready."
rm "$NEW/ready.wav"
# A voice that is being used stays whole until the new one is complete.
rm -rf "$TO/phonon"
mv "$NEW" "$TO/phonon"
chmod 755 "$TO/phonon"
echo "the voice is in $TO/phonon ($(du -sh "$TO/phonon" | cut -f1 | tr -d ' '))"
