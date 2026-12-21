#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Linux runtime check. Run after building the default core and provisioning strace.
set -euo pipefail

bin_dir="${1:?usage: check-core-offline.sh <directory with the default riltra binary>}"
test -x "$bin_dir/riltra"
tracer="$(command -v strace)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

trace_offline() {
  local log="$1"
  shift
  sudo --non-interactive unshare --net --fork -- \
    setpriv --reuid="$(id -u)" --regid="$(id -g)" --init-groups -- \
    "$tracer" -f -qq -s 256 -e trace=%network,execve -o "$log" -- "$@"
  test -s "$log"
}

# Match attempts even when the syscall fails. Include local resolver sockets
# because a filesystem-backed Unix socket can reach a host resolver.
network_attempts='(^|[^[:alnum:]_])AF_INET6?([^[:alnum:]_]|$)|/run/(systemd/resolve|nscd)/'

# A child process opens both socket families without sending any traffic.
trace_offline "$work/probe" bash -c 'python3 -c "
import socket
for family in (socket.AF_INET, socket.AF_INET6):
    with socket.socket(family):
        pass
"; status=$?; exit "$status"'
for family in AF_INET AF_INET6; do
  if ! grep -Eq "socket\\($family," "$work/probe"; then
    echo "offline check: missing $family positive control" >&2
    exit 1
  fi
done

trace_offline "$work/smoke" bash release/smoke.sh "$bin_dir"
if ! grep -Eq 'execve\("[^"]*/riltra", \[[^]]*, "mcp"' "$work/smoke"; then
  echo 'offline check: MCP binary execution was not observed' >&2
  exit 1
fi
if grep -En "$network_attempts" "$work/smoke"; then
  echo 'offline check: CLI/MCP smoke attempted network access' >&2
  exit 1
fi
echo 'offline check: CLI/MCP smoke passed with no IPv4, IPv6 or known resolver socket attempts observed'
