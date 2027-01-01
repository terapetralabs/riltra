#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Check a strace of the native semantic test from process start.
set -euo pipefail

usage='usage: check-native-trace.sh <strace-output> <probe-ip>'
trace="${1:?$usage}"
probe_ip="${2:?$usage}"
test -s "$trace"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
: > "$work/before"
: > "$work/after"

# The marker is written to stderr by the test only after the intentional
# probe and before model setup. Before it, the probe's own socket and connect
# calls are set aside once each; every other line stays under the check.
if ! awk -v ip="$probe_ip" -v before="$work/before" -v after="$work/after" '
  BEGIN {
    v4 = "sin_port=htons(443), sin_addr=inet_addr(\"" ip "\")"
    v6 = "inet_pton(AF_INET6, \"" ip "\","
  }
  index($0, "write(2, \"RILTRA_B12_TRACE_BEGIN\\n\"") { markers++; next }
  markers { print > after; next }
  !sock && /^([0-9]+ +)?socket\(AF_INET6?,/ { sock = 1; next }
  !conn && /^([0-9]+ +)?connect\(/ && (index($0, v4) || index($0, "sin6_port=htons(443),") && index($0, v6)) { conn = 1; next }
  { print > before }
  END {
    if (markers != 1) { print "native offline check: missing or duplicate trace marker"; exit 1 }
    if (!sock || !conn) { print "native offline check: intentional pre-marker probe was not observed"; exit 1 }
  }
' "$trace" >&2; then
  exit 1
fi
test -s "$work/after" || { echo 'native offline check: empty observed trace' >&2; exit 1; }

# Failed socket calls count; known host resolver sockets under /run and
# /var/run count as well. One grep per side, so a matcher error is never masked.
attempts='(^|[^[:alnum:]_])AF_INET6?([^[:alnum:]_]|$)|(/var)?/run/(systemd/resolve|nscd)/'
for side in before after; do
  if grep -aE "$attempts" "$work/$side" >&2; then
    echo "native offline check: observed a network attempt $side the marker, apart from the deliberate probe" >&2
    exit 1
  else
    status=$?
    if [ "$status" -ne 1 ]; then
      echo "native offline check: matcher failed with status $status" >&2
      exit 1
    fi
  fi
done
echo 'native offline check: no IPv4, IPv6 or known resolver attempts observed apart from the deliberate probe'
