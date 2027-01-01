# Local engine comparison

Use Rust 1.100.0 with Clippy, rustfmt and the wasm32-unknown-unknown target,
Python 3.12, Node 22, cargo-fuzz 0.13.2 and a Linux x86-64 host. Use a
separate checkout and Cargo target directory per revision and profile. No
network is needed after provisioning locked dependencies and the lists.
These commands assume Bash in the fork topic checkout. The control worktree
and output paths must be new. Keep outputs outside both checkout trees or
under ignored/. The scripts do not push or publish.

## Prepare

First run the original profiles before overlaying the tests. The two
CSS-off diagnostic failures on B₀ are recorded in [the register](REGISTER.md).
For a fresh control and comparison against the fork topic, run

```bash
export RUSTFLAGS="--deny warnings" PYTHONDONTWRITEBYTECODE=1
out="$PWD/ignored/comparison"
base=/tmp/adblock-baseline
mkdir -p "$out"
git worktree add --detach "$base" e164df59a751c48e598aad5dd55f31dc5235c144
cargo fetch --locked
node data/fetch-live-lists.js
cp data/live-filters.txt "$base/data/"
sha256sum data/live-filters.txt
sha256sum -c tests/baseline/inputs.sha256
```

To reproduce a recorded run, supply the retained live capture with the
recorded digest in place of downloading current lists. Store a new capture
by digest before comparing newer runs. Inputs are exact bytes, including
line endings. Use the same Rust toolchain and build settings throughout.

```bash
(
  cd "$base"
  for profile in all diagnostic content css default; do
    export CARGO_TARGET_DIR="$out/b-build/$profile"
    common=embedded-domain-resolver,full-regex-handling,debug-info
    case "$profile" in
      all) flags=(--all-features) ;;
      default) flags=() ;;
      diagnostic) flags=(--no-default-features --features "$common") ;;
      content) flags=(--no-default-features --features "$common,content-blocking") ;;
      css) flags=(--no-default-features --features "$common,css-validation") ;;
    esac
    cargo tree --locked -p adblock -e features -f '{p} {f}' "${flags[@]}"
    cargo test --locked -p adblock "${flags[@]}" --lib deserialization_brave_list
    cargo test --locked -p adblock "${flags[@]}" --no-fail-fast
    cargo test --locked -p adblock "${flags[@]}" --release --no-fail-fast
  done
) > "$out/original.log" 2>&1
```

Inspect all failures. Overlay only the T1 harness on the disposable control.
For subsequent changes, take these files from the verified T1 commit. Keep
the clean upstream checkout separate. Check the engine tree and manifests.

```bash
cp -r tests/baseline tests/{baseline,live,matching,ublock-coverage}.rs "$base/tests/"
cp tests/unit/engine.rs "$base/tests/unit/"
cp benches/bench_{url,memory,matching,redirect_performance}.rs "$base/benches/"
cp examples/baseline_probe.rs "$base/examples/"
cp fuzz/Cargo.toml "$base/fuzz/"
cp fuzz/fuzz_targets/compile_and_match.rs "$base/fuzz/fuzz_targets/"
git -C "$base" diff --exit-code -- src Cargo.toml Cargo.lock
```

## Verify

```bash
set -e
python3 tests/baseline/test_gates.py
python3 tests/baseline/verify.py "$out/topic" "$out/t-build"
full=(default threaded all diagnostic content css)
(cd "$base" && python3 tests/baseline/verify.py "$out/control" "$out/b-build" "${full[@]}")
python3 tests/baseline/verify.py "$out/topic" "$out/t-build" "${full[@]}" --peer "$out/control"
(cd "$base" && python3 tests/baseline/verify.py "$out/control" "$out/b-build" "${full[@]}" --peer "$out/topic")
bash tests/baseline/fuzz.sh "$out/fuzz"
```

Each profile retains its graph, test log, counts and input digests. The
release streams live in JSONL files ordered by one-based record ordinal.
Each consumer must finish its own pass. Missing live files fail the gate
even though ordinary local development still supports skipping live checks.
Memory measurements select IDs 1–1000 only. Matching and URL construction
map opaque about/blob frame sources to the empty source used by the release
replay. Missing hostnames on those sources are intentional. Timing loops
do not add to coverage counts. A digest or count update needs independent
review and a row-level explanation.

The peer command first compares tools, data and all four decision streams.
It then exercises both readers with peer snapshots only after byte identity
with fresh local DAT v11 output. Never load foreign or untrusted data here.
The test-only generator runs the minimized empty seed before deterministic
cases. Replay a new minimized byte slice with `compile::replay` in
`generated_network_decisions` without installing the fuzzer.

## Measure

Use a quiet runner and choose available CPUs on separate physical cores.
Build first. Do not compile unrelated targets during capture. To focus
subsequent changes on matching, add `--matching` to the Criterion command.

```bash
for profile in default threaded; do
  flags=()
  if [[ $profile == threaded ]]; then
    flags=(--no-default-features --features embedded-domain-resolver,full-regex-handling)
  fi
  CARGO_TARGET_DIR="$out/t-build/$profile" cargo build --locked -p adblock --release --benches --examples "${flags[@]}"
  (cd "$base" && CARGO_TARGET_DIR="$out/b-build/$profile" cargo build --locked -p adblock --release --benches --examples "${flags[@]}")
done
pair=(--roots "$base" . --targets "$out/b-build" "$out/t-build")
taskset -c 4 python3 tests/baseline/measure.py "$out/criterion" "${pair[@]}"
taskset -c 4,6,8,10 python3 tests/baseline/measure.py "$out/probe" "${pair[@]}" --probe
python3 tests/baseline/report.py "$out/criterion" "$out/probe"
```

The two series each start with five control pairs, then five control/topic
pairs, alternating order. Criterion quick mode uses the repository perf
filters for browser-like and first-request matching, plus URL, regex,
rules, serialization, memory, cosmetic and redirect cases. A slow stream
may give one real observation per process. The report collapses Criterion's
padded duplicate. Each fresh companion process records warm samples
(512 warmups then 10,000 observations per request workload and worker),
thread CPU time, wall throughput, cold costs, binary and DAT bytes and
Linux RSS in KiB. Steady RSS is sampled after first use. VmHWM captures
the lifetime high-water mark through the second build with both engines
alive. The content-blocking build also measures conversion when invoked
with a fresh output directory.

The reports use median within-process cost and percentile samples, then
the median of five paired percent changes. Each 95% interval resamples
whole pairs 5,000 times with seed 24301. Noise is the largest absolute
control-pair movement for that metric. Investigate printed review flags,
including repeatability and overlap with the 5% or 10% review thresholds.
The report does not approve exceptions. Keep the commands, raw samples
and summary.json files. These local measurements do not qualify devices.

To inspect conversion separately in each checkout, use the corresponding
build root and a new result directory. For example, in the topic run

```bash
mkdir "$out/converted"
CARGO_TARGET_DIR="$out/t-build/all" cargo build --locked -p adblock --all-features --release --example baseline_probe
"$out/t-build/all/release/examples/baseline_probe" "$out/converted" > "$out/converted/commands.log"
```

Peer verification reads the original manifests and reconciles the recorded
test inventories from both checkouts. If a later change adds tests, name
each new passing libtest case with `--added-test fully::qualified::name`
on the candidate and `--peer-added-test` on the control. Each side must
match its own saved source digest and original test inventory.
