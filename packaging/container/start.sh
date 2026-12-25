#!/bin/bash
# Starts the screen, the desktop and the engine, and then what was asked for: an AI's connection, unless something else is named.
# Only that one may write to the output, because the AI reads it. It gets it as number 3, and all others write to the errors: the
# services that D-Bus starts by itself like to say that they are there.
set -eu
exec 3>&1 1>&2
Xvfb "$DISPLAY" -screen 0 "${SIZE}x24" -nolisten tcp > /tmp/screen.log 2>&1 3>&- &
for _ in $(seq 100); do xdpyinfo > /dev/null 2>&1 && break; sleep 0.1; done
xdpyinfo > /dev/null 2>&1 || { echo "the screen did not start:" >&2; cat /tmp/screen.log >&2; exit 1; }
exec dbus-run-session -- bash -c '
  openbox > /tmp/desktop.log 2>&1 3>&- &
  # Clicking and typing are allowed from the start: there is nothing on this screen but what the AI opens.
  eyeline --background --allow-input > /tmp/eyeline.log 2>&1 3>&- &
  for _ in $(seq 100); do (exec 3<> /dev/tcp/127.0.0.1/7878) 2> /dev/null && break; sleep 0.1; done
  exec "$@" 1>&3 3>&-' start "$@"
