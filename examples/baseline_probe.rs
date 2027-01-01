//! Linux companion to Criterion. One new process per side of each pair.
use adblock::{Engine, FilterSet, request::Request};
use std::{fs, hint::black_box, path::Path, time::Instant};

#[path = "../tests/baseline/redirect.rs"]
mod redirect;

fn timed<T>(name: &str, action: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = action();
    println!("{name}_ns {}", start.elapsed().as_nanos());
    value
}

fn memory(field: &str) -> usize {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find_map(|line| line.strip_prefix(field))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn cpu_ns() -> u64 {
    // Force a scheduling boundary outside the wall-time interval. Linux can
    // otherwise report a stale tick for loops shorter than a time slice.
    std::thread::sleep(std::time::Duration::from_millis(1));
    fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn samples<T>(dir: &Path, name: &str, action: impl Fn() -> T) {
    for _ in 0..512 {
        black_box(action());
    }
    let mut times = Vec::with_capacity(10_000);
    let cpu = cpu_ns();
    let wall = Instant::now();
    for _ in 0..10_000 {
        let start = Instant::now();
        black_box(action());
        times.push(start.elapsed().as_nanos() as u64);
    }
    let elapsed = wall.elapsed().as_nanos();
    let charged = cpu_ns() - cpu;
    assert!(charged > 0, "per-thread CPU clock unavailable");
    println!("{name}_req_s {}", 10_000_000_000_000u128 / elapsed);
    println!("{name}_cpu_ns {}", charged as f64 / 10_000.0);
    fs::write(
        dir.join(format!("{name}.json")),
        serde_json::to_vec(&times).unwrap(),
    )
    .unwrap();
}

fn request(host: &str, path: &str) -> Request {
    Request::new(
        &format!("https://{host}/{path}"),
        "https://publisher.test/",
        "script",
        "get",
    )
    .unwrap()
}

fn main() {
    let dir = std::env::args_os().nth(1).expect("output directory");
    let dir = Path::new(&dir);
    let start = Instant::now();
    let mut list = fs::read_to_string("data/brave/brave-main-list.txt").unwrap();
    list.push('\n');
    let build = |debug| {
        let mut set = FilterSet::new(debug);
        set.add_filter_list(list.clone(), Default::default());
        Engine::new_with_filter_set(set)
    };
    let engine = timed("compile", || build(false));
    let script = request("cdn.test", "file.js");
    timed("first", || engine.check_network_request(&script));
    println!("cold_ns {}", start.elapsed().as_nanos());
    println!("steady_kib {}", memory("VmRSS:"));
    let replacement = timed("rebuild", || build(false));
    println!("two_live_kib {}", memory("VmRSS:"));
    println!("replacement_peak_kib {}", memory("VmHWM:"));
    let data = timed("serialize", || engine.serialize());
    assert!(replacement.serialize() == data);
    drop(replacement);
    println!("dat_bytes {}", data.len());
    println!(
        "binary_bytes {}",
        fs::metadata(std::env::current_exe().unwrap())
            .unwrap()
            .len()
    );
    let mut copy = Engine::default();
    timed("copy", || copy.deserialize(&data).unwrap());
    let mut owner = Engine::default();
    let owned = data.clone();
    // SAFETY: immutable, locally serialized bytes are transferred by value.
    timed("owner", || {
        unsafe { owner.deserialize_from_owner(owned) }.unwrap()
    });
    let mut invalid = data;
    invalid[8] ^= 1;
    assert!(timed("rejected", || copy.deserialize(&invalid)).is_err());
    println!(
        "debug_bytes {}",
        timed("debug_compile", || build(true)).serialize().len()
    );
    #[cfg(feature = "content-blocking")]
    {
        let mut set = FilterSet::new(true);
        set.add_filter_list(list.clone(), Default::default());
        let converted = timed("convert", || set.into_content_blocking().unwrap());
        println!("converted {}", converted.0.len());
        assert!(!converted.0.is_empty());
    }
    let ordinary = request("cdn.test", "file.js?unrelated=1");
    samples(dir, "ordinary", || engine.check_network_request(&script));
    samples(dir, "query", || engine.check_network_request(&ordinary));
    samples(dir, "construct", || request("cdn.test", "file.js"));
    let rules = "||tracker.test^$script\n@@||safe.tracker.test^$script\n/last-token.js$script";
    let synthetic = Engine::new_with_list_text(rules);
    let repeated = "word/".repeat(256);
    let distinct = (0..256).map(|i| format!("word{i}/")).collect::<String>();
    for (name, host, path, block, exception) in [
        ("hit", "tracker.test", "file.js", true, false),
        ("miss", "cdn.test", "file.js", false, false),
        ("exception", "safe.tracker.test", "file.js", false, true),
        ("repeated", "cdn.test", &repeated, false, false),
        ("distinct", "cdn.test", &distinct, false, false),
        (
            "late",
            "cdn.test",
            "one/two/three/four/five/six/last-token.js",
            true,
            false,
        ),
    ] {
        let req = request(host, path);
        let result = synthetic.check_network_request(&req);
        assert_eq!(
            (result.should_block(), result.exception.is_some()),
            (block, exception),
            "{name}"
        );
        samples(dir, name, || synthetic.check_network_request(&req));
    }
    let groups = redirect::workloads("");
    redirect::verify(&groups);
    for group in &groups {
        for (i, req) in group.requests().enumerate() {
            samples(dir, &format!("redirect_{}_{i}", group.spelling), || {
                group.engine.check_network_request(req)
            });
        }
    }
    samples(dir, "cosmetic", || {
        engine.url_cosmetic_resources("https://google.com/")
    });
    #[cfg(not(feature = "single-thread"))]
    for workers in [2, 4] {
        let barrier = std::sync::Barrier::new(workers);
        std::thread::scope(|scope| {
            for worker in 0..workers {
                let engine = &engine;
                let script = &script;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    samples(dir, &format!("ordinary_{workers}_{worker}"), || {
                        engine.check_network_request(script)
                    });
                });
            }
        });
    }
}
