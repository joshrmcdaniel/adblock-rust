"""Development-only, locked Firefox-profile capture. No runtime or npm dependencies."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tarfile
from tempfile import TemporaryDirectory
from urllib.request import urlopen

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CACHE = ROOT / "ignored/ubo-reference"
LOCK = HERE / "reference.lock"
FIXTURES = ROOT / "tests/parity/fixtures.json"
OBSERVATIONS = FIXTURES.parent / "observations/ubo-1.78.2.jsonl"


def check(data, digest, label):
    if sha256(data).hexdigest() != digest:
        raise ValueError(f"Changed input {label}")


def prepare(pin, online):
    CACHE.mkdir(exist_ok=True, parents=True)
    for name, info in pin["archives"].items():
        path = CACHE / name
        if online and not path.exists():
            with urlopen(info["url"], timeout=90) as response:
                data = response.read()
            check(data, info["sha256"], name)
            path.write_bytes(data)
        check(path.read_bytes(), info["sha256"], name)
    for name, digest in pin["inputs"].items():
        check((ROOT / name).read_bytes(), digest, name)
    version = subprocess.check_output(["node", "--version"], text=True).strip()
    if version != pin["node"]:
        raise ValueError(f"Node {version} does not match {pin['node']}")


def capture(pin):
    with TemporaryDirectory(dir=CACHE) as folder:
        with tarfile.open(CACHE / "ubo.tar.gz") as archive:
            archive.extractall(folder, filter="data")
        root = Path(folder) / ("uBlock-" + pin["commit"])
        if not (root / "src/js/pagestore.js").is_file():
            raise ValueError("Full source required")
        cases = json.loads(FIXTURES.read_bytes())["cases"]
        if not cases or len({c["id"] for c in cases}) != len(cases):
            raise ValueError("Empty or duplicate fixture IDs")
        digest = sha256(LOCK.read_bytes()).hexdigest()

        def one(i):
            cmd = ["node", HERE / "capture.mjs", root, CACHE / "public_suffix_list.dat",
                   FIXTURES, digest, str(i)]
            result = subprocess.check_output(cmd, timeout=30,
                env={"PATH": os.environ["PATH"], "TZ": "UTC", "LANG": "C.UTF-8"})
            row = json.loads(result)
            if row["id"] != cases[i]["id"] or row["pin"] != digest:
                raise ValueError("Unexpected observation identity")
            return result

        # Reusing the same tokenizer across rule sets can change the next decision.
        with ThreadPoolExecutor(4) as pool:
            return b"".join(pool.map(one, range(len(cases))))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["prepare", "verify", "refresh"])
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    pin = json.loads(LOCK.read_bytes())
    prepare(pin, args.command == "prepare")
    if args.command == "prepare":
        return
    first = capture(pin)
    prepare(pin, False)
    if first != capture(pin):
        raise ValueError("Independent observations differ")
    if args.command == "verify":
        if OBSERVATIONS.read_bytes() != first:
            raise ValueError("Compare old and new observations with refresh before review")
    else:
        if not args.output:
            parser.error("refresh requires a new --output path")
        with args.output.open("xb") as out:
            out.write(first)
        if OBSERVATIONS.exists():
            def index(data):
                return {row["id"]: row for row in map(json.loads, data.splitlines())}
            old, new = index(OBSERVATIONS.read_bytes()), index(first)
            for key in sorted(old.keys() | new.keys()):
                a, b = old.get(key, {}), new.get(key, {})
                print(key, [k for k in sorted(a.keys() | b.keys()) if a.get(k) != b.get(k)])
    print("Two identical captures", len(first.splitlines()), sha256(first).hexdigest())


if __name__ == "__main__":
    main()
