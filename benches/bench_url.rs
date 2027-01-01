use adblock::url_parser::parse_url;
use criterion::*;
use std::hint::black_box;

#[path = "../tests/baseline/ledger.rs"]
pub mod ledger;
use ledger::{BrowserRequest, REQUESTS};

fn throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("throughput-request");
    let rows = REQUESTS.load::<BrowserRequest>();
    group.throughput(Throughput::Elements(REQUESTS.count as u64));
    group.sample_size(10);
    for name in ["new", "create"] {
        group.bench_function(name, |b| {
            b.iter(|| {
                rows.run(name, |id, r| {
                    black_box(r.request(id));
                })
            })
        });
    }
    group.bench_function("hostname+domain extract", |b| {
        b.iter(|| {
            rows.run("extract", |id, r| {
                black_box(
                    parse_url(&r.url).unwrap_or_else(|| panic!("requests.json#{id} destination")),
                );
                // Empty and opaque sources intentionally have no network hostname.
                let source = parse_url(&r.frame_url);
                assert!(
                    r.source().is_empty() || source.is_some(),
                    "requests.json#{id} source"
                );
                black_box(source);
            })
        })
    });
    group.finish();
}

criterion_group!(benches, throughput);
criterion_main!(benches);
