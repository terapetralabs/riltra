# Changelog

All notable changes to Riltra are recorded here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0, the [stability notes](README.md#stability-pre-10) say what stays fixed within `0.10.x`.

## [Unreleased]

## [0.10.0] - 2027-01-02

The date is the publication target.

### Security

- A `.riltraignore` saved as UTF-16 was ignored as a whole without a message,
  and in one saved as UTF-8 with a byte-order mark the first rule was ignored,
  so paths it excludes were indexed. UTF-16 with a byte-order mark and UTF-8
  with one now apply; UTF-16 without a mark is refused as not text. An ignore
  file that cannot be applied for any other reason, such as one over 1 MiB or a
  link that leads out of the repository, now stops `index`, `scan`, `grep`,
  `docs scan`, `callers`, `callees`, `trace`, `impact`, `context`, `packet` and
  `semantic setup` with a message. `scan --path` and `docs scan --path` do not
  apply ignore rules. After the update, rebuild the index with
  `riltra index --repo <name>`. Until that rebuild succeeds, `search`, `query`
  and other answers from an index built earlier can still include the excluded
  paths.
- A rule in `.riltraignore` that starts with `/` or contains a backslash never
  matched, so the paths it names were indexed. Such a file is now refused with
  the line number; write the rule as `gen/`.
- A rule in `.riltraignore` with a wildcard, such as `*.env`, or with an empty,
  `.` or `..` path part, such as `gen//`, was accepted without a message but did
  not exclude the paths it was meant to, so they were indexed. Such a file is
  now refused with the line number; list each path instead. One leading `./` is
  still allowed. A name that really contains `*` or `?` can no longer be listed;
  exclude its parent folder. Other rules that match no file or folder, for
  example because of upper and lower case, are now noted by `index`, `grep`,
  `doctor` and `repo status`. If your file had such a rule, correct it and
  rebuild the index as described above.

### Fixed

- `search --occurrences`, and `riltra_code_search` with `occurrences`, returned
  the first page again for an offset of 2^63 or more. Such a page is now empty.

## [0.9.0] - 2027-01-02

The date is the publication target.

### Security

- Versions up to 0.8.0 followed Git metadata that leads outside the registered
  folder. A folder whose `.git` points to another repository on the same machine
  could make `changes`, `checks` and `repo status`, and the matching MCP tools,
  show that repository's HEAD commit, branch, file paths and definition names.
  Riltra now refuses such Git data until you approve it. Until you update, do not
  register a folder that came with its own `.git` from a source you do not trust.

### Changed

- Git data outside the registered root is read only after you approve it once:
  `riltra init --repo <path> --name <name> --allow-external-git`. This concerns,
  for example, `git init --separate-git-dir` and `git clone --shared`. Linked
  worktrees and submodules need no approval when the outside Git directory itself
  ties them to the root; an object store elsewhere that they borrow from still does.
  The MCP tools say that Git data is refused, and only the CLI names the locations.
  A repository registered earlier with such a layout needs the approval once after
  the update; until then `changes` and `checks` refuse, `repo status` and `doctor`
  exit 3, and index freshness is `unknown`. Scans, text search and the index itself
  keep working. An older Riltra that saves the registry drops the approval, so it is
  asked for again.
- `init` prints a note when it cannot read a repository's Git data.
- Git-based commands can be slower in a repository with very many folders of
  branch names, because each call checks them for links that lead outside.

### Known limitations

- The locations of Git data are checked before the Git commands that produce an
  answer, not again while they run. Submodules inside the repository are not
  checked; only whether they changed is reported. See
  [SECURITY.md](SECURITY.md#scope-notes).

## [0.8.0] - 2026-12-31

The date is the publication target.

### Added

- Each release archive carries a CycloneDX SBOM of its own target instead of one
  list for the whole lock file, and the same file is published beside the archive.
- Release archives and their SBOMs get GitHub attestations. Check a download with
  `gh attestation verify <archive> -R terapetralabs/riltra`, and add
  `--predicate-type https://cyclonedx.org/bom` for the SBOM.

### Changed

- Source files are read through a handle of the registered root, one path
  component at a time, so a link or junction met on the way is not followed.
- On Windows, a file system that gives no file identity is refused, except FAT,
  FAT32 and exFAT.
- Reading can be slower, because each open now walks its parent directories.
- An index built while a directory could not be listed is no longer `fresh`.
- `knowledge export --out` refuses a path that already exists, as `knowledge
  backup` does. Remove the old file or choose a new name to export again.
  It also refuses a path inside the knowledge store folder.

### Fixed

- `knowledge export --out` could overwrite any file, including a source file or
  the knowledge store itself.
- Simultaneous `init` or `start` runs could each report success while some
  registrations were lost. They now take turns on `registry.json.lock`.
- An interrupted save could leave a corrupt `registry.json`. The registry is now
  written to a temporary file and renamed into place.

### Known limitations

- A repository is registered by its path, not by the identity of its folder. A
  folder replaced by another at the same path is read without registering again.
- Git and repository configuration are read through the repository's path, not
  through the directory handle used to read source files. See
  [SECURITY.md](SECURITY.md#scope-notes).
- The macOS archive declares macOS 10.12 as its minimum; it has not been run on
  10.12.

## [0.7.0] - 2026-12-25

The date is the publication target.

### Added

- The MCP tool `riltra_project_map` accepts `flows: false` for a caller that does
  not show the static flows. The map is then quicker, and the report records the
  flows as `not_requested`.

### Changed

- The area map now counts every stored edge instead of the first 50,000 rows, so
  links and hubs of a large repository are complete. `bounds.edges_read` is gone
  from the report, and the `edges` / `item_limit` omission no longer occurs.

### Fixed

- The area map now links calls into other files when the semantic provider
  gives its definitions no display name (seen with scip-python). Before, those
  callees were counted as unattributed and no link was drawn.
  `callers`, `impact`, `trace` and query expansion share the same lookup and
  can now join those functions too. On a large repository `impact` and `trace`
  then have more to walk and can stop at their time limit; the answer says so.

### Upgrading

- Queries requiring a current relationship graph refuse indexes certified under
  the previous proof revision until relationships are rebuilt or validated. Run
  `riltra index --repo <name> --full`, or successfully import a compatible SCIP
  index with `riltra semantic import --repo <name> --scip <file>` as applicable.
  The current proof revision is `item5-k1-identity-4`; this is not a schema or
  parser version change.

## [0.6.0] - 2026-12-24

The date is the publication target.

### Added

- `riltra mcp --vault-ui`: note writing for a desktop app, where a person
  saves. `riltra_ui_note_create` and `riltra_ui_note_update` write in all three
  zones, `riltra_ui_note_move` moves the note the person saw (the CLI promotion
  rules apply), and `riltra_ui_vault_init` creates the first vault. Update and
  move are refused when the note changed since it was read. No tool deletes a
  note. Saved notes are recorded as written by a human, and an `origin: agent`
  line in them becomes `origin: human`. The option marks a path, not an
  identity: do not put it in an agent's configuration. It cannot be combined
  with `--vault-write`.
- Note history: `riltra vault history <note>` and the read tool
  `riltra_note_history` list what happened to a note, newest first, across its
  moves. The record keeps fingerprints, not old text. `--all-tools` now lists
  twenty-eight tools; the default nine are unchanged.

### Changed

- Vault refusal messages say in plain words what to do, such as which
  requirements a promotion still lacks. Error codes and `items` are unchanged.
- `projects` and `anchors` are also read as `[a, b]` and as `- item` lines.
  Before, the brackets stayed part of the names, and a property block with
  `- item` lines was unreadable.
- `vault init` and `vault restore` run one at a time per Riltra home; a second
  one that cannot get its turn answers `vault_busy`.

### Security

- Git commands that Riltra starts can no longer fetch. In a partial clone,
  reading a missing object could contact the remote.

## [0.5.0] - 2026-12-20

The date is the publication target.

### Added

- A Markdown vault with `Scratch`, `Workspace` and `Wiki` zones:
  `riltra vault` (init, read, search, links, create, update, move, delete,
  backup, verify, restore) and an append-only record of who wrote what. `list`
  and `search` are paged (`--limit`, `--offset`).
- MCP: five read tools for notes under `--all-tools` (twenty-seven tools in
  total), and `riltra mcp --vault-write`, which lists those read tools too and adds creating
  and updating the agent's
  own Scratch notes. The default nine core tools are unchanged.
- `vault status` and `riltra_vault_status` list `projects` (`name`, `notes`)
  from the notes in the zones, with `projects_total`.

### Changed

- `sha2` is now part of every build.

## [0.4.7] - 2026-12-16

The date is the publication target.

### Fixed

- Index freshness checks now read source files in parallel. Freshness labels and
  output formats remain unchanged.

## [0.4.6] - 2026-12-14

The date is the publication target.

### Fixed

- When Git is unavailable, index status now explains how to restore it and
  provides `git --version` for a manual check. Freshness remains `unknown` or
  `stale` as reported; an index rebuild is not suggested while Git is missing.

## [0.4.5] - 2026-12-13

The date is the publication target.

### Fixed

- Relationship queries opened from a search result resolve a semantic caller
  at the start of a syntax definition. When callee identities are ambiguous,
  packets retain source and context while marking callees unavailable and their
  total unknown. Individual identities in ambiguity diagnostics are bounded;
  the number of identities remains unbounded and may exceed a response budget.
- MCP repository status for a newer index schema now includes manual guidance
  to use a compatible build without reindexing. When Git cannot verify a repository that claims a Git
  worktree, freshness includes the Git limitation instead of inferring a changed
  HEAD or branch. A snapshot
  indexed from a dirty worktree remains `stale` if Git is unavailable, but this
  condition alone does not suggest rebuilding. `checks` reports unknown index
  freshness as a coverage limit and avoids the same unsupported rebuild advice;
  its CLI exits with an error when Git cannot be executed.

## [0.4.4] - 2026-12-12

The date is the publication target.

### Added

- Index repair guidance now comes from the core. `index status` and the
  `index_status` member of `riltra_repo_status` end with a `repair` member
  (`null`, or `condition`, `message` and the exact `command`). The next actions
  of `riltra_project_overview` and `riltra_project_map` gain optional
  `condition` and `command`, and the MCP errors `schema_outdated`,
  `schema_ahead` and `concept_not_built` gain `condition` and `command`. A newer
  schema names its condition and offers no command. Existing members and message
  text are unchanged. A `stale` verdict whose only reason is `dirty` names no
  repair, because a rebuild does not clear it. See "Index repair guidance" in the
  capabilities guide.

### Fixed

- In `map --format markdown`, a flow's trace command stays in one code span when
  a file path or repository name contains a backtick.

## [0.4.3] - 2026-12-11

The date is the publication target.

### Security

- Commands that Riltra suggests you run now quote repository names and file
  paths correctly as shell arguments. Versions up to 0.4.2 could print a command
  that, run in PowerShell, executed text taken from a file name or a repository
  name, because the quoting did not cover every character PowerShell reads as a
  single quote. `docs scan` and a few error and action messages did not quote the
  repository name at all; that part is not specific to PowerShell. Riltra itself
  never runs these commands. Until you update, read a printed command before you,
  or an agent, run it for a repository you do not trust.
- This fix covers the command text, not how a Markdown viewer displays it: in
  `map --format markdown`, a path that contains a backtick can split the rendered
  code span. Copy such a command from the raw output.

## [0.4.2] - 2026-12-10

The date is the publication target.

### Security

- The `git status` behind the repository fingerprint no longer runs
  repository-configured filter drivers (clean, process). Versions up to 0.4.1
  could run such a command from a repository they were only inspecting. In a
  repository that uses a filter (for example Git LFS), a file that was only
  touched can now read as dirty.

### Fixed

- `changes` and `checks` (CLI and MCP) no longer rewrite or lock the
  repository's git index when the work tree is dirty, and no longer run its
  `post-index-change` hook. They read a private copy of the index instead.

### Changed

- `changes` and `checks` on a large change start far fewer `git` processes:
  file contents and diffs are read in batches, and `checks` reads the index
  freshness once instead of once per walked definition. Output is the same,
  with two exceptions in `checks`: in a repository with a filter driver, a
  caller walk now uses the same filter-free freshness verdict as the report
  header, so a touched filtered file can mark walk results stale where they
  read as fresh before; and a walk that hit the total time limit on a slow
  machine can now finish.

## [0.4.1] - 2026-12-09

The date is the publication target.

### Fixed

- The watcher emits one `busy` event per observed retry episode instead of
  repeating it on each retry. This is not a general performance improvement.
- Java receiver-qualified calls use the terminal method name for heuristic
  candidates. Go and Java cross-file retrieval remains limited, and ambiguous
  `POTENTIAL_CALL` candidates can include unrelated calls.
- LSP notifications no longer reset the response-wait timeout.
- LSP responses without either a result or an error are reported as provider
  failures instead of valid empty answers.
- MCP graph and context queries now classify ambiguous anchor errors as
  `invalid_input` rather than `store_error`, restoring the existing error contract.

### Security

- Updated `serde_json` from 1.0.154 to 1.0.157 for RUSTSEC-2026-0649 and
  RUSTSEC-2026-0650, both patched in 1.0.157.

### Upgrading

- Queries requiring a current relationship graph refuse indexes certified under
  the previous proof revision until relationships are rebuilt or validated. Run
  `riltra index --repo <name> --full`, or successfully import a compatible SCIP
  index with `riltra semantic import --repo <name> --scip <file>` as applicable.
  The current proof revision is
  `item5-k1-identity-3`; this is not a schema or parser version change.
  Existing knowledge bindings are not automatically migrated or rebound; see
  [binding compatibility](docs/riltra-binding-compatibility.md).
- Regression coverage was expanded for supported language syntax, semantic
  ranges, ambiguous identities and import rollback. It does not establish
  universal semantic correctness or general durability or concurrency guarantees.
  The LSP deadline covers response waits; cancellation is best effort. Real
  provider evidence is mixed and installed-client connectivity is unverified.

## [0.4.0] - 2026-12-05

### Added

- `riltra mcp --compact` (opt-in): a successful `riltra_code_grep` answers with one plain-text
  block and no `structuredContent`. It carries the same files, hits, companions, labels,
  freshness and completeness fields as the JSON document, and leaves out `totals.bytes_read` and
  `in_reason` equal to `indexed`. A call whose text would exceed the 64 KiB response budget (many
  C1 controls or line separators) is answered with the JSON document instead. Errors, other tools,
  the CLI and the default MCP answers are unchanged.

### Changed

- `riltra search` and `riltra_code_search` order their results by name before `offset` and
  `limit` apply: a name equal to the query, then equal ignoring ASCII case, then other matches;
  within each, files outside tests first; then the previous order (prefix matches before other
  substring matches, each by path and position). The set of results, `total` and the shape of the
  answer are unchanged. A reader that relied on path order sees different pages.
- **Re-import SCIP indexes after upgrading.** Graph queries on an index built by an older binary
  are refused until `riltra index` runs again. After that, an import made by an older binary
  proves nothing: no `CALLS` and no `Exact` references come from it (`identity-unchecked`) until
  `riltra semantic import` runs again, which for a large repository can take minutes.
  An upgrade from the published v0.3.0 binary to the master that preceded the 0.4.0 version
  change passed on a small Windows x64 fixture. The released 0.4.0 binary was not part of that
  test, and it does not establish compatibility for every repository or complete graph coverage.
- The parser version changed from 14 to 15, so the first `riltra index` after upgrading rebuilds
  in full. The code-index schema stays 6.
- Code-index writers can add a SCIP source-verification index to schema-6 databases. This can
  increase database and write-ahead log storage. Read-only MCP requests can use the existing
  schema-6 layout without creating the index.
- Internal optimizations, with no intended change to documented behavior and no performance
  claim: snapshot edge queries and resolved syntax edge deletion, SCIP import (terminal
  resolution, external classification, outbound alias selection), SCIP source verification,
  memoized caller identities for semantic queries, provider coverage path collection, map
  attribution, and caller-companion selection for `grep`. Output is not claimed to be identical
  to 0.3.0; the changes listed under Changed and Fixed are the intended differences.

### Fixed

- Stored SCIP `semantic query` now interprets input columns as UTF-8 byte
  columns in decoded source, regardless of the producer's occurrence encoding.
  It refuses changed, missing, or unreadable anchor source rather than selecting
  from mismatched stored positions. Unrelated repository changes can still make
  an otherwise valid answer `Stale`.
- Search now reports an error when a matching candidate cannot be read instead
  of silently omitting it. If the full-text query itself is unavailable, the
  substring pass can still answer.
- A Rust turbofish call (`row.get::<_, i64>(0)`, `parse::<u32>()`) was recorded under its type
  argument list, so `callers` of `get` or `parse` did not list it and a SCIP import could not
  prove it; a reference to a type inside the arguments could instead stand as the callee. The
  call is now recorded under the called name, and a type argument is only a reference. Candidate
  lists for functions named like a common generic method (`get`, `collect`, `parse`) get longer,
  mostly with calls a SCIP import labels `external`; a plain `f::<T>()` is no longer reported as
  `dynamic`. The parser version changed, so the next `riltra index` rebuilds in full and keeps
  the SCIP imports it already checked.
- A SCIP symbol string that names more than one definition (some producers give same-named items
  in different crates of one package the same string) is no longer treated as one symbol. Calls to
  it were reported as `CALLS` with precision `Exact`, also from callers of the other definition.
  Now the call stays a `POTENTIAL_CALL` with the reason `ambiguous:N`, references to it are
  `Heuristic`, an ambiguous owner keeps its syntax identity, an anchor on such a definition is
  answered by syntax, and an anchor on a reference to it and `semantic query` are refused. The
  list is counted over the whole imported file, so reindexing a changed file cannot make a symbol
  look unique again. Knowledge bindings that stored such a symbol stay stored but no longer match.
  Known limits of the syntax answer are listed in the
  [capabilities guide](docs/guide/capabilities.md#known-limitations): candidates come from the
  file and its importers only (not, for example, from `#[path]` modules), and on a large
  repository `impact` can run out of time before it lists them.
- With a SCIP import whose producer gives a module a definition as wide as its file, an anchor at
  the start of a definition (the position `search` returns and a name selector uses) answered for
  the module. It now answers for the definition: by its own identity when exactly one definition
  occurrence stands on the identifier it declares, else by syntax (`semantic query` refuses). This
  applies to `callers`, `callees`, `trace`, `impact`, `context`, `packet`, `knowledge bind`,
  `docs scan`/`ingest` and `semantic query`; stored edges are unchanged. A `--symbol` naming the module at such a position is refused. A knowledge binding
  made there by an older binary holds the module identity and no longer matches the definition;
  it can be bound again with the steps in the next entry.
- A definition's identity is no longer taken from another item that only shares its name. When the
  producer recorded no occurrence on a definition's identifier, `docs scan`/`ingest` (in 0.3.0 as
  well) took a local variable or nested item of the same name inside it. **Legacy bindings stay
  stored and are not automatically migrated or rebound.** Before recovery, keep a knowledge backup;
  binding exports are tied to the canonical repository path and name. See
  [code binding compatibility](docs/riltra-binding-compatibility.md). To check and re-bind one:
  1. `riltra knowledge export --repo <name>`. In the `code_binding` lines with `anchor_kind`
     `semantic`, compare `symbol_uri` with the definition at that position (bindings made by
     `docs ingest` have a `provenance` starting with `docs-ingest:`). Note `path`, `cursor_line`,
     `cursor_col`, `record_id`, `record_revision`, `relation`, `author`, `rationale` and
     `provenance`. The export has no binding id.
  2. `riltra knowledge at --repo <name> --path <path> --line <cursor_line> --col <cursor_col>`,
     and take the `binding_id` of the binding with that record, relation and symbol.
  3. `riltra knowledge unbind --repo <name> --binding <binding_id> --input -`, with
     `{"author":"…","reason":"…"}` on standard input.
  4. `riltra knowledge bind --repo <name> --path <path> --line <line> --col <col> --input -` at
     the definition's current position, with this object on standard input (`N` is the exported
     revision), then inspect the returned binding identity, anchor kind and precision:
     `{"record_id":"…","record_revision":N,"relation":"…","author":"…","rationale":"…","provenance":"…"}`

  Limits: `knowledge at` also finds a binding by its stored position, so `linked` alone does not
  establish a correct semantic identity. Inspect each binding's symbol identity, anchor kind,
  precision and retracted status. `bind` refuses the same record revision and relation on the
  same span of unchanged source as `duplicate code binding`, even after `unbind`.
  Recovery of a module-identity binding has historical evidence. In the Windows x64 upgrade
  fixture, recovery also succeeded for a same-name local binding and an ambiguous-symbol binding:
  both replacements used heuristic syntax-fallback anchors with null symbol URIs and different byte
  spans from the originals. Recovery is not guaranteed for every legacy binding.
- `semantic query` no longer answers from the first of several occurrences at one place. Two
  symbols there, or one symbol from two imports, are refused as the graph commands refuse them.

## [0.3.0] - 2026-11-26

### Added

- `riltra grep` and the MCP tool `riltra_code_grep`: text search in the repository's files that
  names the definition enclosing each hit when the file matches the index (otherwise `in` is
  `null` and `in_reason` says why). Literal text by default; `--regex` and `--ignore-case`
  change the match, and `--path` limits the files searched. Files under common dependency and
  build folders (`node_modules`, `vendor`, `target`, `dist`, `build`, `.venv`, `venv`,
  `__pycache__`, `third_party`) are read and ranked last; they are never skipped by name, but
  the read budget can end the search before it reaches them.
- Companion files for a grep hit, each with an evidence label: `name-pair` (same base name,
  `path-convention`), `importer` (`import-text-match`: a file whose indexed import text names the
  hit's file, a guess from text and never a proven import), and `caller` (`CALLS` or
  `POTENTIAL_CALL`). Companions are named for the first five files of the answer only, at most
  three per kind; test files are excluded. The grep document carries `caller_gaps`: why an
  attempted caller lookup could not run (graph proof not current, definition not resolved), or
  `[]` when none.
- MCP server instructions: the server tells the client which tool answers which kind of question.
- `riltra mcp --all-tools`: lists every MCP tool, not only the core set.
- A macOS ARM64 check and package workflow (`macos-arm64.yml`). It runs on push to `master` and
  by hand, and keeps its archive as a workflow artifact only. It is not a release, and the
  installers still refuse macOS ARM64.

### Changed

- MCP `tools/list` shows nine core tools by default. The other tools stay callable by name;
  `riltra mcp --all-tools` lists all of them.
- MCP tool descriptions are rewritten. `riltra_health` lists the core tools.
- The release-candidate package and acceptance jobs run on pinned runner images.
- The release-candidate workflow runs the installer acceptance suite (`acceptance` job) on each
  archive it builds.

### Upgrading

- No reindex is needed after upgrading from `0.2.1`: the code-index schema, the parser version
  and the knowledge store are unchanged.
- The MCP server exposes twenty-two tools, and nine of them are listed by default. Agent
  instructions that rely on an unlisted tool need `riltra mcp --all-tools`.

## [0.2.1] - 2026-11-25

### Added

- `riltra_code_search` and CLI `search`: an empty result now carries an `empty` object that names
  what was searched (`definition-names`, prefix or substring match), the shape of the query
  (`identifier` or `text`), and where to look next (`query`, `text-search`). A non-empty result
  is unchanged.

### Changed

- MCP tools: `repo` is optional when exactly one repository is registered. A call that omits
  `repo` or passes an empty string uses that repository; with none registered it answers
  `not_registered`, with several it answers `invalid_input` naming them, and an unreadable
  registry answers `store_error`. A call with a non-empty `repo` behaves as before and does not
  read the registry first. The CLI still requires `--repo`.

### Upgrading

- No reindex is needed after upgrading from `0.2.0`: the code-index schema, the parser version
  and the knowledge store are unchanged.
- The MCP server still exposes twenty-one tools.

## [0.2.0] - 2026-11-22

### Added

- `docs scan` and `docs ingest` (CLI), and MCP tool `riltra_docs_scan`: link local Markdown
  sections to indexed definitions. `docs scan` is one read-only JSON document of the sections,
  the explicit links with their status, the proposed bindings (`state: proposed`), and the records
  that already cite each document with their freshness; it creates no index or store. `docs ingest`
  reads items the user reviewed and writes candidate records and their code bindings, all
  `Unverified`, in one transaction per item; it is CLI only. See
  [capabilities](docs/guide/capabilities.md#documents-linked-to-code).

- `checks` (CLI) and MCP tool `riltra_change_checks`: test candidates and coverage limits
  for one git change, as one read-only JSON document. Each candidate and each reason carries
  its basis (`proven-edge`, `unproven-edge`, `name-candidate`, `path-convention`), and quoted
  instructions from the repository's instruction files are marked `explicit-instruction`.
  It lists the coverage limits that bound the answer, such as a stale index, a withheld graph
  proof, or files riltra does not parse. Riltra runs no test, and an empty list does not mean
  no test is needed. The index is opened read-only and nothing is created or migrated; with no
  index the answer names `no-index`. See [capabilities](docs/guide/capabilities.md#change-checks-read-only).

- `map` (CLI) and MCP tool `riltra_project_map`: a read-only area map of one indexed
  snapshot. It groups files by directory and lists entry points, hubs, proven links
  between areas, name-match candidates and up to three bounded static flows, with the
  database revision, the named bounds and omission counts. It reads the code index through
  the read-only path and creates and migrates nothing; SQLite may create `-wal`/`-shm`
  sidecars beside an existing index. See [capabilities](docs/guide/capabilities.md#area-map-read-only).

- `watch` (CLI only): opt-in polling process that rebuilds the code index through the same
  incremental `index` after source, ignore, config, HEAD or branch changes, with one JSON event
  per line (`started`, `built`, `failed`, `busy`, `stopped`). One watcher per index; a
  contending rebuild or import reports `index-busy:`. It never runs project builds, language
  servers, SCIP imports or semantic providers, and there is no MCP tool for it. See
  [capabilities](docs/guide/capabilities.md#automatic-index-updates-opt-in).

- `start` and `overview` (CLI) and MCP tool `riltra_project_overview`: guided project
  orientation. `overview --repo <name>` and the MCP tool print a read-only summary from bounded
  index and document evidence (freshness and reasons, languages, source directories,
  build and test documents, candidate entry points, definitions). `start` is an interactive
  wizard: registration and indexing each need a separate default-no approval, and a selected
  definition becomes a packet without typing coordinates. With `--json` or without a terminal,
  `start` only prints the overview. See the [agent setup guide](docs/guide/agent-setup.md#guided-first-use).

- `packet` (CLI) and MCP tool `riltra_code_packet`: one to five explicitly selected anchors
  (position or name selectors) resolved on one pinned snapshot, with per-anchor outcomes,
  explicit knowledge bindings and bounded source snippets under one response-byte budget
  (`max_bytes` 32768 by default). Ambiguous names are never chosen automatically, and packet runs
  no lexical or semantic knowledge retrieval. Packet response schema 1 is separate from the
  database schemas. See [capabilities](docs/guide/capabilities.md#selected-anchor-packets).

- `agent-block` (CLI): prints the Markdown instruction block for an agent's instruction file
  (`AGENTS.md` or `CLAUDE.md`), naming the graph tools and when to call them. It is plain
  Markdown text, not JSON, like `--help` and `--version`. It takes no arguments, reads no
  registry or index, writes no file and makes no network call. See the
  [agent setup guide](docs/guide/agent-setup.md).

- `query` (CLI) and MCP tool `riltra_code_query`: lexical concept search. It ranks
  indexed definitions for a free text by BM25 over the concept index (names, paths and doc
  comments), read-only and with no schema change. It is lexical only by default (opt-in
  expansion is the next entry): no semantic matching, no printed score. Limits and rules are in
  [capabilities](docs/guide/capabilities.md#search-relationships-and-freshness).

- `query --expand` (CLI) and `expand: true` (MCP `riltra_code_query`): opt-in expansion of
  the lexical results by one hop along proven `CALLS` edges, under an `expansion` object with
  five statuses and named reasons. Without the flag the output is unchanged. It needs a SCIP
  import, adds rows labelled `Unverified` only, and is capped at five added rows per seed and
  25 in total. Expansion is implemented and tested on fixtures; its effect on ranking is not
  measured. See the [agent setup guide](docs/guide/agent-setup.md#opt-in-expansion).

- `semantic setup --repo <name> [--lsp-server <abs-path>]` (CLI): prints a read-only provider
  setup report as JSON, one entry per language in the repository. It installs and runs no
  provider or language server; its only subprocess is the read-only git check that
  `index status` also runs. It does not create or migrate the index and changes no schema. See
  [capabilities](docs/guide/capabilities.md#semantic-provider-setup-read-only).

- `context` (CLI and MCP `riltra_context`) appends four read-only sections: `containment`
  (enclosing scopes and direct members), `heritage` (declared supertypes, name-matched
  implementations and subtypes), `imports` (file imports and importers, with an unresolved
  count) and `callees` (the `callees` edges). They are always present, read on the same pinned
  snapshot as the graph, and limited per list by `--limit` and by `--max-bytes`. Limits are in
  [capabilities](docs/guide/capabilities.md#context-fact-sections).

- `riltra changes` and the MCP tool `riltra_code_changes`: the definitions a git change
  touches (scopes unstaged, staged, all, compare), from a live parse of Python,
  JavaScript, TypeScript, Rust, C, C++, Go and Java files, with caller counts as
  the index holds them. A C++ data member is listed without a caller count.
- Syntax facts for Go (`.go`) and Java (`.java`): definitions, imports and
  call candidates. Syntax-only; calls stay `POTENTIAL_CALL` and no SCIP or
  language-server evidence is claimed.
- Opt-in `--progress` flag for `scan` and `index`: prints live progress lines
  (files parsed and elapsed seconds) to stderr only. The JSON on stdout is
  unchanged, and the flag is off by default.
- By-name anchors for `callers`, `callees`, `trace`, `impact` and `context`:
  `--target <name>` with optional `--in` and `--kind` (MCP: `target`, `in`,
  `kind`). The MCP graph and context tools no longer require `path`, `line`
  and `col` in their schema when `target` is given. Ambiguous and unknown
  names answer a document (`ambiguous`, `not-found`, `no-index`) instead of
  guessing. `--kind` takes the kind as stored per language (Python functions
  and methods are `function`; Go, JavaScript, TypeScript and Java methods are
  `method`).

- `impact --summary` and `--include-tests` (MCP: `summary`, `include_tests`) add a counted summary of the impact traversal: totals by distance and basis, distinct dependent files, and a labelled test-path heuristic. The summary describes this traversal, `--limit` also caps candidates per node (so a small limit can lower the counts; `candidates_complete: false` says so), and `paths` is never filtered. `summary.verdict` and `summary.unresolved` are copied from the document, so they can differ with `--offset` or `--limit` (the counts do not depend on `--offset`); `candidates_complete` is also false after a path or edge budget stop, not only after the candidate cap.

- `riltra index` stores heritage (supertypes), containment (nearest enclosing
  container) and doc-comment facts, and a concept-search word table (identifier
  words, path words and doc text of every symbol). No command or tool reports
  them yet and `scan` output is unchanged. Scope and limits are in
  [capabilities](docs/guide/capabilities.md#structure-and-documentation-facts):
  names are lookup keys only and nothing is resolved; a C++ pack expansion base
  (`Bs...`) is recorded as written and, like any base that is not a name
  (`bases[0]`, `123`), has no lookup name.

### Changed

- A `packet` or `context` name selector (`target`, also on the MCP tool `riltra_context`) now also
  lists the bindings on the definition's SCIP name occurrence, such as those written by
  `docs ingest`, when the ownership proof used by `docs scan` and `docs ingest` establishes that
  occurrence. It is never a name match; an unproven definition lists what it listed before.
  Position selectors and `knowledge at` are unchanged, and no JSON key changes.
- `knowledge at`, `riltra_knowledge_at_anchor`, `context` and `packet` gain an appended `record_evidence` key (`total`, `fresh`, `stale`, `unresolved`) that counts the evidence rows of the bound record revision. It is read-only and does not change any existing key. The `knowledge bind` write response does not carry it.
- The code-index schema is now 6 and `PARSER_VERSION` is 14. After upgrading,
  every code-index read answers `schema_outdated` until `riltra index` is run,
  and `riltra changes` keeps its symbols but reports caller counts as
  unavailable until then. The knowledge store is a separate database and is
  not affected.
- `impact` now lists name-matched callers as paths with `basis: "candidate-name"`, without following them further. Each impact path gains a `basis` key (`proven`, `unproven` or `candidate-name`), and the answer gains a `candidates` object. The verdict is unchanged and stays `UNKNOWN` while a candidate path exists; `completeness` counts and `visits.edges` include the candidate paths and rows.
- `callers`, `callees`, `trace`, `impact` and `context` add `candidates` and `candidate_scope` to each `POTENTIAL_CALL` edge: the count of name-matched function and method definitions (declarations included) and their place relative to the caller (`same-file`, `imported-file`, `other-file`, `none`). `imported-file` is a file-level link, not a resolution. In the CLI output of `callers`, `callees`, `trace` and `impact` they are the last two keys of the edge object; `context` and the MCP tools sort their keys, so the two keys sit in sorted order there. Derived at read time; no schema or parser change, and the edge is not promoted to `CALLS`.

### Fixed

- A C or C++ `#include "name"` no longer matches a JavaScript or TypeScript file
  (`name.ts`, `name.js`, `name/index.js`) as an imported file. The include
  matches only a file of exactly the name it writes. This also removes such a
  file from the `imported-file` candidate scope of a call edge.

- Syntax calibration against hand-written fixtures: Rust enums, traits, trait
  method signatures and type aliases; C and C++ enums and typedefs; C++ `using`
  aliases; and TypeScript enums, type aliases and abstract classes are now
  extracted as definitions. A bare `struct X *p;` or forward declaration
  (`class X;`) is no longer reported as a definition. Rust
  `extern` function signatures are now function definitions. `PARSER_VERSION` is now
  11 (Go and Java were 9 and 10), so existing indexes rebuild.
- JavaScript and TypeScript `function*` declarations are extracted as function
  definitions.
- JavaScript and TypeScript names bound to a function expression
  (`const f = () => {}`, `const f = function () {}`, class fields such as
  `m = () => {}`) are now definitions. Calls inside them stay without a named
  owner: an anonymous callable has no persisted named owner. `PARSER_VERSION`
  is now 12.

- C and C++ `class EXPORT Name {...}` and `struct EXPORT Name {...}` (an unknown
  macro between the keyword and the name) are now class and struct definitions;
  they were reported as a function named after the class. `PARSER_VERSION` is
  now 13. Member functions with bodies of such a class are recorded as plain
  functions; data members and member declarations are not recorded. A macro
  with arguments (`class API(1) Name`) still fails to parse and is still
  reported as a function. A macro that hides a parameter list can be read as a
  struct.

### Known behaviour of the new definition kinds

- `callers` anchored on a type, enum or trait now resolves and lists heuristic
  `POTENTIAL_CALL` edges whose name matches (for example a TypeScript `type Foo`
  beside a function `Foo`, or a C++ functional cast `V(3)` for `using V = int`).
  `impact` and `trace` on such an anchor return nothing.
- A Rust trait method signature and its impl in the same file are two
  candidates, so calls can be labelled `ambiguous:2` instead of `dynamic`. Edge
  counts do not change.
- Existing knowledge bindings made at a bare `struct X *p;` or forward
  declaration, or inside `typedef struct X {...} X;`, can read as unresolved
  after the reindex because the definition they anchored on changed or moved.

### Upgrading

- Run `riltra index --repo <name>` for each indexed repository after upgrading from
  `0.2.0-rc.1` or `0.1.0`. The code-index schema is 6 and the parser version is 14; until
  the rebuild, code-index reads answer `schema_outdated` (see the Changed entry above).
- The knowledge store (`knowledge/<repo>.db`) is a separate database. Upgrading does not
  delete, rebuild or migrate it as part of `riltra index`.
- The MCP server exposes twenty-one tools: twenty read-only and one provider-backed
  (`riltra_code_semantic`).
- The semantic-knowledge feature is optional and is not included in the default release package.

## [0.2.0-rc.1] - 2026-11-10

### Added

- A `context` CLI and MCP query that composes bounded code graph and impact
  results with explicit knowledge bindings and optional lexical or local
  semantic matches. It keeps unlinked relevance matches separate from explicit
  bindings.
- Opt-in local semantic knowledge search with explicit vector build, status,
  and clear commands and an FTS5 fallback when the derived index or assets are
  unavailable. Official packages remain core-only.
- A manual workflow, `installer-phase-b`, that downloads the assets of a published release and runs the installer checks on them on hosted Windows, Linux and macOS x64 runners ([workflow](.github/workflows/installer-phase-b.yml)).

### Changed

- Python caller queries can include candidates for simple aliased imports. These remain heuristic, unverified candidates and do not establish a binding.

### Evidence status

- [Workflow run 41797080889](https://github.com/terapetralabs/riltra/actions/runs/41797080889) completed successfully for the Phase B Ubuntu, Windows and macOS Intel x64 jobs. The archive download and verification, acceptance-test, and installer-download-path steps passed in those jobs. Conditional targets outside those runners were skipped; this does not establish ARM64 coverage or least-privilege Windows execution.

## [0.1.0] - 2026-11-04

First pre-release. The version number is already in the build. Native archives for Windows x64, Linux x64 and macOS Intel x64 are built by a manually started workflow ([release/README.md](release/README.md)).

### Added

- Repository registry and a read-only Git fingerprint (`init`, `repo list`, `repo status`), and `doctor` health checks.
- Deterministic JSON output with a fixed key order and exit codes `0`, `2` and `3`; an optional per-repository `.riltraignore`.
- Syntax facts with line, column and byte spans (definitions, imports, call candidates) for Python, JavaScript, TypeScript and TSX, Rust, C and C++. Other extensions are reported as unsupported, never guessed (`scan`).
- A durable SQLite code index with source digests, provenance, full-text symbol search and explicit fresh, stale or unknown freshness (`index`, `search`).
- Relationship queries `callers`, `callees`, `trace` and `impact`, labelled by evidence: syntax-only `POTENTIAL_CALL` candidates, source-checked `CALLS` edges from a semantic provider, and impact answers that stay `UNKNOWN` or `partial` unless proven. For C++, `search --occurrences` lists where an exact name occurs as a labelled census.
- Opt-in semantic providers: SCIP import (`semantic import`) and queries to a language server you name by absolute path (`semantic query --lsp-server`).
- A knowledge store of revisioned records per repository, code-anchor bindings (`knowledge bind`, `unbind`, `at`), deterministic export, backup, verification and fail-closed restore.
- An MCP server over local stdio (`riltra mcp`) with thirteen tools: twelve read-only and one provider-backed (`riltra_code_semantic`).
- Release packaging: archives, SHA-256 checksums, third-party notices, a software bill of materials, and user-level installers for Windows (PowerShell) and for Linux and macOS (shell) ([release/INSTALL.md](release/INSTALL.md)).

### Scope and limits of the evidence

- This release makes no general performance, accuracy, product-comparison or agent-benefit claim. Supported scope and known limitations are listed in the [README](README.md).
- C++ results remain candidates, and macOS CI coverage is x64 only ([Known limitations](README.md#known-limitations)).

[Unreleased]: https://github.com/terapetralabs/riltra/compare/v0.10.0...HEAD
[0.10.0]: https://github.com/terapetralabs/riltra/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/terapetralabs/riltra/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/terapetralabs/riltra/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/terapetralabs/riltra/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/terapetralabs/riltra/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/terapetralabs/riltra/compare/v0.4.7...v0.5.0
[0.4.7]: https://github.com/terapetralabs/riltra/compare/v0.4.6...v0.4.7
[0.4.6]: https://github.com/terapetralabs/riltra/compare/v0.4.5...v0.4.6
