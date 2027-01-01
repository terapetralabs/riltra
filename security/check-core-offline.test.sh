#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Argument handling of check-core-offline.sh: a bad call must stop before sudo or
# strace. Both are stubs here, so nothing is traced and no privilege is needed.
set -euo pipefail

script="$(cd "$(dirname "$0")" && pwd)/check-core-offline.sh"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/stubs" "$work/bin"
for tool in sudo strace; do
  printf '#!/bin/sh\necho %s >>"%s/ran"\nexit 99\n' "$tool" "$work" >"$work/stubs/$tool"
  chmod +x "$work/stubs/$tool"
done
# A real directory target and a real archive file, so only the arguments are wrong.
printf '#!/bin/sh\n' >"$work/bin/riltra"
chmod +x "$work/bin/riltra"
: >"$work/a.tar.gz"

failed=0
rejects() { # rejects <name> <arguments...>
  local name="$1" status=0
  shift
  rm -f "$work/ran"
  PATH="$work/stubs:$PATH" bash "$script" "$@" >/dev/null 2>"$work/err" || status=$?
  if [ "$status" -eq 2 ] && grep -q 'usage:' "$work/err" && [ ! -e "$work/ran" ]; then
    echo "ok   $name"
  else
    echo "FAIL $name (status=$status, stub run: $([ -e "$work/ran" ] && echo yes || echo no))" >&2
    cat "$work/err" >&2
    failed=1
  fi
}

rejects "no argument"
rejects "unknown option" --bogus
rejects "extra argument after a directory" "$work/bin" extra
rejects "extra argument after an archive" --archive "$work/a.tar.gz" extra
rejects "--archive without a value" --archive
rejects "missing archive" --archive "$work/none.tar.gz"

# Positive control: a valid call reaches the stubs, so "not run" above means something.
for valid in "$work/bin" "--archive $work/a.tar.gz"; do
  rm -f "$work/ran"
  # shellcheck disable=SC2086
  PATH="$work/stubs:$PATH" bash "$script" $valid >/dev/null 2>&1 || true
  if grep -qx sudo "$work/ran" 2>/dev/null; then
    echo "ok   valid call reaches sudo: ${valid%% *}"
  else
    echo "FAIL valid call did not reach sudo: $valid" >&2
    failed=1
  fi
done

[ "$failed" -eq 0 ] || exit 1
echo "check-core-offline self-test passed"
