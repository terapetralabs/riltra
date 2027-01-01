#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Linux runtime check. Run after building the default core and provisioning strace.
# With --archive it checks a packaged release archive instead: the same controls
# and traced smoke, without cargo and without the source-built B09 fixture.
set -euo pipefail

usage() {
  echo 'usage: check-core-offline.sh <directory with the default riltra binary> | --archive <release archive>' >&2
  exit 2
}
archive=
case "$#:${1:-}" in
  2:--archive) archive="$2" target="$2"; [ -f "$archive" ] || usage ;;
  1:-*) usage ;;
  1:?*) target="$1"; test -x "$target/riltra" ;;
  *) usage ;;
esac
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

# Return 1 for a detected attempt and 2 for a matcher error; neither is a pass.
reject_network_attempts() {
  local trace="$1" status
  if grep -En "$network_attempts" "$trace"; then
    echo "offline check: network attempt detected in $trace" >&2
    return 1
  else
    status=$?
    if [ "$status" -ne 1 ]; then
      echo "offline check: network-attempt matcher failed with status $status" >&2
      return 2
    fi
  fi
}

expect_network_attempt() {
  local trace="$1" status
  if reject_network_attempts "$trace" >/dev/null 2>&1; then
    return 1
  else
    status=$?
    [ "$status" -eq 1 ]
  fi
}

# A child process opens both socket families without sending any traffic.
trace_offline "$work/probe" bash -c 'python3 -c "
import socket
for family in (socket.AF_INET, socket.AF_INET6):
    with socket.socket(family):
        pass
"; status=$?; exit "$status"'
for family in AF_INET AF_INET6; do
  if ! grep -E "socket\\($family," "$work/probe" > "$work/probe-$family"; then
    echo "offline check: missing $family positive control" >&2
    exit 1
  fi
  if ! expect_network_attempt "$work/probe-$family"; then
    echo "offline check: network-attempt matcher missed $family positive control" >&2
    exit 1
  fi
done

for resolver in /run/systemd/resolve/stub /run/nscd/socket; do
  printf 'connect(3, {sun_path="%s"}, 32) = -1\n' "$resolver" > "$work/resolver-probe"
  if ! expect_network_attempt "$work/resolver-probe"; then
    echo "offline check: network-attempt matcher missed resolver positive control" >&2
    exit 1
  fi
done
printf '%s\n' 'socket(AF_INET60, SOCK_STREAM, 0)' 'openat(AT_FDCWD, "/run/systemd/resolver/file", 0)' > "$work/near-miss"
if ! reject_network_attempts "$work/near-miss"; then
  echo 'offline check: network-attempt matcher matched a near miss or failed' >&2
  exit 1
fi
if (network_attempts='['; reject_network_attempts "$work/near-miss") 2>/dev/null; then
  echo 'offline check: invalid network-attempt matcher was accepted' >&2
  exit 1
else
  status=$?
  if [ "$status" -ne 2 ]; then
    echo "offline check: matcher error control returned unexpected status $status" >&2
    exit 1
  fi
fi

trace_offline "$work/smoke" bash release/smoke.sh "$target"
if ! grep -Eq 'execve\("[^"]*/riltra", \[[^]]*, "mcp"' "$work/smoke"; then
  echo 'offline check: MCP binary execution was not observed' >&2
  exit 1
fi
if ! reject_network_attempts "$work/smoke"; then
  echo 'offline check: CLI/MCP smoke network check failed' >&2
  exit 1
fi
if [ -n "$archive" ]; then
  echo 'offline check: release archive smoke passed with no IPv4, IPv6 or known resolver socket attempts observed'
  exit 0
fi
echo 'offline check: CLI/MCP smoke passed with no IPv4, IPv6 or known resolver socket attempts observed'

# Run the adversarial retrieved-content fixture under the same process-tree
# monitor: a blocked connection alone would not establish absence of attempts.
cargo_bin="$(command -v cargo)"
trace_offline "$work/b09-trace" env PATH="$PATH" HOME="$HOME" \
  CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" \
  CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}" \
  CARGO_NET_OFFLINE=true "$cargo_bin" test --locked --test mcp \
  retrieved_instructions_remain_data_and_do_not_mutate_files -- --exact \
  > "$work/b09-result"
if ! grep -Eq '^test retrieved_instructions_remain_data_and_do_not_mutate_files \.\.\. ok' "$work/b09-result"; then
  echo 'offline check: B09 test did not report execution and success' >&2
  exit 1
fi
if ! reject_network_attempts "$work/b09-trace"; then
  echo 'offline check: B09 test process tree network check failed' >&2
  exit 1
fi
echo 'offline check: B09 fixture passed with no IPv4, IPv6 or known resolver socket attempts observed'
