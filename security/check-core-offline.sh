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
if grep -En "$network_attempts" "$work/b09-trace"; then
  echo 'offline check: B09 test process tree attempted network access' >&2
  exit 1
fi
echo 'offline check: B09 fixture passed with no IPv4, IPv6 or known resolver socket attempts observed'
