#!/bin/bash
# Puts everything that belongs to Eyeline beside its programs into FOLDER: the models, the library that runs them, and one file
# with the makers and licences of all of it. scripts/windows.sh and scripts/linux.sh use it.
#   packaging/gather.sh FOLDER RUNTIME TARGET     RUNTIME is a folder in models/runtime, TARGET a target of Rust
set -euo pipefail
FOLDER=$1 RUNTIME=$2 TARGET=$3
cd "$(dirname "$0")/.."
. packaging/only.sh
VOICE="${EYELINE_VOICE:-$HOME/Library/Application Support/Eyeline/voice/phonon}"
EARS="${EYELINE_EARS:-models/ears-new}"
WHO="${EYELINE_WHO:-models/who}"
FACE="${EYELINE_FACE:-models/face}"
# A copy that takes no room, where the disk can do that.
copy() { cp -Rc "$1" "$2" 2>/dev/null || cp -R "$1" "$2"; }

for needed in "$EARS/vocab.txt" "$VOICE/model.q8.gguf" "$WHO/round.ort" "$FACE/marks.onnx" "models/runtime/$RUNTIME" models/runtime/LICENSE; do
  [ -e "$needed" ] || { echo "$needed is missing, see packaging/README.md" >&2; exit 1; }
done
# WeSpeaker's own network works too, but knows people less well. Only round-voice.py gives this name.
grep -aq round_last "$WHO/round.ort" || { echo "$WHO/round.ort has not been through app/sound/round-voice.py, see packaging/README.md" >&2; exit 1; }
SOUND="$FOLDER/sound"
mkdir -p "$SOUND"
copy "$EARS" "$SOUND/ears"
copy "$VOICE" "$SOUND/voice"
cp packaging/voice/README.md "$SOUND/voice/"
copy "$WHO" "$SOUND/who"
copy "$FACE" "$SOUND/face"
for file in models/runtime/"$RUNTIME"/*onnxruntime*; do cp "$file" "$SOUND/"; done
known='(ears|voice|who|face)/(README\.md|LICENSE)|ears/(vocab\.txt|(encoder-model|decoder_joint-model)\.int8\.(ort|onnx))'
known+="|voice/(config\.json|tokenizer\.json|model\.q8\.gguf|$VOICES)|who/round\.ort|face/(find|marks)\.onnx"
known+='|(lib)?onnxruntime(_providers_shared)?\.(dll|so(\.[0-9.]+)?)'
only "$SOUND" "$known"
python3 -I packaging/licenses.py "$SOUND" "$TARGET" > "$FOLDER/LICENSES.txt"
