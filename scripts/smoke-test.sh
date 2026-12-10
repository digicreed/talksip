#!/usr/bin/env bash
# Starts a built Talk SIP, checks that it stays up and takes a screenshot.
# Used by the Linux and macOS builds on GitHub; Linux needs a display
# (xvfb-run) and a session bus (dbus-run-session) around it.
#
#   smoke-test.sh <program> <screenshot.png> [program arguments...]
set -uo pipefail

program="$1"
screenshot="$2"
shift 2
log="${screenshot%.png}.log"
mkdir -p "$(dirname "$screenshot")"

"$program" "$@" >"$log" 2>&1 &
pid=$!

# Long enough for the SIP engine and the web view to come up.
for _ in $(seq 20); do
    sleep 1
    kill -0 "$pid" 2>/dev/null || break
done

status=0
if ! kill -0 "$pid" 2>/dev/null; then
    wait "$pid"
    echo "Talk SIP exited during startup (status $?)" >&2
    status=1
elif [ "$(uname -s)" = Darwin ]; then
    screencapture -x "$screenshot" || status=1
else
    # The window must really be on screen, not just the process running.
    if ! xdotool search --onlyvisible --name '^Talk SIP$' >/dev/null; then
        echo "Talk SIP is running but shows no window" >&2
        status=1
    fi
    import -window root "$screenshot" || status=1
fi

kill "$pid" 2>/dev/null
sleep 2
kill -9 "$pid" 2>/dev/null

echo "--- program output ---"
cat "$log"
[ "$status" -eq 0 ] && echo "Smoke test passed: $program stayed up; screenshot at $screenshot"
exit "$status"
