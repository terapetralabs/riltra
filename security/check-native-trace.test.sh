#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
trace="$work/trace"
ip='192.0.2.7'
ip6='2001:db8::7'
sock='123 socket(AF_INET, SOCK_STREAM|SOCK_CLOEXEC, IPPROTO_IP) = 3'
sock6='123 socket(AF_INET6, SOCK_STREAM|SOCK_CLOEXEC, IPPROTO_IP) = 3'
conn='123 connect(3, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("192.0.2.7")}, 16) = -1 ENETUNREACH (Network is unreachable)'
conn6='123 connect(3, {sa_family=AF_INET6, sin6_port=htons(443), sin6_flowinfo=htonl(0), inet_pton(AF_INET6, "2001:db8::7", &sin6_addr), sin6_scope_id=0}, 28) = -1 EADDRNOTAVAIL (Cannot assign requested address)'
probe="$sock"$'\n'"$conn"
marker='123 write(2, "RILTRA_B12_TRACE_BEGIN\n", 23) = 23'
safe='123 write(2, "native semantic observations", 28) = 28'

# expect_accept <name> [probe-ip]
expect_accept() {
  if ! bash "$here/check-native-trace.sh" "$trace" "${2:-$ip}" >/dev/null; then
    echo "native trace self-test rejected $1" >&2
    exit 1
  fi
}
expect_reject() {
  if bash "$here/check-native-trace.sh" "$trace" "${2:-$ip}" >/dev/null 2>&1; then
    echo "native trace self-test accepted $1" >&2
    exit 1
  fi
}

printf '%s\n' "$probe" "$marker" "$safe" > "$trace"
expect_accept 'IPv4 probe'
printf '%s\n' "$sock6" "$conn6" "$marker" "$safe" > "$trace"
expect_accept 'IPv6 probe' "$ip6"
printf '%s\n' "$sock" '123 connect(3, {sa_family=AF_INET, sin_port=htons(443), sin_addr=inet_addr("192.0.2.7")}, 16 <unfinished ...>' '123 <... connect resumed>) = -1 ENETUNREACH (Network is unreachable)' "$marker" "$safe" > "$trace"
expect_accept 'split probe connect'
printf '%s\n' "$probe" '123 write(2, "RILTRA_B12_TRACE_BEGIN_EXTRA\n", 29) = 29' "$marker" "$safe" > "$trace"
expect_accept 'marker prefix'

# Added to a valid probe, before the marker.
for attempt in \
  "$sock" \
  "$sock6" \
  "$conn" \
  "${conn/192.0.2.7/198.51.100.1}" \
  '123 connect(3, {sa_family=AF_UNIX, sun_path="/run/systemd/resolve/stub"}, 32) = -1' \
  '123 connect(3, {sa_family=AF_UNIX, sun_path="/var/run/nscd/socket"}, 32) = -1' \
  '123 write(2, "AF_INET", 7) = 7'; do
  printf '%s\n' "$probe" "$attempt" "$marker" "$safe" > "$trace"
  expect_reject "before the marker: $attempt"
done
# In place of the probe connect, so only the port or address check can refuse.
for wrong in "${conn/htons(443)/htons(53)}" "${conn/192.0.2.7/192.0.2.70}" ''; do
  printf '%s\n' "$sock" "$wrong" "$marker" "$safe" > "$trace"
  expect_reject "instead of the probe connect: ${wrong:-nothing}"
done
for wrong in "${conn6/htons(443)/htons(53)}" "${conn6/2001:db8::7/2001:db8::70}" ''; do
  printf '%s\n' "$sock6" "$wrong" "$marker" "$safe" > "$trace"
  expect_reject "instead of the IPv6 probe connect: ${wrong:-nothing}" "$ip6"
done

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
expect_accept 'near misses after the marker'
printf '%s\n' "$probe" "$safe" > "$trace"
expect_reject 'missing marker'
printf '%s\n' "$probe" "$marker" "$marker" "$safe" > "$trace"
expect_reject 'duplicate marker'
printf '%s\n' "$marker" "$safe" > "$trace"
expect_reject 'missing positive probe'
printf '%s\n' "$conn" "$marker" "$safe" > "$trace"
expect_reject 'probe connect without a socket syscall'
printf '%s\n' '123 write(2, "AF_INET", 7) = 7' "$marker" "$safe" > "$trace"
expect_reject 'positive probe text without a socket syscall'
printf '%s\n' "$probe" "$marker" > "$trace"
expect_reject 'empty observed trace'

printf '%s\n' "$probe" "$marker" "$safe" > "$trace"
expect_reject_usage() {
  if bash "$here/check-native-trace.sh" "$trace" "$@" >/dev/null 2>&1; then
    echo "native trace self-test accepted a call with $# probe addresses, value '${1-}'" >&2
    exit 1
  fi
}
expect_reject_usage
expect_reject_usage ''

# A matcher error is a failure, on either side of the marker.
mkdir "$work/bin"
cat > "$work/bin/grep" <<'EOS'
#!/usr/bin/env bash
if [[ "$*" != *"/$BROKEN_SIDE"* ]]; then
  exec "$REAL_GREP" "$@"
fi
exit 2
EOS
chmod +x "$work/bin/grep"
real_grep="$(command -v grep)"
for side in before after; do
  if BROKEN_SIDE="$side" REAL_GREP="$real_grep" PATH="$work/bin:$PATH" bash "$here/check-native-trace.sh" "$trace" "$ip" >/dev/null 2>&1; then
    echo "native trace self-test accepted a matcher error in $side" >&2
    exit 1
  fi
done
echo 'native trace self-tests passed'
