#!/bin/bash
# After an installation no old engine goes on, and the connectors of open sessions do. In a home of its own, with programs that only
# bear the names, and without the eye, so that nothing gets into Applications. Usage: scripts/install-test.sh
set -euo pipefail
cd "$(dirname "$0")"
place=$(cd "$(mktemp -d)" && pwd -P)
running=()
trap 'kill "${running[@]}" 2> /dev/null || true; rm -rf "$place"' EXIT
program="Eyeline.app/Contents/MacOS/eyeline"
mkdir -p "$place/home" "$place/tools" "$place/repo/scripts" "$place/repo/dist/eyeline/$(dirname "$program")"
cp ./*.sh "$place/repo/scripts"
printf '#!/bin/sh\n' | tee "$place/tools/codesign" > "$place/repo/dist/eyeline/$program"
chmod +x "$place/tools/codesign"

runs() { (exec -a "$1" sleep 60) & running+=($!); disown; }
runs "$place/home/.eyeline/plugin/eyeline/$program --background --port 7878"
runs "$place/home/.codex/plugins/eyeline/$program --port 7879 --background"
runs "$place/home/.eyeline/plugin/eyeline/$program mcp"
runs "$place/elsewhere/$program --background"
sleep 0.5
HOME="$place/home" PATH="$place/tools:/usr/bin:/bin:/usr/sbin:/sbin" "$place/repo/scripts/install.sh" > /dev/null
sleep 0.5
left=""
for one in 0 1 2 3; do ! kill -0 "${running[one]}" 2> /dev/null || left+=$one; done
[[ "$left" == 23 ]] || { echo "FAILED: of the two engines, the connector and the engine of somebody else, 0 to 3, these go on: $left"; exit 1; }
[[ -e "$place/home/.eyeline/plugin/eyeline/$program" ]] || { echo "FAILED: nothing was installed"; exit 1; }
echo "the old engines have ended, and the rest goes on"
