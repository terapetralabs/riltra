#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/riltra-macos-min.XXXXXXXX")"
case "$tmp" in "${TMPDIR:-/tmp}"/riltra-macos-min.*) ;; *) echo "unexpected temp path" >&2; exit 1 ;; esac
cleanup() { rm -f "$tmp/lipo" "$tmp/otool" "$tmp/binary"; rmdir "$tmp"; }
trap cleanup EXIT
printf '#!/usr/bin/env bash\nexit 97\n' >"$tmp/binary"
chmod +x "$tmp/binary"
cat >"$tmp/lipo" <<'EOF'
#!/usr/bin/env bash
if [ "${TEST_ARCH:-}" = error ]; then exit 1; fi
printf '%s\n' "${TEST_ARCH:-x86_64}"
EOF
cat >"$tmp/otool" <<'EOF'
#!/usr/bin/env bash
[ "$1" = -arch ] && [ "$2" = x86_64 ] && [ "$3" = -l ] || exit 1
case "${TEST_KIND:-old}" in
  old) printf 'Load command 1\n      cmd LC_VERSION_MIN_MACOSX\n  cmdsize 16\n  version %s\n      sdk 15.0\n' "${TEST_VERSION:-10.12}" ;;
  new) printf 'Load command 1\n      cmd LC_BUILD_VERSION\n  cmdsize 24\n platform %s\n    minos %s\n      sdk 15.0\n' "${TEST_PLATFORM:-1}" "${TEST_VERSION:-10.12}" ;;
  missing) printf 'Load command 1\n      cmd LC_UUID\n' ;;
  duplicate) printf 'cmd LC_VERSION_MIN_MACOSX\n version 10.12\ncmd LC_VERSION_MIN_MACOSX\n version 10.12\n' ;;
  error) exit 1 ;;
esac
EOF
chmod +x "$tmp/lipo" "$tmp/otool"
export PATH="$tmp:$PATH"
check() { bash "$root/release/check-macos-x64.sh" "$tmp/binary"; }
check
TEST_KIND=new TEST_PLATFORM=macos TEST_VERSION=10.12.0 check
TEST_KIND=old TEST_VERSION=10.11.6 check
TEST_ARCH='x86_64 arm64' check
for case_name in newer patch newer_major absent_version malformed extra version_parts wrong_arch wrong_platform missing duplicate lipo_error otool_error; do
  case "$case_name" in
    newer) if TEST_VERSION=10.13 check; then exit 1; fi ;;
    patch) if TEST_VERSION=10.12.1 check; then exit 1; fi ;;
    newer_major) if TEST_VERSION=11.0 check; then exit 1; fi ;;
    absent_version) if TEST_VERSION=0.0 check; then exit 1; fi ;;
    malformed) if TEST_VERSION=10.12.x check; then exit 1; fi ;;
    extra) if TEST_VERSION='10.12 extra' check; then exit 1; fi ;;
    version_parts) if TEST_VERSION=10.12.0.1 check; then exit 1; fi ;;
    wrong_arch) if TEST_ARCH=arm64 check; then exit 1; fi ;;
    wrong_platform) if TEST_KIND=new TEST_PLATFORM=ios check; then exit 1; fi ;;
    missing) if TEST_KIND=missing check; then exit 1; fi ;;
    duplicate) if TEST_KIND=duplicate check; then exit 1; fi ;;
    lipo_error) if TEST_ARCH=error check; then exit 1; fi ;;
    otool_error) if TEST_KIND=error check; then exit 1; fi ;;
  esac
done
if package_output="$(TEST_VERSION=10.13 bash "$root/release/package.sh" macos-x64 tar.gz "$tmp/binary" 2>&1)"; then
  echo 'package accepted a newer minimum OS' >&2
  exit 1
fi
case "$package_output" in
  *newer-than-10.12*) ;;
  *) echo "package failed before checking minimum OS: $package_output" >&2; exit 1 ;;
esac
echo 'macOS x64 deployment-target checks passed'
