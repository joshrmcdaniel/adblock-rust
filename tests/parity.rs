//! Offline replay. The pinned development adapter is never invoked here.
#![cfg(all(feature = "embedded-domain-resolver", feature = "full-regex-handling"))]

use adblock::{
    Engine, FilterSet,
    lists::{FilterParseError, ParseOptions, parse_filter},
    request::Request,
    resources::{MimeType, PermissionMask, Resource, ResourceType},
};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Rows = BTreeMap<String, Value>;

#[derive(Deserialize)]
struct Corpus {
    sources: BTreeMap<String, Source>,
    cases: Vec<Case>,
}
#[derive(Deserialize)]
struct Source {
    tier: String,
    grants: u8,
    rules: Vec<String>,
}
#[derive(Deserialize)]
struct Case {
    id: String,
    family: String,
    polarity: u8,
    lists: Vec<String>,
    request: Facts,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Facts {
    url: String,
    length: usize,
    source: String,
    r#type: String,
    method: Option<String>,
    top: Option<String>,
    opener: Option<String>,
    dns: Option<Value>,
    request_headers: Option<Vec<Header>>,
    response_headers: Option<Vec<Header>>,
    resources: Vec<String>,
    response: Option<Body>,
}
#[derive(Deserialize)]
struct Header {
    name: String,
    value: String,
}
#[derive(Deserialize)]
struct Body {
    length: usize,
    base64: String,
}

fn run(input: &Corpus, c: &Case, profile: &Value) -> Value {
    let baseline = run_mode(input, c, profile, true, true);
    for (debug, optimize) in [(true, true), (false, true), (true, false), (false, false)] {
        let variant = run_mode(input, c, profile, debug, optimize);
        for key in [
            "admission",
            "blocked",
            "important",
            "exception",
            "redirect",
            "rewrite",
        ] {
            assert_eq!(
                baseline[key], variant[key],
                "{} {key} debug={debug} optimize={optimize}",
                c.id
            );
        }
    }
    baseline
}

fn run_mode(input: &Corpus, c: &Case, profile: &Value, debug: bool, optimize: bool) -> Value {
    let mut set = FilterSet::new(debug);
    let mut admission = Rows::new();
    for id in &c.lists {
        let source = &input.sources[id];
        assert!(matches!(source.tier.as_str(), "custom" | "subscription"));
        let opts = ParseOptions {
            permissions: PermissionMask::from_bits(source.grants),
            ..Default::default()
        };
        for (i, line) in source.rules.iter().enumerate() {
            let state = match parse_filter(line, debug, opts) {
                Ok(_) => "accepted",
                Err(FilterParseError::Comment | FilterParseError::Empty) => "ignored",
                Err(FilterParseError::Unsupported) => "unsupported",
                Err(FilterParseError::Network(
                    adblock::filters::network::NetworkFilterError::RemoveparamWithException
                    | adblock::filters::network::NetworkFilterError::EmptyRemoveparam,
                )) => "unsupported",
                Err(_) => "rejected",
            };
            admission.insert(format!("{id}:{}", i + 1), json!(state));
        }
        set.add_filter_list(source.rules.join("\n"), opts);
    }
    let r = &c.request;
    assert_eq!(r.url.len(), r.length);
    let mut engine = if optimize {
        Engine::new_with_filter_set(set)
    } else {
        Engine::new_with_filter_set_no_optimize(set)
    };
    let resources = r
        .resources
        .iter()
        .map(|name| {
            let res = profile["resources"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["name"] == *name)
                .unwrap();
            Resource {
                name: name.clone(),
                aliases: vec![res["alias"].as_str().unwrap().to_string()],
                kind: ResourceType::Mime(MimeType::from_extension(name)),
                content: BASE64_STANDARD.encode(res["body"].as_str().unwrap()),
                dependencies: vec![],
                permission: PermissionMask::from_bits(
                    res["permission"].as_u64().unwrap().try_into().unwrap(),
                ),
            }
        })
        .collect::<Vec<_>>();
    engine.use_resources(resources.clone());
    if let Some(body) = &r.response {
        assert_eq!(
            BASE64_STANDARD.decode(&body.base64).unwrap().len(),
            body.length
        );
    }
    for header in r
        .request_headers
        .iter()
        .chain(&r.response_headers)
        .flatten()
    {
        assert!(!header.name.is_empty() && !header.value.contains('\n'));
    }
    assert!(
        r.opener.is_none() && r.dns.is_none() && r.top.as_ref() == Some(&r.source),
        "extend caller context before enabling this fixture"
    );
    let req = Request::new(
        &r.url,
        &r.source,
        &r.r#type,
        r.method.as_deref().unwrap_or(""),
    )
    .unwrap();
    let result = engine.check_network_request(&req);
    let source = adblock::url_parser::parse_url(&r.source).unwrap();
    let preparsed = Request::new_preparsed(
        &r.url,
        &req.hostname,
        source.hostname(),
        &r.r#type,
        req.is_third_party,
        r.method.as_deref().unwrap_or(""),
    );
    let bytes = engine.serialize();
    let mut copy = Engine::default();
    copy.deserialize(&bytes).unwrap();
    let mut owner = Engine::default();
    // SAFETY: move this immutable, freshly produced Vec into the engine.
    unsafe { owner.deserialize_from_owner(bytes) }.unwrap();
    copy.use_resources(resources.clone());
    owner.use_resources(resources);
    for other in [&engine, &copy, &owner] {
        for request in [&req, &preparsed] {
            let check = other.check_network_request(request);
            assert_eq!(
                (
                    result.should_block(),
                    result.important,
                    result.exception.is_some(),
                    &result.redirect,
                    &result.rewritten_url
                ),
                (
                    check.should_block(),
                    check.important,
                    check.exception.is_some(),
                    &check.redirect,
                    &check.rewritten_url
                ),
                "{}",
                c.id
            );
        }
    }
    let rule = result
        .exception
        .as_ref()
        .or(result.filter.as_ref())
        .and_then(|e| e.source_location.as_ref())
        .map(|loc| {
            format!(
                "{}:{}",
                c.lists[loc.source_index as usize],
                loc.line_number + 1
            )
        });
    json!({"id":c.id, "admission":admission, "blocked":result.should_block(), "exception":result.exception.is_some(),
        "rule":rule, "important":result.important, "rewrite":result.rewritten_url, "redirect":result.redirect,
        "directives":null,"actions":null,"execution":null,"headers":null,"budget":null})
}

const FIXTURES: &str = include_str!("parity/fixtures.json");
const PROFILE: &str = include_str!("../tools/ubo-reference/profile.json");
const PIN: &str = include_str!("../tools/ubo-reference/reference.lock");
const EXPECTED: &str = include_str!("parity/expected.jsonl");
const DISPOSITIONS: &str = include_str!("parity/differences.json");

fn digest(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(bytes))
}

