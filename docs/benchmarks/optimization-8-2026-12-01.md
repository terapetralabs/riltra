# Optimization 8 provider coverage acceptance

Baseline `2f56a19f6c3e0715c548ae841229e9558846a73a`. The local candidate replaces the provider-path query with a covering-index path scan and an `EXISTS` check. Provider source verification and its path/digest query are unchanged.

The absent-import performance criterion remains **FAIL**. The owner approved a limited waiver for this unregistered import binding because the production coverage loop enumerates registered imports. The waiver does not apply to registered empty imports or determinism. Seven paired bundled SQLite 3.54.1 replay samples gave 345.806 ms baseline and 381.421 ms candidate, a 10.30% regression against the maximum 10% criterion. The binding was snapshot 1 and import 0. Import 0 is not registered in the measured database. The production coverage loop enumerates registered imports, so this replay alone does not establish the size of a regression for a registered empty import.

The actual binding, snapshot 1 and import 1, gave 361.757 ms and 24.464 ms, a 93.24% reduction. For the two additional controls, a copy of the original corpus was extended with registered imports and existing facts. The small import had three facts across three paths and measured 344.358 ms and 365.403 ms, a 6.11% regression. The sparse import had 74 facts across 74 paths and measured 344.978 ms and 33.997 ms, a 90.15% reduction. Each result uses seven alternating AB/BA pairs. These controls preserve the 248,908 original facts and are synthetic imports in one corpus. The latency gate does not use the in-memory correctness fixture.

Three release AB/BA pairs on the existing Riltra corpus gave median seconds as follows.

| Operation | Baseline | Candidate |
| --- | ---: | ---: |
| CLI context | 2.436 | 1.805 |
| CLI packet | 12.347 | 8.646 |
| MCP context | 2.400 | 1.747 |
| MCP packet | 11.733 | 8.531 |

All 24 payload hashes matched their corresponding operation and transport. No sample reported `time-budget`. The measurements are from one Windows x64 host and one source snapshot. Sampling recorded wall time, CPU and peak working set; MCP peak working set is a process lifetime peak.

Three separate instrumented context pairs gave median pre-traversal time of 1,095.137 ms baseline and 755.953 ms candidate. Median provider-path collection was 367.363 ms and 23.874 ms. Median full coverage was 895.743 ms and 563.250 ms. Median provider source verification, including filesystem reads, was 398.741 ms and 411.671 ms. Instrumented measurements are separate from release latency samples.

The corpus has schema 6, 212 files, 248,908 semantic facts, 217,009 edges and 74 provider paths. Its database SHA-256 is `a42fdbda9d4e546164fd477a6d52f35f70855ef839b30eb927f241ea895a7d64`. The source root is the existing non-Git export `graph5/riltra`. The CLI and MCP context anchor is `crates/cli/src/index.rs` at line 2135, column 1. Packet uses the five anchors `(19,1)`, `(2135,1)`, `(4027,1)`, `(5550,5)` and `(7125,5)` on that path, with depth 3, limit 20 and max bytes 32768.

The uninstrumented regression suite stopped at `tests/edges.rs` with 175 passed and two failed. `task7::rs::stale_after_edit` and `task7::rs::missing_definition` each failed an assertion that repeated JSON must be byte-identical. In each failure one response reported `time-budget`, zero visited nodes and zero edges, while the other visited one node and one edge. The first suite attempt, with the instrumented executable, passed the edges target. These observations do not establish whether the candidate caused a regression or whether the difference reflects runtime variation. The remaining suite targets did not execute in the second attempt. No Optimization 7 waiver has been applied.

Raw evidence is retained under `opt8-acceptance`, including `sql-samples.txt`, `controls-setup.txt`, `control-samples.txt`, control database and scripts, `end-to-end.json`, all response and stderr files, `phase-samples.json`, instrumented stderr, and regression suite logs. The first suite attempt failed one stderr assertion because the instrumented binary had overwritten the shared release executable. Its SHA-256 matched `candidate-profile.exe`, and its stderr contained the instrumentation marker. The candidate binary was restored by verified hash before repeating the suite. The earlier diagnosis and SQL plans remain under `opt8-diagnosis`. These local paths are not portable archival links. Replay SQL, source, bindings, plans and bytecode are in the associated scratch files. The control timing harness recorded row counts, while the differential regression test compares full ordered results using the exact production SQL constant.

Reproduction requires the locked release build and bundled SQLite, the preserved corpus and registered source root, and an isolated copy of the database. Run the SQL harness against each recorded binding in seven serial alternating pairs. Construct control imports as recorded in `setup-controls.py`. Run the release harness in `end-to-end.py` and the separate instrumented harness in `phase.py`. Retain every response, timing and time-budget result. Cache state and performance on other hosts are not established.

