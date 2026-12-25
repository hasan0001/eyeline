#!/bin/bash
# Give Eyeline its good ear, for this user of this Mac: put the files of Parakeet Ultra where the bar looks for them.
# Usage: scripts/ear.sh FOLDER, the folder of huggingface.co/FluidInference/parakeet-ultra-coreml (CC BY 4.0, 600 MB).
# It downloads nothing. The first time, macOS takes a minute or two to prepare the model for the neural chip.
# Without it the bar listens with the speech recognition of macOS.
set -euo pipefail
FROM=$(cd "${1:?give the folder with the files of Parakeet Ultra}" && pwd)
TO="$HOME/Library/Application Support/Eyeline"
FILES="Preprocessor.mlmodelc Encoder.mlmodelc Decoder.mlmodelc JointDecisionv3.mlmodelc parakeet_vocab.json README.md"

for file in $FILES; do
  [ -r "$FROM/$file" ] || { echo "$FROM/$file is missing" >&2; exit 1; }
done
mkdir -p "$TO"
NEW=$(mktemp -d "$TO/new.XXXXXX")
trap 'rm -rf "$NEW"' EXIT
# README.md says who made the model, as its licence asks.
for file in $FILES; do cp -R "$FROM/$file" "$NEW/"; done
chmod 755 "$NEW"
# An ear that is being used stays whole until the new one is complete.
rm -rf "$TO/ear"
mv "$NEW" "$TO/ear"
echo "the ear is in $TO/ear ($(du -sh "$TO/ear" | cut -f1 | tr -d ' '))"
