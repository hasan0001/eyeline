---
name: bar
description: Open Eyeline's floating eye (its bar), a small movable thing on top of the screen that listens, sees the screen, talks back and can click and type. Use when the user says "open Eyeline", "start Eyeline", "open the bar", "I want to talk to you", "live mode", or types /eyeline:bar.
---

# Open the floating eye

Call the tool `open_bar` of the `eyeline` server (load it first if it is deferred). Give it `mind`: `claude` when you
are Claude, `codex` when you are Codex; in any other app leave it out.

Then say in one or two sentences: a small eye is at the top of the screen, it can be dragged, and it hears everything
said near the microphone until one clicks on it. The first time, macOS asks for the microphone.

The eye is a conversation of its own, with the login of Claude Code or Codex on this computer. It does not know what was
said here. Do not answer for it, and do not wait for it.

If there is no `open_bar`, the bar is not available on this computer (it needs macOS 26). Use `look`, `watch` and `act`
instead, as the skill `screen` says.
