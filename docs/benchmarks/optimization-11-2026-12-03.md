# Optimization 11 grep caller-companion feasibility

On one Windows x64 host and the recorded SCIP-indexed corpus, three alternating
release pairs measured median CLI grep latency of 8.975 seconds before and
1.897 seconds after the candidate. MCP request latency was 8.704 and 1.930
seconds. A smaller CLI workload fell from 2.251 to 0.595 seconds. The
syntax-only control's median increased by approximately 0.83 ms over seven
pairs. Median peak working set rose by approximately 0.18 MiB for CLI and
0.17 MiB for MCP. These results do not establish performance on other hosts
or corpora.

The primary request returned 95 text hits and no caller companions. Separate
fixtures exercised actual CALLS and POTENTIAL_CALL companions, including a test
file with a non-test caller. Baseline and candidate output matched for the
measured requests and the bounded correctness controls. The diagnostic split
used existing inbound index constraints and preserved the general selection
predicate. The historical evidence bundle SHA-256 is
`370404a503f0f0dc9e0d3bf3096165dbc6252d5d7f44fe03c76c58f941877d00`.

The production release smoke matched baseline CLI and MCP output for the
historical request and separate positive caller fixtures. The read-only
database hashes matched before and after. Locked workspace tests, Clippy,
release build and semantic-knowledge checks passed on Windows x64. The
production release binary SHA-256 is
`8f82d12a2564e51b1c22be73e2539edcd474eb9b183fb98776a6d6f8b48565c6`.
The historical measurements are feasibility evidence and do not establish
correctness under every input or storage fault.