fn index(lines: &str) -> Rows {
    let mut rows = Rows::new();
    for line in lines.lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let id = row["id"].as_str().unwrap().to_owned();
        assert!(rows.insert(id.clone(), row).is_none(), "duplicate {id}");
    }
    rows
}

#[derive(Default, Debug)]
struct Comparison {
    different: Vec<String>,
    unavailable: Vec<String>,
}

fn compare(observation: &Value, actual: &Value, missing_method: bool) -> Comparison {
    let mut result = Comparison::default();
    let expected = &observation["decision"];
    for (key, value) in observation["rules"].as_object().unwrap() {
        let state = if value["compiled"] == true {
            "accepted"
        } else if value["parsed"] == "ignored" {
            "ignored"
        } else if value["parsed"] == "unsupported" {
            "unsupported"
        } else {
            "rejected"
        };
        if actual["admission"][key] != state {
            result.different.push(format!("admission:{key}"));
        }
    }
    for field in [
        "blocked",
        "exception",
        "important",
        "rule",
        "redirect",
        "rewrite",
        "directives",
        "headers",
        "actions",
        "execution",
        "budget",
    ] {
        let a = &actual[field];
        let e = &expected[field];
        let unavailable = match field {
            "rule" | "directives" | "actions" | "execution" | "budget" | "headers" => {
                a.is_null() || e.is_null()
            }
            _ => false,
        };
        if unavailable
            || (missing_method && matches!(field, "blocked" | "exception" | "important" | "rule"))
        {
            result.unavailable.push(field.into());
            continue;
        }
        if a == e {
            continue;
        }
        let label = match field {
            "blocked" if a == true => "incorrect-block",
            "blocked" => "missed-block",
            "exception" if a == true => "incorrect-allowance",
            "exception" => "missed-exception",
            "rewrite" if a.is_null() => "missing-rewrite",
            "rewrite" => "incorrect-rewrite",
            "rule" => "winner",
            "actions" => {
                let mut old = e
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>();
                let mut new = a
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>();
                old.sort();
                new.sort();
                if old == new {
                    "action-order"
                } else {
                    "action-payload"
                }
            }
            _ => field,
        };
        result.different.push(label.into());
    }
    result.different.sort();
    result
}

