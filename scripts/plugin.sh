#!/bin/bash
# Build dist/, a folder that Claude Code and Codex accept as a plugin marketplace. dist/eyeline is the plugin, with the
# engine inside; Antigravity takes it as it is. Usage: [EYELINE_SIGN_IDENTITY="name"] scripts/plugin.sh
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/macos-app.sh
NEW=target/new/dist
rm -rf "$NEW"
mkdir -p "$NEW/eyeline"
cp -R plugin/skills "$NEW/eyeline/skills"
cp -R target/Eyeline.app "$NEW/eyeline/Eyeline.app"
python3 - "$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)" "$NEW" <<'PY'
import json, sys
from pathlib import Path

ABOUT = "Lets the AI see your screen and, if you allow it, use your mouse and keyboard. Local: no account, no API key."
PROGRAM = "Eyeline.app/Contents/MacOS/eyeline"


def write(path: str, content: dict) -> None:
    file = Path(sys.argv[2], path)
    file.parent.mkdir(parents=True, exist_ok=True)
    file.write_text(json.dumps(content, indent=2) + "\n")


def servers(root: str) -> dict:
    return {"mcpServers": {"eyeline": {"command": f"${{{root}}}/{PROGRAM}", "args": ["mcp"]}}}


plugin = {"name": "eyeline", "version": sys.argv[1], "description": ABOUT, "author": {"name": "Eyeline"}}

# Claude Code. Codex and Antigravity look for a manifest of their own first.
write(".claude-plugin/marketplace.json", {
    "name": "eyeline", "owner": {"name": "Eyeline"}, "metadata": {"description": ABOUT},
    "plugins": [{"name": "eyeline", "source": "./eyeline", "description": ABOUT}],
})
write("eyeline/.claude-plugin/plugin.json", plugin)
write("eyeline/.mcp.json", servers("CLAUDE_PLUGIN_ROOT"))

write(".agents/plugins/marketplace.json", {
    "name": "eyeline", "interface": {"displayName": "Eyeline"},
    "plugins": [{
        "name": "eyeline", "source": {"source": "local", "path": "./eyeline"},
        "policy": {"installation": "AVAILABLE", "authentication": "ON_INSTALL"}, "category": "Productivity",
    }],
})
# Codex does not fill in ${CLAUDE_PLUGIN_ROOT}. It starts the program in the plugin's own folder instead.
write("eyeline/codex.mcp.json", {"mcpServers": {"eyeline": {
    "command": f"./{PROGRAM}", "args": ["mcp"], "cwd": ".",
}}})
write("eyeline/.codex-plugin/plugin.json", plugin | {
    "mcpServers": "./codex.mcp.json", "skills": "./skills/",
    "interface": {
        "displayName": "Eyeline", "shortDescription": "See and use your screen", "longDescription": ABOUT,
        "developerName": "Eyeline", "category": "Productivity", "capabilities": ["Interactive", "Write"],
        "defaultPrompt": ["Look at my screen and tell me what you see"],
    },
})

write("eyeline/.antigravity-plugin/plugin.json",
      {"$schema": "https://antigravity.google/schemas/v1/plugin.json"} | plugin)
write("eyeline/mcp_config.json", servers("PLUGIN_ROOT"))
PY
codesign --verify --strict "$NEW/eyeline/Eyeline.app"
scripts/swap.sh "$NEW" dist
echo "built dist/ ($(du -sh dist | cut -f1 | tr -d ' ')); README.md says how to install it"
