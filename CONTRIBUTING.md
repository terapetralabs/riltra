# Contributing to Riltra

All contributions are under the Apache License 2.0 (inbound = outbound).
By submitting, you agree your work is your own or you have the right to
submit it, and it contains **no** code copied from sources without clear
rights, including any noncommercial/restricted-licensed material.

## DCO sign-off (required)

Every commit MUST include a `Signed-off-by:` trailer:

```text
Signed-off-by: Your Name <you@example.com>
```

via `git commit -s`. This certifies the Developer Certificate of Origin
(v1.1): you wrote the change or have permission to submit it under
Apache-2.0.

## Rules

- SPDX header `SPDX-License-Identifier: Apache-2.0` on new source files.
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test`
  must pass before pushing.
- New functionality, and every bug fix where it is practical, comes with tests
  in the automated suite.
- On a fresh checkout, run `cargo fetch --locked` before `cargo test`. The
  dependency-audit tests invoke nested `cargo tree --offline` commands and need
  the locked registry sources cached, including platform-specific packages.
  This fetch is build/test tooling only; Riltra's core runtime remains offline.
- No network access in core paths; provider integrations are explicit
  opt-in only.
- New dependencies need a `docs/licensing.md` entry (package, version,
  license, origin) in the same PR.
- Keep internal plans, prompts, session transcripts, raw measurements and
  local paths out of public docs. Share only user-relevant result summaries
  with scope and limits. The CI boundary check matches paths, not copied
  content, so manually inspect every added, changed or renamed document for
  internal material moved under a public path.

## Version numbers

Versions are `MAJOR.MINOR.PATCH`, following
[Semantic Versioning](https://semver.org/spec/v2.0.0.html) and, before `1.0.0`,
the [Cargo convention](https://doc.rust-lang.org/cargo/reference/semver.html)
for `0.y.z`. A number says whether an upgrade can change something a user
already relies on; it does not measure progress on plans. `0.10.0` follows
`0.9.0`.

While the major version is `0`:

- Raise `MINOR` when existing behavior changes or is removed, for example a
  command that used to succeed now refuses, a JSON key changes, or a stored
  format changes so that an older version cannot read it. This includes bug
  fixes that do so.
- Raise `PATCH` for everything else, including other bug fixes and additions
  that leave existing behavior alone.

Changes collect under `Unreleased` in [CHANGELOG.md](CHANGELOG.md) and are
released together, normally at most once every two weeks. A fix for data loss
or a security problem does not wait.

Plans are named by what they deliver, not by a future version number. There is
no target for `1.0.0`: Riltra stays on `0.y.z` until the owner decides to promise
long-term compatibility.

## Pull request checklist

Use the [pull request checklist](.github/pull_request_template.md) when preparing
a change.

For a bug report or feature request, use the repository's issue forms. Report
security vulnerabilities through the private channel in [SECURITY.md](SECURITY.md),
not as a public issue.
