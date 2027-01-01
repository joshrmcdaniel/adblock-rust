"""Local interleaved measurements. Run on a quiet Linux host after building both checkouts."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import time

PROFILES = {"default": [], "threaded": ["--no-default-features", "--features",
                                       "embedded-domain-resolver,full-regex-handling"]}
# The same names and filters as the repository perf job, plus uncovered families.
MATCH = {"matching": ("rule-match-browserlike/brave-list|rule-match-first-request", 2),
         "url": ("", 3), "regex": ("", 3)}
BASELINE = {**MATCH, "rules": ("", 6), "serialization": ("", 6),
            "memory": ("memory-usage", 5), "cosmetic_matching": ("", 2),
            "redirect_performance": ("", 4)}


def capture(cmd, root):
    return subprocess.check_output(cmd, cwd=root, text=True).strip()


def inputs(root):
    files = {}
    for line in (root / "tests/baseline/inputs.sha256").read_text().splitlines():
        digest, path = line.split("  ")
        if hashlib.sha256((root / path).read_bytes()).hexdigest() != digest:
            raise ValueError(f"{path}: changed digest")
        files[path] = digest
    for path in ["data/live-filters.txt", *sorted(p.relative_to(root) for p in
                                                (root / "benches").glob("*.rs")),
                 *sorted(p.relative_to(root) for p in (root / "tests/baseline").glob("*.rs"))]:
        files[str(path)] = hashlib.sha256((root / path).read_bytes()).hexdigest()
    files["rustc"] = capture(["rustc", "-Vv"], root)
    files["cargo"] = capture(["cargo", "-V"], root)
    for tool in ["rustc", "cargo", "clippy-driver", "rustfmt"]:
        binary = Path(capture(["rustup", "which", tool], root))
        files[tool + ".sha256"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    path = "examples/baseline_probe.rs"
    files[path] = hashlib.sha256((root / path).read_bytes()).hexdigest()
    return files


def source_digest(root):
    digest = hashlib.sha256()
    for path in sorted([root/"Cargo.toml", *(root/"src").rglob("*")]):
        if path.is_file():
            digest.update(str(path.relative_to(root)).encode())
            digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def prepare(roots, targets, probe):
    binaries = {}
    for side, (root, target) in enumerate(zip(roots, targets, strict=True)):
        for profile, flags in PROFILES.items():
            directory = target / profile
            cmd = ["cargo", "build", "--locked", "-p", "adblock", "--release", *flags]
            cmd += ["--example", "baseline_probe"] if probe else ["--benches"]
            subprocess.run(cmd, cwd=root, env=dict(os.environ, CARGO_TARGET_DIR=str(directory)),
                           check=True)
            if probe:
                binary = directory / "release/examples/baseline_probe"
                binaries[f"{side}-{profile}"] = hashlib.sha256(binary.read_bytes()).hexdigest()
    return binaries


def run(args):
    roots = [path.resolve() for path in args.roots]
    manifest = inputs(roots[0])
    if inputs(roots[1]) != manifest:
        raise ValueError("different controls, tools, harness or input digests")
    targets = [path.resolve() for path in args.targets]
    if len({(t / p).resolve() for t in targets for p in PROFILES}) != 4:
        raise ValueError("use isolated targets per revision and profile")
    sources = [source_digest(root) for root in roots]
    binaries = prepare(roots, targets, args.probe)
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    governor = Path("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor")
    metadata = dict(inputs=manifest, roots=[str(r) for r in roots],
                    heads=[capture(["git", "rev-parse", "HEAD"], r) for r in roots],
                    engine=sources, binaries=binaries,
                    cpu=platform.platform(), affinity=sorted(os.sched_getaffinity(0)),
                    governor=governor.read_text().strip() if governor.exists() else "unavailable",
                    memory=Path("/sys/fs/cgroup/memory.max").read_text().strip(),
                    rustflags=os.environ.get("RUSTFLAGS", ""), seed=24301,
                    matching=args.matching, probe=args.probe)
    (out / "environment.json").write_text(json.dumps(metadata, indent=2))
    groups = MATCH if args.matching else BASELINE
    for phase in ["noise", "pair"]:
        for n in range(5):
            for profile, flags in PROFILES.items():
                for side in [n % 2, 1 - n % 2]:
                    index = side if phase == "pair" else 0
                    root = roots[index]
                    folder = out / f"{phase}-{n}-{profile}-{side}"
                    folder.mkdir()
                    target = targets[index] / profile
                    env = dict(os.environ, CARGO_TARGET_DIR=str(target), RAYON_NUM_THREADS="1",
                               CRITERION_HOME=str(folder))
                    print(time.strftime("%T"), folder.name, flush=True)
                    with (folder / "commands.log").open("w") as log:
                        if args.probe:
                            binary = target / "release/examples/baseline_probe"
                            if hashlib.sha256(binary.read_bytes()).hexdigest() != binaries[f"{index}-{profile}"]:
                                raise ValueError("probe executable changed during measurement")
                            cmd = [str(binary), str(folder)]
                            print(cmd, file=log, flush=True)
                            subprocess.run(cmd, cwd=root, env=env, stdout=log, stderr=log, check=True)
                        else:
                            for bench, (pattern, count) in groups.items():
                                cmd = ["cargo", "bench", "--locked", "-p", "adblock", *flags,
                                       "--bench", "bench_" + bench, "--", "--noplot", "--nresamples",
                                       "1000", "--quick", "--measurement-time", "0.1"]
                                if pattern:
                                    cmd.append(pattern)
                                print(cmd, file=log, flush=True)
                                before = len(list(folder.rglob("new/sample.json")))
                                subprocess.run(cmd, cwd=root, env=env, stdout=log, stderr=log, check=True)
                                if len(list(folder.rglob("new/sample.json"))) != before + count:
                                    raise ValueError(f"missing or unexpected workloads in {bench}")
    for root, digest in zip(roots, sources, strict=True):
        if source_digest(root) != digest or inputs(root) != manifest:
            raise ValueError("input drift during benchmark")
    (out / "complete").touch()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    parser.add_argument("--roots", nargs=2, type=Path, required=True)
    parser.add_argument("--targets", nargs=2, type=Path, required=True)
    parser.add_argument("--matching", action="store_true")
    parser.add_argument("--probe", action="store_true")
    run(parser.parse_args())
