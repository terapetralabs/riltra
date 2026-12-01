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

CI #566 attempt 1 completed with 12/12 jobs successful for tested commit `7ff661abb37a3dddf4bd30974dddebdf1c08a388`. The Ubuntu core-suite log reports 1,791 passed, zero failed and one ignored across 20 test groups. Both coverage tests and both previously failing Rust tests passed in that Ubuntu run. The independent reviewer separately reported the Ubuntu edges target as 177/177 PASS. This CI run fulfills the full CI gate for that tested commit. The documentation follow-up commit requires its own CI verification. [CI #566 attempt 1](https://github.com/terapetralabs/riltra/actions/runs/46674429616/attempts/1)

## Compact raw measurements

SQL values are wall nanoseconds. Rows are in recorded execution order, and VM steps and output row counts are included. Snapshot is 1 throughout. Actual uses import 1, small uses registered import 2 in a copied corpus, sparse uses registered import 3 in a copied corpus, absent uses unregistered import 0, and registered empty uses import 3 created by CLI in a separate copied corpus. SQLite bundled version is 3.54.1.

| Case | Round | Variant | Wall ns | VM steps | Rows |
| --- | ---: | --- | ---: | ---: | ---: |
| actual | 0 | base | 370695600 | 2240332 | 74 |
| actual | 0 | new | 24457100 | 997357 | 74 |
| actual | 1 | new | 24464300 | 997357 | 74 |
| actual | 1 | base | 391552100 | 2240332 | 74 |
| actual | 2 | base | 354602900 | 2240332 | 74 |
| actual | 2 | new | 24305600 | 997357 | 74 |
| actual | 3 | new | 25480800 | 997357 | 74 |
| actual | 3 | base | 365021100 | 2240332 | 74 |
| actual | 4 | base | 354210200 | 2240332 | 74 |
| actual | 4 | new | 24645700 | 997357 | 74 |
| actual | 5 | new | 24689700 | 997357 | 74 |
| actual | 5 | base | 361757400 | 2240332 | 74 |
| actual | 6 | base | 356659000 | 2240332 | 74 |
| actual | 6 | new | 24303200 | 997357 | 74 |
| absent | 0 | base | 331813600 | 1244552 | 0 |
| absent | 0 | new | 368397100 | 2240934 | 0 |
| absent | 1 | new | 368556900 | 2240934 | 0 |
| absent | 1 | base | 337954400 | 1244552 | 0 |
| absent | 2 | base | 345805900 | 1244552 | 0 |
| absent | 2 | new | 381420900 | 2240934 | 0 |
| absent | 3 | new | 356692300 | 2240934 | 0 |
| absent | 3 | base | 342242500 | 1244552 | 0 |
| absent | 4 | base | 357605200 | 1244552 | 0 |
| absent | 4 | new | 408343200 | 2240934 | 0 |
| absent | 5 | new | 405954100 | 2240934 | 0 |
| absent | 5 | base | 372419900 | 1244552 | 0 |
| absent | 6 | base | 371880900 | 1244552 | 0 |
| absent | 6 | new | 398388900 | 2240934 | 0 |
| small | 0 | base | 366545700 | 1244955 | 3 |
| small | 0 | new | 365402800 | 2229986 | 3 |
| small | 1 | new | 378470000 | 2229986 | 3 |
| small | 1 | base | 336786400 | 1244955 | 3 |
| small | 2 | base | 337495800 | 1244955 | 3 |
| small | 2 | new | 361610200 | 2229986 | 3 |
| small | 3 | new | 365664700 | 2229986 | 3 |
| small | 3 | base | 347581700 | 1244955 | 3 |
| small | 4 | base | 350425800 | 1244955 | 3 |
| small | 4 | new | 368233300 | 2229986 | 3 |
| small | 5 | new | 357427200 | 2229986 | 3 |
| small | 5 | base | 344357500 | 1244955 | 3 |
| small | 6 | base | 343764400 | 1244955 | 3 |
| small | 6 | new | 359763700 | 2229986 | 3 |
| sparse | 0 | base | 347278500 | 1245381 | 74 |
| sparse | 0 | new | 34807200 | 1019580 | 74 |
| sparse | 1 | new | 33128200 | 1019580 | 74 |
| sparse | 1 | base | 344977700 | 1245381 | 74 |
| sparse | 2 | base | 351985800 | 1245381 | 74 |
| sparse | 2 | new | 36007100 | 1019580 | 74 |
| sparse | 3 | new | 36656200 | 1019580 | 74 |
| sparse | 3 | base | 345623100 | 1245381 | 74 |
| sparse | 4 | base | 335834400 | 1245381 | 74 |
| sparse | 4 | new | 33996700 | 1019580 | 74 |
| sparse | 5 | new | 32642500 | 1019580 | 74 |
| sparse | 5 | base | 342880800 | 1245381 | 74 |
| sparse | 6 | base | 338918000 | 1245381 | 74 |
| sparse | 6 | new | 33567800 | 1019580 | 74 |
| registered empty | 0 | baseline | 389688300 | 1244552 | 0 |
| registered empty | 0 | candidate | 432784500 | 2240934 | 0 |
| registered empty | 1 | candidate | 441699800 | 2240934 | 0 |
| registered empty | 1 | baseline | 402995300 | 1244552 | 0 |
| registered empty | 2 | baseline | 380607400 | 1244552 | 0 |
| registered empty | 2 | candidate | 391903300 | 2240934 | 0 |
| registered empty | 3 | candidate | 394506300 | 2240934 | 0 |
| registered empty | 3 | baseline | 484994200 | 1244552 | 0 |
| registered empty | 4 | baseline | 524893900 | 1244552 | 0 |
| registered empty | 4 | candidate | 543472900 | 2240934 | 0 |
| registered empty | 5 | candidate | 545995300 | 2240934 | 0 |
| registered empty | 5 | baseline | 543371700 | 1244552 | 0 |
| registered empty | 6 | baseline | 527054700 | 1244552 | 0 |
| registered empty | 6 | candidate | 574049800 | 2240934 | 0 |

