#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# Check the encoded minimum OS in a macOS x64 Mach-O. This is not a runtime test.
set -euo pipefail

bin="${1:?usage: check-macos-x64.sh <binary>}"
command -v lipo >/dev/null 2>&1 || { echo 'macOS x64 check: lipo unavailable' >&2; exit 2; }
command -v otool >/dev/null 2>&1 || { echo 'macOS x64 check: otool unavailable' >&2; exit 2; }
archs="$(lipo -archs "$bin")" || { echo 'macOS x64 check: cannot inspect architecture' >&2; exit 2; }
if ! printf '%s\n' "$archs" | awk 'NR == 1 { for (i = 1; i <= NF; i++) if ($i == "x86_64") ok = 1 } END { exit !(ok && NR == 1) }'; then
  echo "macOS x64 check: expected an x86_64 slice, got '$archs'" >&2
  exit 2
fi
load_commands="$(otool -arch x86_64 -l "$bin")" || { echo 'macOS x64 check: cannot inspect load commands' >&2; exit 2; }
if ! printf '%s\n' "$load_commands" | awk '
  function finish() {
    if (!kind) return
    count++
    if (!version || (kind == "build" && platform != "1" && tolower(platform) != "macos")) invalid = 1
    n = split(version, v, ".")
    if (n < 2 || n > 3) invalid = 1
    for (i = 1; i <= n; i++) if (v[i] !~ /^[0-9]+$/) invalid = 1
    if (n == 2) v[3] = 0
    if (v[1] + 0 != 10 || v[2] + 0 > 12 ||
        (v[2] + 0 == 12 && v[3] + 0 > 0)) invalid = 1
    kind = version = platform = ""
  }
  $1 == "cmd" {
    finish()
    if (NF != 2) invalid = 1
    if ($2 == "LC_VERSION_MIN_MACOSX") kind = "legacy"
    else if ($2 == "LC_BUILD_VERSION") kind = "build"
    next
  }
  kind == "legacy" && $1 == "version" { if (version || NF != 2) invalid = 1; version = $2 }
  kind == "build" && $1 == "minos" { if (version || NF != 2) invalid = 1; version = $2 }
  kind == "build" && $1 == "platform" { if (platform || NF != 2) invalid = 1; platform = $2 }
  END { finish(); exit !(count == 1 && !invalid) }
'; then
  echo 'macOS x64 check: missing, ambiguous, non-macOS, or newer-than-10.12 minimum OS' >&2
  exit 2
fi
echo 'macOS x64 check: encoded minimum OS supports 10.12'
