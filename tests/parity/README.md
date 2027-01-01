# Offline rule comparison

```sh
cargo test --locked -p adblock --test parity -- --nocapture
ADBLOCK_PARITY_OUT=ignored/parity.jsonl cargo test --locked -p adblock --release --test parity -- --nocapture
```

Use a distinct report path per profile. Default and threaded full-regex
profiles need no JS or downloads after Cargo preparation. The suite uses
one ordered FilterSet per case and derives rule IDs from source and
one-based line. A missing observation still runs the fork check and
reports the reference as unverified. CI fails incomplete coverage.
The historical uBlock threshold and full request replay remain separate.

## Inputs and outcomes

- `fixtures.json` version 1 holds active sources, tiers, grants, flags,
  the separate conditional preprocessing example, and ordered lists per
  case. URL strings retain exact UTF-8 bytes and byte length. Body bytes use
  length and base64. Ordered header pairs preserve duplicates. An empty
  array, empty string and null carry distinct evidence. Top, opener and
  DNS facts are explicit. The current fork supports this profile's default
  top context and no extra DNS or opener policy.
- `expected.jsonl` is the independent fork regression contract on
  a65a9a7be267efc27f6ae78ee741e9b57e382174. Use the same runner on
  the original engine before accepting a fork change. This is a measured
  starting point. It does not assert that an inherited difference is correct.
- `observations/ubo-1.78.2.jsonl` records the [reference](../../tools/ubo-reference/README.md).
  Each pin is the digest of the full reference lock. The per-case input
  hash covers the key-sorted JSON serialization of that case. The fixture file digest
  also binds source text and rules. Static, page, modifier and header
  observations have separate fields. Never substitute candidate results.
- `differences.json` names each reviewed mismatch, owner, reason and
  review trigger. An entry covers its reverse-order twin as well. Unknown
  differences and stale dispositions on active cases fail. `replay.lock`
  pins those records and both contracts independently.
- The report counts comparable, equal, different and unassessable cases
  per family and stage. An unknown winner stays unattributed. A correct
  boolean is insufficient to prove the winning rule or response effects.
  Neither budget enforcement nor response execution is claimed. Missing
  method and response facts keep the corresponding checks unassessable.

## Initial scope and reproduction

The 72 cases cover four handoff families plus method and resource controls.
The minimized `named-callback` case needs only the state-removal rule and
the corresponding scoped exemption. The fork drops state while uBO keeps
it. Both list orders, the other path, removal alone and an unrelated rule
isolate the failure. For the absolute DNS callback the reference removes
the query. The intended fork policy preserves it. The current blanket
syntax is unsupported, so preserving it here cannot establish exemption
support. Empty, dotted and IDNA-erased scopes and header controls have no
family-wide parity claim. Literal edits require an actual rewrite and
a near miss. Modifier selection and execution are separate.

The standalone `query.rs` probe times existing named literal hit, miss,
duplicates and late position only. Build with rustc 2024 edition and
-O against each release adblock and serde_json rlib using the same
dependency search paths as Cargo. Run five alternating pairs after five
self-pairs. Each process validates the output during 512 warmups and
10,000 measured requests per case. Record samples outside the checkout.
Blanket operations, query exemptions, regex selectors, limits and their
counters need the corresponding features before positive timing claims.

The matching blocker for the uppercase callback misses on the fork.
Removing the query rules in isolation gives the same missed host block.
The lowercase spelling and a type-only block both block, in either order.
The latter has no diagnostic rule location on the control. The winner
column only compares attributable network winners. Directive and
modifier selection remain unassessable without equivalent engine output.
For each case replay checks repeated compilation, debug and optimization
combinations, both request constructors and both local restore paths
after attaching resources. Diagnostics use the optimized debug build.