| Acceptance | Status |
| --- | --- |
| Actual SQL median reduction at least 90% | PASS, 93.24% |
| Small and sparse controls regress at most 10% | PASS on measured synthetic controls |
| Absent control regresses at most 10% | FAIL, 10.30% |
| Production SQL differential and query plan | PASS on bundled SQLite and fixture |
| Stale import and provenance rejection | PASS on targeted integration test |
| Context and packet CLI/MCP | PASS for measured pairs, matching payload hashes |
| Graph preparation phases | Measured on one anchor, three pairs |
| Full regression suite | FAIL in edges determinism assertions, remaining targets not run |
| Owner disposition | Limited waiver for unregistered absent import only. Full CI is required before merge approval. |

## Final diagnosis on 2026-12-01

The same release integration harness ran both uninstrumented executables. It embeds the path to the shared release executable in CARGO_BIN_EXE_riltra. The isolation script checks both inputs, places the selected executable at that path, checks its SHA-256 before and after every run, and restores the candidate. The baseline SHA-256 is 3d3ac7e7d405a4a060ab5d5c5ee92d287c9a5dcc364b517be8a185e56f4f95f3. The candidate SHA-256 is 4be778f913f08ce4170b8d83bdcb8ea191cd8346b7e64880ae407bed85fe14d1.

| Rust fixture | Prior failing command | Baseline and candidate isolation |
| --- | --- | --- |
| stale_after_edit | impact --repo sem --path stale_after_edit.rs --line 2 --col 4 | Both passed 3/3 serial runs and passed in the concurrent Rust corpus group. |
| missing_definition | trace --repo sem --path missing_definition.rs --line 5 --col 4 | Both passed 3/3 serial runs and passed in the concurrent Rust corpus group. |

The impact assertion failed before importing SCIP or editing the source. Coverage had no registered import to pass to the changed SQL. The trace assertion failed after importing SCIP. In the impact case the second request hit time-budget, and in the trace case the first request hit it. Each truncated response had zero visits and its counterpart visited one node and one edge. The field-by-field diff identifies changes in paths, visits, truncation, unresolved reasons and completeness counts, plus candidate results in impact and the syntax bridge in trace. Snapshot, anchor, freshness and verification matched in both assertion pairs. The additional isolation pair used libtest's default thread count with 15 Rust cases, which provides less contention than the full edges target. Neither failure reproduced within the bounded tests. The original suite failure stands and attribution remains inconclusive.

The production SCIP importer accepts metadata with zero documents. It writes an import row, fills in the artifact digest and encoding, and commits through the normal CLI transaction. A metadata-only SCIP import on a scratch copy of the measured corpus registered import 3 on snapshot 1 with UTF8, definitions/references capability, a nonempty artifact ID and zero facts. This import is eligible for coverage. A source change or deletion can also leave an import without facts after incremental carry-over. Carry-over copies import rows before applying path and digest checks to facts, including its separate check for facts without syntax rows.

The registered empty control met the at-most-10% median regression criterion in the measured run. Seven bundled SQLite 3.54.1 AB/BA pairs yielded medians of 484.994 ms baseline and 441.700 ms candidate, down 8.93%. Each query returned zero paths. Baseline used 1,244,552 VM steps and the candidate used 2,240,934. VM steps increased 80.06%. The median paired percentage change was +3.54%, and six of seven pairs were slower on the candidate. The measurements vary across pairs and the higher VM count confirms extra work for a binding with no match. The original unregistered absent control remains FAIL at +10.30%.

Raw evidence under opt8-final-diagnosis includes the assertion operands, prior-field-diff.json, isolation.json and all test logs, the import CLI response and database binding, and registered-empty-samples.txt with all timings, VM steps and plans. The scripts isolate.py and registered-empty.py record the reproduction steps. The replay reads the production SQL extracted from index.rs. All previous evidence remains at its original paths.

The remaining release integration targets ran with the verified candidate executable and all passed. The 11 targets were expand, index, knowledge, map, mcp, overview, packet, semantic, start, syntax and workflow. The run recorded 430 passed, zero failed and zero ignored in remaining-regression.log. This run included expand because its earlier result came from the instrumented executable.

| Gate | Final diagnosis recommendation |
| --- | --- |
| Actual SQL median reduction of at least 90% | PASS, 93.24% |
| Small and sparse controls, at most 10% regression | PASS, +6.11% and −90.15% |
| Unregistered absent control, at most 10% regression | FAIL, +10.30% |
| Registered empty control, at most 10% regression | PASS on measured medians, −8.93% |
| Production SQL differential, plan, stale import and provenance | PASS on measured tests |
| Graph preparation and release CLI/MCP measurements | PASS on measured corpus and anchors |
| Remaining regression targets | PASS, 430 passed |
| Full local regression suite | FAIL, 1,795 passed, 2 failed, 1 ignored across the suite and remaining targets |
| Attribution of the two prior determinism failures to the candidate | INCONCLUSIVE, neither reproduced in bounded isolation |

The owner approved the limited unregistered absent-import waiver in the final disposition instruction. No new determinism waiver was granted. Full CI is required before merge approval.
