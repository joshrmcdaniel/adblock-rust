use criterion::*;

#[path = "../tests/baseline/ledger.rs"]
pub mod ledger;
use ledger::{BrowserRequest, REQUESTS, Rows};

use adblock::Engine;
use adblock::request::Request;
use adblock::url_parser::parse_url;

#[path = "../tests/test_utils.rs"]
mod test_utils;
use test_utils::rules_from_lists;

fn bench_rule_matching(
    engine: &Engine,
    name: &'static str,
    requests: &Rows<BrowserRequest>,
) -> u32 {
    let mut matches = 0;
    requests.run(name, |id, row| {
        matches += u32::from(
            engine
                .check_network_request(&row.request(id))
                .should_block(),
        );
    });
    matches
}

fn bench_matching_only(engine: &Engine, name: &'static str, requests: &Rows<Request>) -> u32 {
    let mut matches = 0;
    requests.run(name, |_, req| {
        matches += u32::from(engine.check_network_request(req).should_block());
    });
    matches
}

type ParsedRequest = (String, String, String, String, bool);

fn match_preparsed(
    engine: &Engine,
    (url, host, source, kind, third_party): &ParsedRequest,
) -> bool {
    let request = Request::new_preparsed(url, host, source, kind, *third_party, "");
    engine.check_network_request(&request).should_block()
}

fn bench_rule_matching_browserlike(
    engine: &Engine,
    name: &'static str,
    requests: &Rows<ParsedRequest>,
) -> u32 {
    let mut matches = 0;
    requests.run(name, |_, req| {
        matches += u32::from(match_preparsed(engine, req));
    });
    matches
}

fn parsed() -> Rows<Request> {
    REQUESTS.load::<BrowserRequest>().map(|id, r| r.request(id))
}

fn rule_match(c: &mut Criterion) {
    let mut group = c.benchmark_group("rule-match");

    let requests = REQUESTS.load::<BrowserRequest>();
    let elep_req = requests.clone();
    let el_req = requests.clone();
    let slim_req = requests.clone();
    let requests_len = REQUESTS.count as u64;

    group.throughput(Throughput::Elements(requests_len));
    group.sample_size(10);

    group.bench_function("el+ep", move |b| {
        let rules = rules_from_lists([
            "data/easylist.to/easylist/easylist.txt",
            "data/easylist.to/easylist/easyprivacy.txt",
        ]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching(&engine, "match-elep", &elep_req))
    });
    group.bench_function("easylist", move |b| {
        let rules = rules_from_lists(["data/easylist.to/easylist/easylist.txt"]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching(&engine, "match-el", &el_req))
    });
    group.bench_function("slimlist", move |b| {
        let rules = rules_from_lists(["data/slim-list.txt"]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching(&engine, "match-slim", &slim_req))
    });

    group.finish();
}

fn rule_match_parsed_el(c: &mut Criterion) {
    let mut group = c.benchmark_group("rule-match-parsed");

    let rules = rules_from_lists(["data/easylist.to/easylist/easylist.txt"]);
    let requests_parsed = parsed();
    let requests_len = REQUESTS.count as u64;
    let engine = Engine::new_with_list_text(rules);

    group.throughput(Throughput::Elements(requests_len));
    group.sample_size(10);

    group.bench_function("easylist", move |b| {
        b.iter(|| bench_matching_only(&engine, "parsed-el", &requests_parsed))
    });

    group.finish();
}

fn rule_match_parsed_elep_slimlist(c: &mut Criterion) {
    let mut group = c.benchmark_group("rule-match-parsed");

    let full_rules = rules_from_lists([
        "data/easylist.to/easylist/easylist.txt",
        "data/easylist.to/easylist/easyprivacy.txt",
    ]);
    let engine = Engine::new_with_list_text(full_rules);

    let requests_parsed = parsed();
    let requests_len = REQUESTS.count as u64;

    let slim_rules = rules_from_lists(["data/slim-list.txt"]);
    let slim_engine = Engine::new_with_list_text(slim_rules);

    let requests_parsed_copy = parsed();

    group.throughput(Throughput::Elements(requests_len));
    group.sample_size(10);

    group.bench_function("el+ep", move |b| {
        b.iter(|| bench_matching_only(&engine, "parsed-elep", &requests_parsed))
    });
    group.bench_function("slimlist", move |b| {
        b.iter(|| bench_matching_only(&slim_engine, "parsed-slim", &requests_parsed_copy))
    });

    group.finish();
}

fn rule_match_browserlike_comparable(c: &mut Criterion) {
    let mut group = c.benchmark_group("rule-match-browserlike");

    let requests = REQUESTS.load::<BrowserRequest>();
    let requests_len = REQUESTS.count as u64;

    group.throughput(Throughput::Elements(requests_len));
    group.sample_size(10);

    let requests = requests.map(|id, r| {
        let url = parse_url(&r.url.to_ascii_lowercase())
            .unwrap_or_else(|| panic!("requests.json#{id} destination"));
        let source = parse_url(&r.frame_url.to_ascii_lowercase());
        assert!(
            r.source().is_empty() || source.is_some(),
            "requests.json#{id} source"
        );
        let third_party = source.as_ref().is_none_or(|s| s.domain() != url.domain());
        let host = url.hostname().to_owned();
        (
            url.url,
            host,
            source.map(|s| s.hostname().to_owned()).unwrap_or_default(),
            r.cpt,
            third_party,
        )
    });

    group.bench_function("el+ep", |b| {
        let rules = rules_from_lists([
            "data/easylist.to/easylist/easylist.txt",
            "data/easylist.to/easylist/easyprivacy.txt",
        ]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching_browserlike(&engine, "browser-elep", &requests))
    });
    group.bench_function("el", |b| {
        let rules = rules_from_lists(["data/easylist.to/easylist/easylist.txt"]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching_browserlike(&engine, "browser-el", &requests))
    });
    group.bench_function("slimlist", |b| {
        let rules = rules_from_lists(["data/slim-list.txt"]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching_browserlike(&engine, "browser-slim", &requests))
    });
    group.bench_function("brave-list", |b| {
        let rules = rules_from_lists(["data/brave/brave-main-list.txt"]);
        let engine = Engine::new_with_list_text(rules);
        b.iter(|| bench_rule_matching_browserlike(&engine, "browser-brave", &requests))
    });

    group.finish();
}

fn rule_match_first_request(c: &mut Criterion) {
    let mut group = c.benchmark_group("rule-match-first-request");

    group.sample_size(10);

    let request: ParsedRequest = (
        "https://example.com".to_string(),
        "example.com".to_string(),
        "example.com".to_string(),
        "document".to_string(),
        false,
    );

    group.bench_function("brave-list", |b| {
        b.iter_custom(|iters| {
            let mut total_time = std::time::Duration::ZERO;
            for _ in 0..iters {
                let rules = rules_from_lists(["data/brave/brave-main-list.txt"]);
                let engine = Engine::new_with_list_text(rules);

                // Measure only the matching time, skip setup and destruction
                let start_time = std::time::Instant::now();
                std::hint::black_box(match_preparsed(&engine, &request));
                total_time += start_time.elapsed();
            }
            total_time
        })
    });

    group.finish();
}

criterion_group!(
    benches,
    rule_match,
    rule_match_parsed_el,
    rule_match_parsed_elep_slimlist,
    rule_match_browserlike_comparable,
    rule_match_first_request,
);
criterion_main!(benches);