fn approved(book: &Value, id: &str, mut errors: Vec<String>) -> bool {
    let row = &book["cases"][id.trim_end_matches("-reverse")];
    if row.is_null() {
        return errors.is_empty();
    }
    let group = &book["groups"][row[0].as_str().unwrap()];
    let mut known = row.as_array().unwrap()[1..]
        .iter()
        .map(|s| s.as_str().unwrap())
        .collect::<Vec<_>>();
    known.sort();
    errors.sort();
    !known.is_empty()
        && errors == known
        && [&book["owner"], &group["reason"], &group["review"]]
            .iter()
            .all(|v| v.as_str().is_some_and(|s| !s.is_empty()))
}

#[derive(Default, Debug, serde::Serialize)]
struct Coverage {
    total: usize,
    comparable: usize,
    equal: usize,
    different: usize,
    unavailable: usize,
    positive: usize,
    near: usize,
}
impl Coverage {
    fn complete(&self) -> bool {
        self.comparable > 0
            && self.equal + self.different == self.comparable
            && self.positive > 0
            && self.near > 0
    }
}

fn observed(test: &Case, row: &Value) -> bool {
    let has = |stage: &str| row["layers"].as_array().unwrap().iter().any(|s| s == stage);
    has("static")
        && has("page")
        && (!row["decision"]["blocked"].as_bool().unwrap_or(false) || has("redirect"))
        && (test.family != "response" || test.request.response_headers.is_none() || has("headers"))
}

fn certified(field: &str, value: &Value) -> bool {
    match field {
        "query" => value["rewrite"].is_string(),
        "redirect" => value["redirect"].is_string(),
        _ => value["blocked"] == true || value["exception"] == true,
    }
}

fn check_manifest(observations: &str) {
    let lock: Value = serde_json::from_str(PIN).unwrap();
    for (key, data) in [
        ("tests/parity/fixtures.json", FIXTURES),
        ("tools/ubo-reference/profile.json", PROFILE),
        (
            "tools/ubo-reference/external.mjs",
            include_str!("../tools/ubo-reference/external.mjs"),
        ),
        (
            "tools/ubo-reference/capture.mjs",
            include_str!("../tools/ubo-reference/capture.mjs"),
        ),
        (
            "tools/ubo-reference/reference.py",
            include_str!("../tools/ubo-reference/reference.py"),
        ),
    ] {
        assert_eq!(lock["inputs"][key], digest(data.as_bytes()), "input {key}");
    }
    let ledger: Value = serde_json::from_str(include_str!("parity/replay.lock")).unwrap();
    for (key, contents) in [
        ("pin", PIN),
        ("expected", EXPECTED),
        ("observations", observations),
        ("differences", DISPOSITIONS),
    ] {
        assert_eq!(
            ledger[key],
            digest(contents.as_bytes()),
            "review changed {key}"
        );
    }
}

