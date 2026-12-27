#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Check a strace of the native semantic test after its intentional egress probe.
set -euo pipefail

trace="${1:?usage: check-native-trace.sh <strace-output>}"
test -s "$trace"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
: > "$work/before"
: > "$work/after"

# The marker is written to stderr by the test only after the intentional
# probe and before model setup. Keep observing all traced descendants until exit.
if ! awk -v before="$work/before" -v after="$work/after" '
  index($0, "write(2, \"RILTRA_B12_TRACE_BEGIN\\n\"") { markers++; next }
  markers == 0 { print > before; next }
  { print > after }
  END { if (markers != 1) exit 1 }
' "$trace"; then
  echo 'native offline check: missing or duplicate trace marker' >&2
  exit 1
fi
test -s "$work/after" || { echo 'native offline check: empty observed trace' >&2; exit 1; }

# Failed socket calls count; known host resolver sockets under /run and
# /var/run count as well.
attempts='(^|[^[:alnum:]_])AF_INET6?([^[:alnum:]_]|$)|(/var)?/run/(systemd/resolve|nscd)/'
if ! grep -aEq 'socket\(AF_INET6?,' "$work/before" || ! grep -aEq "$attempts" "$work/before"; then
  echo 'native offline check: intentional pre-marker probe was not observed' >&2
  exit 1
fi
if grep -aEn "$attempts" "$work/after"; then
  echo 'native offline check: observed a network attempt after the probe' >&2
  exit 1
else
  status=$?
  if [ "$status" -ne 1 ]; then
    echo "native offline check: matcher failed with status $status" >&2
    exit 1
  fi
fi
echo 'native offline check: no IPv4, IPv6 or known resolver attempts observed after the probe'
