#!/bin/bash
# Install the plugin that scripts/plugin.sh built into the Claude Code and the Codex of this Mac, or update it there.
# Usage: scripts/install.sh. A session that runs already gets it after a restart.
set -euo pipefail
cd "$(dirname "$0")/.."
# Claude Code runs the plugin right from this folder, so it must not lie on a disk that can be unplugged.
HOME_COPY="$HOME/.eyeline/plugin"
NEW="$HOME/.eyeline/new"
rm -rf "$NEW"
mkdir -p "$NEW"
cp -R dist "$NEW/plugin"
codesign --verify --deep --strict "$NEW/plugin/eyeline/Eyeline.app"
scripts/signer.sh "$HOME_COPY/eyeline/Eyeline.app" "$NEW/plugin/eyeline/Eyeline.app"
scripts/swap.sh "$NEW/plugin" "$HOME_COPY"

if command -v claude > /dev/null; then
  claude plugin marketplace list | grep -q "$HOME_COPY" || claude plugin marketplace add "$HOME_COPY"
  claude plugin marketplace update eyeline
  claude plugin install eyeline@eyeline
fi
if command -v codex > /dev/null; then
  codex plugin marketplace list | grep -q "$HOME_COPY" || codex plugin marketplace add "$HOME_COPY"
  # Codex keeps a copy of its own, and only a new installation renews it.
  codex plugin remove eyeline@eyeline > /dev/null 2>&1 || true
  codex plugin add eyeline@eyeline
fi
# Something to click: an app in the Applications folder that only opens the bar.
PLACE=/Applications/Eyeline.app
ICON="$NEW/Eyeline.app"
if [[ -d "$HOME_COPY/eyeline/Eyeline.app/Contents/Helpers/Eyeline Bar.app" && -w /Applications ]]; then
  mkdir -p "$ICON/Contents/MacOS" "$ICON/Contents/Resources"
  cp "$HOME_COPY/eyeline/Eyeline.app/Contents/Resources/Eyeline.icns" "$ICON/Contents/Resources/"
  clang -O -o "$ICON/Contents/MacOS/open-bar" scripts/open-bar.c
  cat > "$ICON/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>dev.eyeline.open</string>
  <key>CFBundleName</key><string>Eyeline</string>
  <key>CFBundleExecutable</key><string>open-bar</string>
  <key>CFBundleIconFile</key><string>Eyeline</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSUIElement</key><true/>
</dict></plist>
PLIST
  codesign --force --sign "${EYELINE_SIGN_IDENTITY:--}" --identifier dev.eyeline.open "$ICON"
  scripts/swap.sh "$ICON" "$PLACE"
fi
rm -rf "$NEW"
# The engine goes on without the eye, and the new eye would get the old one. Whoever needs it next starts the new one. Not the
# connectors (`eyeline mcp`): the sessions that have them would lose Eyeline's tools.
pkill -f "$HOME/.*/Eyeline\.app/Contents/MacOS/eyeline( .*)? --background" || true
echo "installed from $HOME_COPY. Quit an eye that is still open; the next one is the new one."
