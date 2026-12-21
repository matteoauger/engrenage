#!/usr/bin/env bash
# Fake Vintage Story server used by tests
#
# Emulates the server lifecycle without the real game binary:
#   - prints startup lines, then the readiness marker, then idles on stdin
#   - ordinary non-"/stop" lines read on stdin are answered with "ack: <line>"
#   - the test-only /fixture-join, /fixture-leave, and /fixture-malformed
#     lines emit player events
#   - "/stop" (or EOF on stdin, or SIGINT) triggers a graceful shutdown
#   - all output is mirrored to "<logPath>/server-main.log" when supplied,
#     otherwise "<dataPath>/Logs/server-main.log"
#
# Modes, by decreasing precedence:
#   - argv:  --fake-mode <mode>
#   - file:  a ".fake-mode" file next to this script
#   crash        - print a fatal line and exit 1 immediately
#   no-readiness - run without ever printing the readiness marker
#   delayed-readiness - wait before printing the readiness marker
#   hang         - ignore SIGINT and never exit (forces SIGKILL escalation)
#   close-stdin  - close stdin while staying alive (supervisor writes get
#                  EPIPE although the process still runs)

set -u

# Install a safe signal disposition immediately: a SIGINT arriving before the
# mode-specific trap below would otherwise kill the script with the default
# disposition, defeating "hang" mode.
trap '' INT

# Parse the paths (like the real server CLI) and --fake-mode <mode>.
data_path=""
log_path=""
mode_arg=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dataPath) data_path="$2"; shift 2 ;;
    --logPath) log_path="$2"; shift 2 ;;
    --fake-mode) mode_arg="$2"; shift 2 ;;
    *) shift ;;
  esac
done

mode="normal"
if [[ -n "$mode_arg" ]]; then
  mode="$mode_arg"
elif [[ -f "$(dirname "$0")/.fake-mode" ]]; then
  mode="$(cat "$(dirname "$0")/.fake-mode")"
fi

if [[ -z "$log_path" ]]; then
  log_path="${data_path}/Logs"
fi
log_file="${log_path}/server-main.log"
mkdir -p "$(dirname "$log_file")"

say() {
  echo "$1"
  echo "$1" >> "$log_file"
}

shutdown() {
  say "Stopping the server..."
  sleep 0.3
  say "Server stopped (fake)."
  exit 0
}

case "$mode" in
  crash)
    say "Fatal: fake crash"
    exit 1
    ;;
  hang)
    # Ignore SIGINT: the supervisor must escalate to SIGKILL.
    trap '' INT
    ;;
  close-stdin)
    # Close stdin while staying alive: a supervisor write gets EPIPE
    # although the process is still running. Announce it in the log so
    # tests can wait for the pipe to actually be closed.
    trap '' INT
    exec 0<&-
    say "stdin closed (fake)"
    ;;
  *)
    trap shutdown INT
    ;;
esac

say "Vintage Story Server 1.22.7 (fake)"
say "Loading assets..."
say "Loading world..."

if [[ "$mode" == "delayed-readiness" ]]; then
  sleep 1
fi

if [[ "$mode" != "no-readiness" ]]; then
  say "Dedicated Server now running on Port 42420 and all ips!"
fi

while true; do
  if ! IFS= read -r line; then
    if [[ "$mode" == "hang" || "$mode" == "close-stdin" ]]; then
      # read was interrupted / stdin is gone; keep hanging.
      sleep 0.2
      continue
    fi
    # EOF on stdin: treat like a shutdown request.
    shutdown
  fi

  case "$line" in
    /stop) shutdown ;;
    /time)
      say "[Server Notification] Handling Console Command /time"
      say "[Server Notification] Server time: 1. May, Year 0, 11:49"
      say "Game Speed: 48 IRL minutes"
      ;;
    /nexttempstorm)
      say "[Server Notification] Handling Console Command /nexttempstorm"
      say "[Server Notification] The next temporal storm is in 13.3 days"
      ;;
    "/worldconfig gameMode")
      say "[Server Notification] Handling Console Command /worldconfig gameMode"
      say "[Server Notification] gameMode currently has value: survival"
      ;;
    /fixture-join) say "[Server Event] Known [::ffff:127.0.0.1]:4242 joins." ;;
    /fixture-join-spaced) say "[Server Event] Known Player [::ffff:127.0.0.1]:4242 joins." ;;
    /fixture-leave) say "[Server Event] Player Known left." ;;
    /fixture-malformed) say "[Server Event] Player event joins." ;;
    *) say "ack: $line" ;;
  esac
done
