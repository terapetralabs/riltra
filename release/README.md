# Release candidate packaging

How a Riltra release candidate is built, checked and verified. Nothing here
publishes a release, creates a tag or code-signs a binary: publishing a release
(for example `v0.3.0`, `v0.2.1`, `v0.2.0` and the `v0.1.0` pre-release), is a separate maintainer action.

## What the workflow does

`.github/workflows/release-candidate.yml` runs by hand (`workflow_dispatch`) or
for a `v*-rc*` tag, only from `master`, on Windows, Linux and macOS x64, and for each of them:

1. builds the release-profile binary with `cargo build --release --locked`;
2. checks the release documents against the locked dependency graph
   (`cargo run --locked --example release_docs -- --check`);
3. packages `riltra-<version>-<platform>.zip` (Windows) or `.tar.gz`, with a
   `.sha256` file (`release/package.sh`);
4. unpacks the archive in a scratch directory and runs the clean-install smoke
   on the shipped binary alone (`release/smoke.sh`);
5. keeps the archive, its checksum and its SBOM as a workflow artifact.

After installer acceptance, each archive gets a build provenance attestation and
an SBOM attestation, and a separate job verifies both. To check a downloaded
archive: `gh attestation verify <archive> -R terapetralabs/riltra`, and add
`--predicate-type https://cyclonedx.org/bom` for the SBOM.

The macOS runner is the x64 pool (see the comment in `ci.yml`); macOS ARM64 is
not covered here. `macos-arm64.yml` tests and packages it as a workflow artifact
only; it is not released.

For macOS x64 the workflow builds with `MACOSX_DEPLOYMENT_TARGET=10.12` and
packaging checks the binary architecture and encoded minimum OS with `lipo`
and `otool`. This metadata check does not establish that the binary runs on
macOS 10.12; that requires runtime testing on that OS.

Only `master` may start the workflow. A `guard` job (2026-10-26) refuses a
`workflow_dispatch` from any other branch, and a `v*-rc*` tag whose commit is not
an ancestor of `master`. `workflow_dispatch` also needs the workflow file on
`master`; until the file is merged there, dispatching it returns HTTP 404. The
workflow does not publish a release or create a tag.

## Reproduce locally

```bash
cargo fetch --locked                              # includes optional crates for full notices
cargo build --release --locked -p riltra
bash release/package.sh linux-x64 tar.gz        # or: windows-x64 zip, macos-x64 tar.gz
bash release/smoke.sh dist/riltra-*-linux-x64.tar.gz
sha256sum -c dist/riltra-*.sha256                # shasum -a 256 -c on macOS
```

## The generated documents

The `sbom.cdx.json` inside an archive, also written beside it as
`riltra-<version>-<platform>.cdx.json`, lists the normal dependency tree of the
default build for that target (`cargo tree -e normal`) and names the target.
Its limits: build and dev dependencies are left out; proc-macro crates are
listed although their code is not in the binary; the Rust standard library and
system libraries (the C runtime and other OS libraries) are linked but not
listed; a dependency edge between two listed crates may belong to a feature the
default build does not enable. Native code that a crate bundles is covered by
that crate's entry.

The committed `release/sbom.cdx.json` is a CycloneDX 1.5 document of the whole locked graph
(every package in `Cargo.lock`, for every platform and workspace feature, with
its license expression, crate checksum and dependency edges). For the two
optional crates that bundle separately licensed native code, it combines the
crate and bundled-code license expressions. It is a superset
of what the default core build links; optional packages are included for audit
and notice coverage. The committed copy is
`release/sbom.cdx.json`; `--check` fails when it no longer matches `Cargo.lock`
or when a package has no license or no checksum. After a dependency change:

```bash
cargo run --locked --example release_docs -- --out release   # rewrites the SBOM
```

Do not commit `release/THIRD_PARTY_LICENSES.txt`: it is regenerated into every
archive from the license and notice files that each published crate carries,
and a package whose crate carries none is named in the tool's output.

The `new_dependencies_are_audited_for_core_and_semantic_feature_graphs` test
checks core and `semantic-knowledge` Cargo trees separately, including the
active FastEmbed/ORT feature selection. It keeps the existing core license
expressions and separately reviews the optional graph's SPDX expressions and
the `option-ext` MPL-2.0 notice. All locked package rows are recorded in
`docs/licensing.md`.

The optional model/runtime layout, runtime manifest fields, and their trust
limits are documented in [`docs/semantic-inference.md`](../docs/semantic-inference.md).
Release and installer jobs fetch the locked dependency sources before
generating notices, so optional crates' license files are available even though
the shipped default binary does not link those crates. Fetching is packaging
tooling; it does not make application inference download a model or runtime.

## Gates

The [changelog](../CHANGELOG.md#020-rc1---2026-11-10) records the verified scope
and limits of the post-release workflow run (its "Evidence status" section).
