use criterion::*;

#[path = "../tests/baseline/redirect.rs"]
mod redirect;

fn redirect_performance(c: &mut Criterion) {
    let live = std::fs::read_to_string("data/live-filters.txt")
        .expect("run node data/fetch-live-lists.js first");
    assert!(!live.is_empty());
    let fixed = redirect::workloads("");
    let loaded = redirect::workloads(&live);
    redirect::verify(&fixed);
    redirect::verify(&loaded);

    let mut group = c.benchmark_group("redirect_performance");
    group.sample_size(10);
    for (name, set) in [("fixed", fixed), ("live", loaded)] {
        for workload in set {
            group.throughput(Throughput::Elements(workload.requests().len() as u64));
            group.bench_function(format!("{name}-{}", workload.spelling), |b| {
                b.iter(|| {
                    for req in workload.requests() {
                        std::hint::black_box(workload.engine.check_network_request(req));
                    }
                })
            });
        }
    }
    group.finish();
}

criterion_group!(benches, redirect_performance);
criterion_main!(benches);
