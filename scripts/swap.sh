#!/bin/bash
# Put NEW, an app or a folder that is complete and signed, where PLACE is now. Nothing is ever written into PLACE itself:
# macOS may be running or checking the programs in it. Usage: scripts/swap.sh NEW PLACE
set -euo pipefail
new=$1 place=$2 old=$2.old
rm -rf "$old"
[[ ! -e "$place" ]] || mv "$place" "$old"
if ! mv "$new" "$place"; then
  [[ ! -e "$old" ]] || mv "$old" "$place"
  echo "$place is as it was: the new one could not be put there" >&2
  exit 1
fi
rm -rf "$old"
