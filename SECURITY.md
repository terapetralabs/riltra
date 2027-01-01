# Security Policy

Riltra is local-first: its core performs no source uploads, no telemetry, and no
network calls. Repository inspection uses read-only Git plumbing and never
executes a repository's code.

Optional semantic providers are the exception. They are separate programs that
you configure explicitly, and Riltra never starts one by default:

- **SCIP import** reads an index file that you produce. The program that
  produced it is not part of Riltra; some indexers run a project's build
  scripts or procedural macros, so produce indexes only from source you trust.
- **Language server** (`semantic query --lsp-server`, and the MCP tool
  `riltra_code_semantic` through `RILTRA_LSP_SERVER`) starts the executable you
  name by absolute path. That server reads the repository, may write its own
  index cache, and may run project tools or access the network. While that tool
  is configured, the MCP server is not read-only as a whole. Riltra itself makes
  no network call through either path.

The MCP server can also write when you start it with `riltra mcp --vault-write`:
an agent can then create notes, and update its own, in the `Scratch` zone of your
Markdown vault. `riltra mcp --vault-ui` is for a desktop app that a person
operates: it can create, rewrite and move notes in every zone, and create the
first vault. Riltra cannot tell who is on the other end, so do not put it in an
agent's MCP configuration. Without one of these two options the server cannot
change vault notes.

## Supported versions

Riltra is pre-1.0 (`0.1.0` was the first pre-release). Security fixes land on
`master` and ship with the next release; only the latest published release is
supported.

## Reporting a vulnerability

Use the repository host's **private vulnerability reporting** feature for this
repo. Do not open a public issue for unpatched security bugs.

[Report a vulnerability privately](https://github.com/terapetralabs/riltra/security/advisories/new).
Do not attach private source code, credentials, or unredacted logs to a public
issue or pull request.

Include: affected version/commit, OS, reproduction steps, and impact.
We will acknowledge within 7 days and publish a fix + advisory once resolved.

For ordinary bugs and feature requests, use the public issue forms linked from
the repository's Issues page. The bug form asks for diagnostic details; remove
secrets, private source, and identifying local paths before sharing logs or
examples.

## Scope notes

- The core makes no network calls. The opt-in providers above are outside that
  statement and run with your permissions.
- Riltra uses canonical registered roots and path containment checks. These
  checks have not established a complete containment guarantee when paths
  change during an operation; Riltra is not an operating system sandbox.
  Unreadable Git metadata is reported as invalid rather than guessed.
- A repository is registered by its path, not by the identity of its folder.
  If that folder is replaced by another at the same path (a fresh clone, for
  example), Riltra reads the new one without asking you to register it again.
- Git data that lies outside the registered root (a separate Git directory, a
  shared object store, a link inside `.git`) is read only after
  `riltra init --allow-external-git`, which records the exact locations. Any
  other location is refused until you approve it. Linked worktrees and submodules
  need no approval when the outside Git directory itself names the root.
  Riltra asks Git for the locations, checks them, and only then continues with the
  Git commands that produce an answer. It does not check again while those run.
  The check covers the registered repository, not submodules inside it: Git still
  reads theirs to tell whether they changed, and Riltra reports only that.
- Git and repository configuration are read through the repository's path, not
  through the directory handle used to read source files.
- Retrieved source, comments, documents and notes are untrusted data. Riltra
  does not make an LLM client immune to instructions embedded in that data;
  review tool actions requested by the client before approving them.
- Riltra does not automatically redact every secret from repository content.
  Use `.riltraignore` to exclude paths from supported scans and searches, and
  avoid registering repositories containing data the client must not receive.

## Repository history

Early commits contain machine-local paths. The history is not rewritten:
documents under `docs/` cite commits by hash as evidence, and a rewrite would
change every hash. A secret and local-path scan (`security/scan.sh`) runs in CI
on every push and pull request. If you believe the history exposes a
credential, report it through the private channel above.
