"""Exercise locked, isolated adblock profiles. All logs and artifacts stay local."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess

from measure import PROFILES, inputs, source_digest

THREAD = "embedded-domain-resolver,full-regex-handling"
JOBS = {
    **PROFILES, "all": ["--all-features"],
    "diagnostic": ["--no-default-features", "--features", THREAD + ",debug-info"],
    "content": ["--no-default-features", "--features", THREAD + ",debug-info,content-blocking"],
    "css": ["--no-default-features", "--features", THREAD + ",debug-info,css-validation"],
    "conversion": ["--features", "content-blocking"],
    "validation": ["--features", "css-validation"],
    "assembler": ["--features", "resource-assembler"],
    "reduced": ["--no-default-features", "--features", "embedded-domain-resolver"],
    "none": ["--no-default-features"],
}
STREAMS = dict(browser=242945, equivalent=221451, hostnames=221451, live=11)
THREADED = {"threaded", "diagnostic", "content", "css"}
FULL = {"default", "all"} | THREADED


def counts(log, required):
    suites = {}
    name = None
    for line in log.splitlines():
        if line.startswith("     Running ") or line.startswith("   Doc-tests "):
            name = line.split(" (")[0].strip()
        if line.startswith("test result: "):
            passed, failed, ignored, measured, filtered = map(int, re.findall(r"\d+", line)[:5])
            suites[name] = dict(discovered=passed+failed+ignored+measured+filtered,
                                executed=passed+failed, passed=passed, failed=failed,
                                ignored=ignored, skipped=filtered)
    if not sum(s["executed"] for s in suites.values()):
        raise ValueError("zero tests executed")
    for test in required:
        if not re.search(r"^test (?:.*::)?" + re.escape(test) + r" \.\.\. ok$", log, re.M):
            raise ValueError(f"missing test {test}")
    return suites


def features(profile, flags, tree):
    # Cargo can emit package-cache lock diagnostics before the graph.
    roots = [line for line in tree.splitlines() if line.startswith("adblock v")]
    if len(roots) != 1:
        raise ValueError(f"{profile}: missing or ambiguous adblock graph")
    enabled = set(roots[0].partition(") ")[2].split(",")) - {""}
    if profile == "all":
        expected = set("addr,content-blocking,css-validation,cssparser,debug-info,default,embedded-domain-resolver,full-regex-handling,precomputed-hash,resource-assembler,selectors,single-thread".split(","))
    else:
        expected = set() if "--no-default-features" in flags else set((THREAD+",default,single-thread").split(","))
        if "--features" in flags:
            expected.update(flags[-1].split(","))
        if "embedded-domain-resolver" in expected:
            expected.add("addr")
        if "css-validation" in expected:
            expected.update(["cssparser", "precomputed-hash", "selectors"])
    if enabled != expected:
        raise ValueError(f"{profile}: {enabled} != {expected}")
    return sorted(enabled)


def checkout(root):
    # Engine and test revisions may differ between sides. Each must still
    # match its own recorded checkout during the reverse replay.
    digest = hashlib.sha256()
    files = set((root / "tests").rglob("*.rs"))
    for tree in (root / "tests/parity", root / "tools/ubo-reference"):
        files.update(p for p in tree.rglob("*")
                     if p.is_file() and "__pycache__" not in p.parts)
    for path in sorted(files):
        digest.update(str(path.relative_to(root)).encode())
        digest.update(hashlib.sha256(path.read_bytes()).digest())
    return {"engine": source_digest(root), "tests": digest.hexdigest()}


def check_saved(folder, manifest, enabled, source):
    if (folder / "state").read_text() != "complete":
        raise ValueError("incomplete run")
    if json.loads((folder / "inputs.json").read_text()) != manifest:
        raise ValueError("stale input manifest")
    if json.loads((folder / "features.json").read_text()) != enabled:
        raise ValueError("stale feature graph")
    if json.loads((folder / "checkout.json").read_text()) != source:
        raise ValueError("stale engine or test sources")


def compare(left, right, added=(), peer_added=()):
    for folder in (left, right):
        if (folder / "state").read_text() != "complete":
            raise ValueError("incomplete run")
    if (left / "inputs.json").read_bytes() != (right / "inputs.json").read_bytes():
        raise ValueError("toolchain or inputs differ")
    if (left / "features.json").read_bytes() != (right / "features.json").read_bytes():
        raise ValueError("feature profiles differ")
    for mode in ("debug", "release"):
        inventories = []
        for folder in (left, right):
            log = (folder / (mode + ".log")).read_text()
            saved = json.loads((folder / "counts.json").read_text())[mode]
            if counts(log, []) != saved:
                raise ValueError(f"{mode} counts changed")
            inventories.append(sorted(re.findall(r"^test (.+?) \.\.\. (ok|ignored|FAILED)", log, re.M)))
        a, b = inventories
        # New consumer regressions must be explicitly named and must pass.
        extra = [(test, "ok") for test in added]
        peer_extra = [(test, "ok") for test in peer_added]
        if sorted(a + extra) != sorted(b + peer_extra):
            raise ValueError(f"{mode} unexpected test inventory: {set(a) ^ set(b)}")
    for stream, count in STREAMS.items():
        with (left / (stream+".jsonl")).open("rb") as a, (right / (stream+".jsonl")).open("rb") as b:
            for row in range(1, count+1):
                old, new = a.readline(), b.readline()
                if old != new or not old.startswith(f"[{row},".encode()):
                    raise ValueError(f"{stream}#{row} changed or missing: {old!r} -> {new!r}")
            if a.readline() or b.readline():
                raise ValueError(f"{stream} extra rows")
        print(stream, count, "identical")


def run(profile, args):
    flags = JOBS[profile]
    out = args.output.resolve() / profile
    out.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, CARGO_TARGET_DIR=str(args.targets.resolve() / profile),
               CI="true", RUSTFLAGS="--deny warnings", RUSTDOCFLAGS="--deny warnings")
    stats = {}

    def cargo(name, action, *extra, **variables):
        cmd = ["cargo", action, "--locked", "-p", "adblock", *flags, *extra]
        log = out / (name + ".log")
        print(profile, name, flush=True)
        with log.open("w") as f:
            print(cmd, file=f, flush=True)
            subprocess.run(cmd, stdout=f, stderr=f, check=True, env={**env, **variables})
        return log.read_text().split("\n", 1)[1]

    manifest = inputs(Path.cwd())
    source = checkout(Path.cwd())
    if "release: 1.100.0" not in manifest["rustc"]:
        raise ValueError("Rust 1.100.0 required")
    if not args.peer:
        (out / "state").write_text("running")
    tree = cargo("peer-tree" if args.peer else "tree", "tree", "-e", "features", "-f", "{p} {f}")
    enabled = features(profile, flags, tree)
    if args.peer:
        if profile not in FULL:
            raise ValueError("missing release profile")
        check_saved(out, manifest, enabled, source)
        compare(args.peer.resolve()/profile, out, args.added_test, args.peer_added_test)
        log = cargo("peer", "test", "--release", "--test", "baseline", "local_v11",
                    ADBLOCK_PEER=str(args.peer.resolve()/profile))
        counts(log, ["local_v11"])
        return
    (out / "inputs.json").write_text(json.dumps(manifest, sort_keys=True))
    (out / "features.json").write_text(json.dumps(enabled))
    (out / "checkout.json").write_text(json.dumps(source))
    if profile in {"default", "all", "none"}:
        cargo("build", "build", "--all-targets")
    if profile in {"default", "all"}:
        cargo("deps", "check", "--lib", RUSTFLAGS="--deny warnings --deny unused-crate-dependencies")
    if profile == "default":
        cargo("wasm", "build", "--target", "wasm32-unknown-unknown")
    if "debug-info" in enabled:
        log = cargo("brave", "test", "--lib", "deserialization_brave_list", "--", "--show-output")
        stats["brave"] = counts(log, ["deserialization_brave_list"])
    for mode in (["debug", "release"] if profile in FULL else ["debug"]):
        extra = ["--release"] if mode == "release" else []
        variables = {}
        required = []
        if profile in {"none", "reduced"}:
            extra += ["--test", "baseline"]
            required += ["reduced_regex"]
            if profile == "none":
                required += ["external_resolver"]
        else:
            required += ["offline_replay","comparison_controls"]
            required += ["check_filter_matching", "check_engine_matching", "check_live_from_filterlists",
                         "check_simple_use", "deserialization_brave_list", "local_v11",
                         "generated_network_decisions", "redirect_preflight"]
            if profile in THREADED:
                required += ["assert_engine_sync"]
            if mode == "release":
                required += ["check_rule_matching_browserlike", "check_matching_equivalent",
                             "check_matching_hostnames"]
                variables["ADBLOCK_DECISIONS"] = str(out)
        log = cargo(mode, "test", *extra, "--no-fail-fast", "--", "--show-output", **variables)
        stats[mode] = counts(log, required)
        if mode == "release":
            for stream, count in STREAMS.items():
                if not re.search(rf"^ledger {stream} .* discovered={count} decoded={count} rejected=0 executed={count} skipped=0 ", log, re.M):
                    raise ValueError(f"missing ledger for {stream}")
            for suite in ["legacy_harness", "matching", "live", "ublock-coverage", "simple_use"]:
                if not stats[mode][f"Running tests/{suite}.rs"]["executed"]:
                    raise ValueError(f"missing {suite}")
    if profile in {"default", "threaded"}:
        # Include the cases outside the timed perf filters. One complete pass
        # must visit the reviewed IDs for every distinct historical consumer.
        for target, consumers in {
            "matching": "match-el match-elep match-slim parsed-el parsed-elep parsed-slim browser-elep browser-el browser-slim browser-brave",
            "memory": "memory-current memory-allocations",
            "url": "create new extract",
        }.items():
            log = cargo(target, "bench", "--bench", "bench_"+target, "--", "--test")
            rows = 1000 if target == "memory" else STREAMS["browser"]
            skipped = STREAMS["browser"] - rows
            found = re.findall(rf"^ledger (\S+) .* discovered=242945 decoded=242945 rejected=0 executed={rows} skipped={skipped} ", log, re.M)
            if sorted(found) != sorted(consumers.split()):
                raise ValueError(f"{target} consumers: {found}")
    if profile in {"default", "assembler"}:
        log = cargo("redirect", "bench", "--bench", "bench_redirect_performance", "--", "--test")
        mode = str(profile == "assembler").lower()
        for key in ["domain", "from"]:
            if log.count(f"redirect {key} assembler={mode} hits=2 misses=3 restricted=1") != 2:
                raise ValueError(f"{key} redirect coverage missing")
    if profile in FULL:
        scope = ["--lib", "--tests"] if profile in THREADED else ["--all-targets"]
        cargo("clippy", "clippy", *scope, "--", "-D", "warnings")
    if inputs(Path.cwd()) != manifest or checkout(Path.cwd()) != source:
        raise ValueError("tool, input or source digest changed during verification")
    (out / "counts.json").write_text(json.dumps(stats, indent=2))
    (out / "state").write_text("complete")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("targets", type=Path)
    parser.add_argument("profiles", nargs="*")
    parser.add_argument("--peer", type=Path)
    side = parser.add_mutually_exclusive_group()
    side.add_argument("--added-test", action="append", default=[])
    side.add_argument("--peer-added-test", action="append", default=[])
    args = parser.parse_args()
    subprocess.run(["cargo", "fmt", "--all", "--", "--check"], check=True)
    for profile in args.profiles or JOBS:
        run(profile, args)