#[test]
fn offline_replay() {
    let input: Corpus = serde_json::from_str(FIXTURES).unwrap();
    let policy: Value = serde_json::from_str(DISPOSITIONS).unwrap();
    let profile: Value = serde_json::from_str(PROFILE).unwrap();
    let mut expected = index(EXPECTED);
    let observations =
        std::fs::read_to_string("tests/parity/observations/ubo-1.78.2.jsonl").unwrap_or_default();
    let mut reference = index(&observations);
    let mut totals: BTreeMap<String, Coverage> = BTreeMap::new();
    let mut fields: BTreeMap<String, usize> = [
        "admission",
        "incorrect-block",
        "missed-block",
        "incorrect-allowance",
        "missed-exception",
        "winner",
        "important",
        "redirect",
        "missing-rewrite",
        "incorrect-rewrite",
        "action-order",
        "action-payload",
        "directives",
        "headers",
        "execution",
        "budget",
        "budget-abort",
    ]
    .into_iter()
    .map(|key| (key.to_owned(), 0))
    .collect();
    let mut stages: BTreeMap<String, Coverage> = BTreeMap::new();
    let mut report = String::new();
    let mut failures = vec![];
    let raw: Value = serde_json::from_str(FIXTURES).unwrap();
    for (i, c) in input.cases.iter().enumerate() {
        let id = &c.id;
        let baseline = expected
            .remove(id)
            .unwrap_or_else(|| panic!("missing fork expectation {id}"));
        let actual = run(&input, c, &profile);
        if actual != baseline {
            failures.push(format!("B to candidate {id}: {baseline} -> {actual}"));
        }
        let family = totals.entry(c.family.clone()).or_default();
        family.total += 1;
        let Some(row) = reference.remove(id) else {
            family.unavailable += 1;
            failures.push(format!(
                "{id}: unverified reference, fork decision {actual}"
            ));
            continue;
        };
        assert_eq!(row["pin"], digest(PIN.as_bytes()), "{id} stale pin");
        assert_eq!(
            row["input"],
            digest(raw["cases"][i].to_string().as_bytes()),
            "{id} fixture"
        );
        assert!(
            row["rules"]
                .as_object()
                .unwrap()
                .keys()
                .eq(actual["admission"].as_object().unwrap().keys()),
            "{id} rule identities"
        );
        assert_eq!(row["profile"], profile["name"]);
        assert_eq!(row["lists"], json!(c.lists));
        assert_eq!(row["method"], json!(c.request.method));
        assert!(observed(c, &row), "{id} missing layer");
        let missing = c.request.method.as_deref().unwrap_or("").is_empty();
        let result = compare(&row, &actual, missing);
        if !approved(&policy, id, result.different.clone()) {
            failures.push(format!("reference to candidate {id}: {result:?}"));
        }
        for label in &result.different {
            *fields
                .entry(label.split(':').next().unwrap().to_string())
                .or_default() += 1;
        }
        for name in &result.unavailable {
            *fields.entry(format!("unavailable-{name}")).or_default() += 1;
        }
        for (stage, keys) in [
            ("admission", &["admission"][..]),
            ("network", &["blocked", "exception", "important"][..]),
            ("attribution", &["rule"][..]),
            ("redirect", &["redirect"][..]),
            ("edit", &["rewrite"][..]),
            ("directives", &["directives"][..]),
            ("headers", &["headers"][..]),
            ("selection", &["actions"][..]),
            ("execution", &["execution"][..]),
            ("budget", &["budget"][..]),
        ] {
            let count = stages.entry(format!("{}/{stage}", c.family)).or_default();
            count.total += 1;
            if result
                .unavailable
                .iter()
                .any(|k| keys.contains(&k.as_str()))
            {
                count.unavailable += 1;
            } else {
                count.comparable += 1;
                let equal = if stage == "admission" {
                    !result.different.iter().any(|d| d.starts_with("admission:"))
                } else {
                    keys.iter().all(|key| actual[key] == row["decision"][key])
                };
                if equal {
                    count.equal += 1;
                } else {
                    count.different += 1;
                }
            }
        }
        if actual["budget"] == true {
            *fields.get_mut("budget-abort").unwrap() += 1;
        }
        let unsupported = actual["admission"]
            .as_object()
            .unwrap()
            .values()
            .filter(|v| *v == "unsupported")
            .count();
        *fields.entry("unsupported".into()).or_default() += unsupported;
        *fields.entry("missing-context".into()).or_default() +=
            usize::from(missing || c.family == "response" && c.request.response_headers.is_none());
        *fields.entry("intentional".into()).or_default() +=
            usize::from(!result.different.is_empty());
        if missing || c.family == "response" || c.family == "scope" {
            family.unavailable += 1;
        } else {
            family.comparable += 1;
            if result.different.is_empty() {
                family.equal += 1;
                if c.polarity == 1
                    && certified(&c.family, &actual)
                    && certified(&c.family, &row["decision"])
                {
                    family.positive += 1;
                }
                if c.polarity == 0
                    && !certified(&c.family, &actual)
                    && !certified(&c.family, &row["decision"])
                {
                    family.near += 1;
                }
            } else {
                family.different += 1;
            }
        }
        let detail = json!({"id":id,"family":c.family,"B":baseline,"candidate":actual,"reference":row["decision"],
            "differences":result.different,"unavailable":result.unavailable,"stage":row["layers"]});
        report.push_str(&format!("{detail}\n"));
    }
    assert!(
        expected.is_empty() && reference.is_empty(),
        "removed or extra fixtures"
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    check_manifest(&observations);
    for name in ["terminal", "method", "literal", "query", "redirect"] {
        assert!(
            totals[name].complete(),
            "insufficient {name} coverage {:?}",
            totals[name]
        );
    }
    println!(
        "B-to-candidate {} unchanged. M-to-topic inapplicable for fork-only replay.",
        input.cases.len()
    );
    println!(
        "reference-to-candidate {}",
        json!({"families":totals,"fields":fields,"stages":stages})
    );
    if let Some(path) = std::env::var_os("ADBLOCK_PARITY_OUT") {
        std::fs::write(path, report).unwrap();
    }
}

#[test]
fn comparison_controls() {
    let reference = json!({"rules":{},"decision":{"blocked":false,"exception":true,"rule":"a:1","directives":["allow"],"actions":[1,2],"rewrite":"?x=1"}});
    for (key, value, label) in [
        ("exception", json!(false), "missed-exception"),
        ("directives", json!([]), "directives"),
        ("rule", json!("b:1"), "winner"),
        ("actions", json!([2, 1]), "action-order"),
        ("actions", json!([1, 3]), "action-payload"),
        ("rewrite", json!("?x=2"), "incorrect-rewrite"),
    ] {
        let mut changed = reference["decision"].clone();
        changed[key] = value;
        let diff = compare(&reference, &changed, false);
        assert_eq!(diff.different, [label]);
        assert!(!approved(&json!({}), "changed", diff.different));
    }
    assert!(
        !Coverage {
            equal: 2,
            comparable: 2,
            near: 2,
            ..Default::default()
        }
        .complete()
    );
    let input: Corpus = serde_json::from_str(FIXTURES).unwrap();
    let response = input.cases.iter().find(|c| c.id == "response-hit").unwrap();
    assert!(!observed(response, &json!({"layers":["static","page"]})));
    assert!(!observed(response, &json!({"layers":["static"]})));
    let mut rows = index(EXPECTED);
    let complete = |data: &Rows| {
        input.cases.len() == data.len() && input.cases.iter().all(|c| data.contains_key(&c.id))
    };
    assert!(complete(&rows));
    assert!(rows.remove("named-callback").is_some());
    assert!(!complete(&rows));
    assert!(!certified("query", &json!({"rewrite":null})));
    assert!(certified(
        "query",
        &json!({"rewrite":"https://example.test/"})
    ));
}
