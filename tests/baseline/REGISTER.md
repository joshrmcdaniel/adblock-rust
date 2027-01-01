# Fork verification register

## T1 · Standalone engine baseline

Local owner joshrmcdaniel. Fork route from B₀ on `test/engine-baseline` to
`origin/master`, no prerequisites. No PR, actual merge, release pin or
upstream offer. On 2027-01-01, read-only head checks put the fork, local
master and Brave master at `e164df59a751c48e598aad5dd55f31dc5235c144`
(tree `06336305edf2b63b2af673893036d97f205badf5`). Both post-release
commits are present. No overlapping newer baseline PR through #803.

Only test and measurement tooling changes. No engine, API, caller, feature,
workflow or layout changes. DAT v11 remains target-local. A matching package
version bypasses structural validation in both loaders. The existing mismatch
path verifies the FlatBuffer. Never send untrusted or foreign snapshots to
these readers. Checked activation belongs to C3. T2 reference replay and T3
cross execution remain pending. There is no prior fork release.

R4 restores the previous tooling and the inputs pinned here on B₀. Retain
minimized regressions and hold qualification until the same measurements
can be reproduced. Retire tooling only after equivalent checks reproduce
decisions, diagnostics, snapshots, features and costs on the pinned inputs.

### Inherited failure

Using Rust 1.100.0 on Linux x86-64 with runtime FilterSet debug off, the
untouched diagnostic test fails the 9,400,000 byte minimum without CSS
validation, including with content blocking. All features and switching
only CSS validation on pass. All four report 124,684 network rules.

| CSS validation | Cosmetic | Parse errors | Payload bytes | Payload SeaHash |
| --- | ---: | ---: | ---: | ---: |
| Enabled | 43,451 | 1,142 | 9,446,504 | 13116051545809959296 |
| Disabled | 43,459 | 1,134 | 9,394,988 | 4750190665133972246 |

The only extra admissions with validation disabled are lines 6222 and
7188 (selector lists mixing procedural `:has-text` with ordinary selectors)
and 131770–131775 (unsupported `:-abp-properties`). The disabled parser
keeps literal selector strings. Validation also changes the compiled
representation of accepted selectors, so rule count alone does not predict
size. Keep both original hashes and the validated bounds. Pin the measured
size separately for the unvalidated profile.

### Local inputs and replay

The initial [manifest](inputs.sha256) pins 76 files. The January 1 capture
of 32 default-enabled lists has SHA-256
`61207750c56f2cb174bbfd58f20927b1bd6f865e02fff7456988f60eb0a95944`.
The raw capture, tool hashes, pristine logs and paired reports are retained
locally in `ignored/m1` (see [reproduction](README.md)). Rust 1.100.0
(0ef1bc386), Cargo 1.100.0, cargo-fuzz 0.13.2, Python 3.12.3 and Node
22.14.0 were used on x86_64-unknown-linux-gnu under WSL2. No device or
other OS qualification is implied. The Windows and macOS CI lanes are
unchanged and were not run locally.

| Original profile | Debug pass / fail / ignored | Release pass / fail / ignored |
| --- | --- | --- |
| Default | 290 / 0 / 2 | 293 / 0 / 2 |
| All | 322 / 0 / 3 | 325 / 0 / 3 |
| Threaded diagnostics | 292 / 1 / 2 | 295 / 1 / 2 |
| Threaded diagnostics + content blocking | 307 / 1 / 2 | 310 / 1 / 2 |
| Threaded diagnostics + CSS | 303 / 0 / 2 | 306 / 0 / 2 |

The release replay retained 9,354 individual matches, 107,130 blocks and
135,815 passes on Brave. Both EasyList/Privacy replays execute 221,451
requests. Historical discrepancies are 7 expected blocks, 0 expected
exceptions and 27 expected passes (34 total, 0.0154%, unique rules 2/0/1).
Live data executes 11/11. Runtime debug is off for the browser and live
streams and on for both historical uBlock streams. The memory workloads
intentionally skip IDs 1001–242945. All other ledger passes have zero
rejections and zero skips. Empty selection, changed digest, decoder
failures and dropped/duplicated rows were rejected.

### Local costs

Five alternating pairs per profile followed five self-comparison pairs,
using 31 Criterion cases on CPU 4 and 22/28 warm workloads on CPUs
4,6,8,10. Each warm latency workload has 10,000 samples per process
and 512 warmups. The companion binaries were byte-identical between
control and candidate for each profile. Intervals are 95% paired
bootstrap estimates over five independent pairs. Deltas use the median
of pairwise changes, which can differ from a ratio of medians.

| Candidate measurement | Default | Threaded |
| --- | ---: | ---: |
| Brave stream time delta | −0.16% [−1.37%, +2.48%] | +0.61% [−4.08%, +2.25%] |
| Control spread, max absolute stream delta | 1.94% | 4.66% |
| Ordinary script requests/s | 468,962 | 462,630 |
| p50 / p95 / p99 ns | 2,048 / 2,114 / 2,535 | 2,050 / 2,134 / 2,749 |
| Cold first result, ms | 95.87 | 94.66 |
| Steady / replacement high-water KiB | 26,352 / 67,328 | 26,352 / 67,324 |
| Initial / first 1,000 allocations | 387,456 / 89,560 | 387,456 / 89,560 |
| DAT / probe binary bytes | 9,395,020 / 4,686,320 | 9,395,020 / 4,735,944 |

No repeatable degradation crossed both the threshold and observed noise.
Retain the provisional 5%/10% triggers. Tail and restore measurements
vary considerably on this host. For example the threaded ordinary p99
delta was +25.47% [−89.54%, +349.38%] with 29.53% control spread.
Repeat borderline measurements on dedicated hardware before using them
for budgets. The supplementary all-feature conversion runs both produced
151,085 rules. No cost exception or compatibility difference was accepted.

### Gate results

The fixed harness on both revisions gave the same per-suite counts,
feature graphs and decisions. Each release profile compared 685,858
rows (one JSON stream, two TSV constructor streams and the live set).
Four DATs per profile crossed both ways with matching bytes and fresh
decisions through both loaders. Both readers rejected wrong magic,
version, short header, truncated data and checksum errors.

| Profile | Debug passed | Release passed | Ignored per run |
| --- | ---: | ---: | ---: |
| Default | 296 | 299 | 2 |
| All | 328 | 331 | 3 |
| Threaded resolver and full regex | 296 | 299 | 2 |
| Threaded + diagnostics | 299 | 302 | 2 |
| Threaded + diagnostics + content blocking | 314 | 317 | 2 |
| Threaded + diagnostics + CSS | 309 | 312 | 2 |
| Default + content blocking | 311 | — | 2 |
| Default + CSS | 306 | — | 2 |
| Default + resource assembler | 300 | — | 3 |
| Reduced regex, selected baseline executable | 6 | — | 0 |
| External resolver, selected baseline executable | 4 | — | 0 |

All discovered non-ignored cases in the selected suites executed.
The original hash comparison and live troubleshooting remain ignored,
as does the opt-in live redirect test when available. The test_utils
helper contains no tests. Verified formatting, Clippy with warnings
denied, unused production dependencies, all targets, wasm, doctests,
45 JS tests and six runner controls. The four development fuzz targets
each completed 10,000 runs with seed 24301 and a one-second timeout
without crashes or hangs. Raw per-suite counts, SHA-256s and profiles
are in `ignored/m1/T1/verified.json`. The fork work record links exact
local commits after verification.
