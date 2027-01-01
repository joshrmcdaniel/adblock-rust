#!/usr/bin/env bash
# Run from the checkout root with cargo-fuzz 0.13.2 on Rust 1.100.0.
set -euo pipefail
out=$(realpath -m "${1:?output folder}")
mkdir -p "$out"
cargo fuzz --version | tee "$out/tool.txt"
for target in parse_filter parse_filter_hosts parse_request compile_and_match; do
    mkdir "$out/$target"
    cargo fuzz run --sanitizer=none --all-features --target-dir "$out/target" \
        "$target" "$out/$target" -- -seed=24301 -runs=10000 -timeout=1 \
        > "$out/$target.log" 2>&1
    grep -E '^Done 10000 runs in ' "$out/$target.log"
done
