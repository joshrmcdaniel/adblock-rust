"""Summarize independent pairs. Leave the original Criterion and probe samples intact."""
import json
import math
from pathlib import Path
import random
from statistics import median
import sys

from measure import BASELINE, MATCH, PROFILES


def read(folder, profile, settings):
    if not settings["probe"]:
        results = {}
        for sample in sorted(folder.rglob("new/sample.json")):
            data = json.loads(sample.read_text())
            name = json.loads(sample.with_name("benchmark.json").read_text())["full_id"]
            ns = [v/n for v, n in zip(data["times"], data["iters"], strict=True)]
            # Criterion quick mode pads one long invocation with its next float.
            results[name] = ns[0] if data["sampling_mode"] == "Flat" else median(ns)
        groups = MATCH if settings["matching"] else BASELINE
        if len(results) != sum(count for _, count in groups.values()):
            raise ValueError(f"{folder}: missing samples")
        return results
    results = {}
    for line in (folder / "commands.log").read_text().splitlines():
        if line.startswith(("[", "redirect ")):
            continue
        name, value = line.split()
        results[name] = float(value)
    workloads = {"ordinary", "query", "construct", "hit", "miss", "exception",
                 "repeated", "distinct", "late", "cosmetic"}
    workloads.update(f"redirect_{key}_{i}" for key in ["domain", "from"] for i in range(6))
    if profile == "threaded":
        workloads.update(f"ordinary_{n}_{i}" for n in (2, 4) for i in range(n))
    for name in sorted(workloads):
        values = sorted(json.loads((folder / (name + ".json")).read_text()))
        if len(values) < 10000 or not results[f"{name}_req_s"]:
            raise ValueError(f"{folder}: missing or empty {name}")
        for p in [50, 95, 99]:
            results[f"{name}_p{p}"] = values[math.ceil(len(values) * p / 100)-1]
    return results


def paired(rows, rng):
    left, right = zip(*rows)
    changes = [100 * (b / a - 1) for a, b in rows]
    bootstrap = sorted(median(rng.choices(changes, k=len(changes))) for _ in range(5000))
    return dict(control=median(left), candidate=median(right), delta=median(changes),
                low=bootstrap[125], high=bootstrap[-126], spread=max(map(abs, changes)))


def report(out):
    if not (out / "complete").is_file():
        raise ValueError("incomplete benchmark series")
    settings = json.loads((out / "environment.json").read_text())
    rng = random.Random(settings["seed"])
    summary = {}
    for profile in PROFILES:
        raw = {(phase, n, side): read(out / f"{phase}-{n}-{profile}-{side}", profile, settings)
               for phase in ["noise", "pair"] for n in range(5) for side in range(2)}
        summary[profile] = {}
        for name in sorted(set().union(*raw.values())):
            metrics = {phase: paired([(raw[phase, n, 0][name],raw[phase, n, 1][name])
                                      for n in range(5)], rng) for phase in ["noise", "pair"]}
            summary[profile][name] = metrics
            result = metrics["pair"]
            threshold = 10 if ("p99" in name or name in {
                "cold_ns", "compile_ns", "debug_compile_ns", "rebuild_ns", "first_ns",
                "owner_ns", "copy_ns", "replacement_peak_kib"} or name.startswith(
                    ("blocker_new/", "blocker-deserialization/", "rule-match-first-request/"))) else 5
            if name.endswith("_req_s"):
                worse = result["delta"] < 0 and result["high"] < 0
            else:
                worse = result["delta"] > 0 and result["low"] > 0
            if worse and abs(result["delta"]) > max(threshold, metrics["noise"]["spread"]):
                print("review", profile, name, metrics)
    (out / "summary.json").write_text(json.dumps(summary, indent=2))
    return summary


if __name__ == "__main__":
    for directory in sys.argv[1:]:
        report(Path(directory))