For the actual binding, baseline plan searches `idx_semfacts_span` by snapshot. Candidate plan uses a coroutine with a covering scan of `idx_semfacts_span`, an indexed EXISTS search on snapshot and path, and a temporary B-tree for ordering. The registered empty plan has the same structure. SQL harness output did not record hashes or time-budget status.

Release wall times are nanoseconds, CPU is sampled seconds, and memory is peak working-set bytes. MCP peak working set is the process lifetime peak. A missing MCP exit value reflects a live session at request time. Hashes are SHA-256 of the recorded payload with CLI trailing line endings removed.

| Transport | Case | Round | Variant | Wall ns | CPU s | Peak bytes | Exit | SHA-256 | Time budget |
| --- | --- | ---: | --- | ---: | ---: | ---: | ---: | --- | --- |
| cli | context | 0 | base | 2435737500 | 2.421875 | 32428032 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | context | 0 | candidate | 2175806900 | 1.765625 | 32899072 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | context | 1 | candidate | 1749123300 | 1.734375 | 32354304 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | context | 1 | base | 2421670000 | 2.40625 | 32288768 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | context | 2 | base | 2526077700 | 2.5 | 32358400 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | context | 2 | candidate | 1805317500 | 1.78125 | 32370688 | 0 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| cli | packet | 0 | base | 12415992000 | 12.390625 | 34160640 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| cli | packet | 0 | candidate | 8645882500 | 8.609375 | 34267136 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| cli | packet | 1 | candidate | 8449928200 | 8.4375 | 34070528 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| cli | packet | 1 | base | 12346960200 | 12.3125 | 34361344 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| cli | packet | 2 | base | 11842917200 | 11.828125 | 34185216 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| cli | packet | 2 | candidate | 8735231800 | 8.71875 | 34410496 | 0 | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | context | 0 | base | 2592705200 | 2.578125 | 34365440 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | context | 0 | candidate | 1842459300 | 1.828125 | 34316288 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | context | 1 | candidate | 1746586300 | 1.75 | 35987456 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | context | 1 | base | 2399505700 | 2.390625 | 35794944 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | context | 2 | base | 2384582500 | 2.34375 | 36020224 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | context | 2 | candidate | 1742919300 | 1.71875 | 36192256 | session live | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| mcp | packet | 0 | base | 11732981100 | 11.703125 | 37584896 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | packet | 0 | candidate | 8939478500 | 8.890625 | 37277696 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | packet | 1 | candidate | 8530746600 | 8.515625 | 37433344 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | packet | 1 | base | 11722811100 | 11.734375 | 37847040 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | packet | 2 | base | 12285416300 | 12.25 | 38080512 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |
| mcp | packet | 2 | candidate | 8438437200 | 8.4375 | 37531648 | session live | `5d3482df511195500dec334b561c54d56adc0586bf54d18a7a47545d2e871759` | false |

Instrumented context samples use the same anchor. Phase times are nanoseconds and verification totals include filesystem checks. VM values are SQLite statement steps. Hashes correspond to response payloads with trailing line endings removed.

| Round | Variant | Wall ns | Pre-traversal ns | Coverage ns | Paths ns | Paths VM | Verify ns | Filesystem ns | Verify VM | SHA-256 | Time budget |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| 0 | base | 2471134200 | 1117804100 | 908785500 | 373790700 | 2240332 | 398741400 | 34451000 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| 0 | candidate | 2172663700 | 751289100 | 556478800 | 24255300 | 997357 | 403462000 | 33281300 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| 1 | candidate | 1745867000 | 755952600 | 563249700 | 22100600 | 997357 | 411671000 | 36582200 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| 1 | base | 2455139400 | 1095137400 | 895742800 | 367362900 | 2240332 | 399760800 | 33377900 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| 2 | base | 2538651400 | 1070812200 | 873869900 | 352401600 | 2240332 | 392345200 | 34328500 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
| 2 | candidate | 1899073600 | 759742400 | 576066800 | 23874000 | 997357 | 423141300 | 35255800 | 1991497 | `b796cdb3cd907b56c01e2d4bef0a0b0c0b4dd82d528e0aead2c515af94e810eb` | false |
