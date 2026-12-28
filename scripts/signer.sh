#!/bin/bash
# Whether macOS keeps the permissions of the app OLD when NEW comes into its place, for these and for the bar inside them. It ties
# them to the certificate that OLD is signed with; without one they are lost at every build anyway. Usage: scripts/signer.sh OLD NEW
set -euo pipefail
old=$1 new=$2
for part in "" "/Contents/Helpers/Eyeline Bar.app"; do
  [[ -d "$old$part" && -d "$new$part" ]] || continue
  wanted=$(codesign -d -r- "$old$part" 2> /dev/null | sed -n 's/^#* *designated => //p') || true
  [[ "$wanted" == *certificate* ]] || continue
  if ! codesign --verify -R="$wanted" "$new$part" 2> /dev/null; then
    echo "$new$part is not signed with the certificate of the one that is installed, so macOS would take away its permissions" >&2
    echo "(screen, control of apps, microphone). Name that certificate in EYELINE_SIGN_IDENTITY and run scripts/plugin.sh again:" >&2
    codesign -d -vv "$old$part" 2>&1 | sed -n 's/^Authority=/  /p' | head -1 >&2
    exit 1
  fi
done
