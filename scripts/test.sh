#!/bin/sh
# Every automatic check of the engine, in about a minute. The eye has its own: `cargo test` in app/, `swift test` in bar/. None records the screen or touches the mouse.
set -e
cd "$(dirname "$0")/.."
cargo clippy --all-targets -- -D warnings
cargo test
if command -v node >/dev/null; then
  node --test web/control.test.js
else
  echo "no node, so the script of the window is not tested"
fi
[ "$(uname)" != Darwin ] || scripts/install-test.sh
export EYELINE_MCP="'$PWD/target/debug/eyeline' mcp" PYTHONDONTWRITEBYTECODE=1
cd clients/python
logs=$(mktemp -d)
trap 'rm -r "$logs"' EXIT
# The connector's tests mostly wait, so their groups run side by side.
for group in $(sed -nE 's/^class ([A-Za-z]+)\((unittest.TestCase|WithEngine)\).*/\1/p' test_mcp.py | grep -v '^WithEngine$'); do
  { python3 -m unittest "test_mcp.$group" > "$logs/$group" 2>&1 || touch "$logs/failed"; } &
done
python3 -m unittest test_eyeline || touch "$logs/failed"
wait
tail -n 3 "$logs"/[A-Z]*
if [ -e "$logs/failed" ]; then cat "$logs"/[A-Z]*; echo "FAILED"; exit 1; fi
echo "all passed"
