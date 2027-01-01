# Capturing a Firefox capability profile

Run from the repository root with Python 3.12 and Node 22.14.0. Use
the official runtime for the build host. This adapter has no third-party
npm dependencies. It runs uBO's full source in a synthetic Firefox context.
It does not launch a browser, load subscriptions, execute response bodies
or represent Firefox's own network stack.

```sh
python3 tools/ubo-reference/reference.py prepare
python3 tools/ubo-reference/reference.py verify
```

Preparation downloads the exact source archive and PSL under
`ignored/ubo-reference/`. The second step is offline. The runner verifies
every input against [reference.lock](reference.lock), including itself.
It unpacks into two fresh directories, creates one clean process per case
per pass and requires byte-identical output matching the committed file.
Even a repeated URL needs fresh state. Reusing a tokenizer after changing
lists gave a different result on the erased-scope exception control.

[profile.json](profile.json) pins Firefox preprocessing, capabilities,
trusted tokens, synthetic text, alias and permissions. The uBO PSL
implementation receives the locked full suffix list. The adapter invokes
the actual parser, compiler, list writer and reader, filtering context,
static matcher, dynamic engines with empty policy, PageStore and redirect
engine. For requests with both header observations it also exercises
PageStore header matching in response/request order if the request reached
the response stage. An absent method is passed as unknown and never inferred
as GET. The separate final preprocessing pass checks the active line.
The small loader substitutes tab identity, a disabled trust policy, logging
and browser UI sinks. There is no browser storage or resource fetch.
Unsupported permissions must be modeled before enabling nonzero grants.

## Refresh

Verify the upstream tag's full commit and tree before editing the lock.
Hash the source and suffix files using `sha256sum`. Review changes to
each pinned input and update its digest in the lock. Retain the old
lock and observations together. For changed archives, move the previous
ignored download out of the cache before preparing again. Then run

```sh
python3 tools/ubo-reference/reference.py prepare
python3 tools/ubo-reference/reference.py refresh --output ignored/proposed.jsonl
git diff --no-index tests/parity/observations/ubo-1.78.2.jsonl ignored/proposed.jsonl
```

Refresh refuses to overwrite an existing file. It compares IDs and changed
fields against the previous observations. Review additions, omissions,
stage coverage, trust, ordered inputs and every decision before accepting a
new versioned file. Keep the independent fork expectation changes separate.
Update the paths for a new pin, review the four SHA-256s in
`tests/parity/replay.lock`, then run both verification commands and Rust
replay. Roll back the runner, lock and observations as a unit on drift.
Keep independent Rust regressions. The reference workflow runs on relevant
PRs, master and release branch pushes, and all tag pushes. Use verification for each release candidate.

## Notices

The original [uBlock Origin source](https://github.com/gorhill/uBlock/tree/6e0acf8de00de87d8982f14ae58a4fdcab258b19)
is copyright Raymond Hill and contributors, GPL-3.0-or-later per its
module notices. See LICENSE.txt in the prepared archive. The
[Public Suffix List](https://github.com/publicsuffix/list/blob/c3fc87ac38bd6b421d5d767147f99f87e15e1fcc/public_suffix_list.dat)
is available under MPL-2.0. Those downloads stay in the ignored cache.
The committed inputs use synthetic URLs and resource bytes. The observed
decisions contain no bundled upstream implementation or subscriptions.
