#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
trace="$work/trace"
probe='123 socket(AF_INET, SOCK_STREAM, 0) = 3'
marker='123 write(2, "RILTRA_B12_TRACE_BEGIN\n", 23) = 23'
safe='123 write(2, "native semantic observations", 28) = 28'

expect_reject() {
  if bash "$here/check-native-trace.sh" "$trace" >/dev/null 2>&1; then
    echo "native trace self-test accepted $1" >&2
    exit 1
  fi
}

printf '%s\n' "$probe" "$marker" "$safe" > "$trace"
bash "$here/check-native-trace.sh" "$trace"
printf '%s\n' '123 socket(AF_INET6, SOCK_STREAM, 0) = 3' "$marker" "$safe" > "$trace"
bash "$here/check-native-trace.sh" "$trace"
printf '%s\n' "$probe" '123 write(2, "RILTRA_B12_TRACE_BEGIN_EXTRA\n", 29) = 29' "$marker" "$safe" > "$trace"
bash "$here/check-native-trace.sh" "$trace"
for attempt in \
  'socket(AF_INET, SOCK_STREAM, 0) = -1 EPERM' \
  'socket(AF_INET6, SOCK_STREAM, 0) = -1 EPERM' \
  'connect(3, {sun_path="/run/systemd/resolve/stub"}, 32) = -1' \
  'connect(3, {sun_path="/run/nscd/socket"}, 32) = -1' \
  'connect(3, {sun_path="/var/run/nscd/socket"}, 32) = -1'; do
  printf '%s\n' "$probe" "$marker" "$attempt" > "$trace"
  expect_reject "$attempt"
done
printf '%s\n' "$probe" "$marker" 'socket(AF_INET60, SOCK_STREAM, 0)' 'openat(AT_FDCWD, "/run/systemd/resolver/file", 0)' > "$trace"
bash "$here/check-native-trace.sh" "$trace"
printf '%s\n' "$probe" "$safe" > "$trace"
expect_reject 'missing marker'
printf '%s\n' "$probe" "$marker" "$marker" "$safe" > "$trace"
expect_reject 'duplicate marker'
printf '%s\n' "$marker" "$safe" > "$trace"
expect_reject 'missing positive probe'
printf '%s\n' '123 write(2, "AF_INET", 7) = 7' "$marker" "$safe" > "$trace"
expect_reject 'positive probe text without a socket syscall'
printf '%s\n' "$probe" "$marker" > "$trace"
expect_reject 'empty observed trace'
mkdir "$work/bin"
cat > "$work/bin/grep" <<'EOF'
#!/usr/bin/env bash
if [[ "$*" == *"/before"* ]]; then
  exec "$REAL_GREP" "$@"
fi
exit 2
EOF
chmod +x "$work/bin/grep"
printf '%s\n' "$probe" "$marker" "$safe" > "$trace"
if REAL_GREP="$(command -v grep)" PATH="$work/bin:$PATH" bash "$here/check-native-trace.sh" "$trace" >/dev/null 2>&1; then
  echo 'native trace self-test accepted a matcher error' >&2
  exit 1
fi
echo 'native trace self-tests passed'
