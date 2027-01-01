//! Shared bounded generator for deterministic replay and libFuzzer.
use adblock::request::Request;
use adblock::{Engine, FilterSet};

fn compile(rules: &[String], debug: bool, optimized: bool) -> [Engine; 2] {
    let mut set = FilterSet::new(debug);
    for list in rules {
        set.add_filter_list(list.clone(), Default::default());
    }
    let fresh = if optimized {
        Engine::new_with_filter_set(set)
    } else {
        Engine::new_with_filter_set_no_optimize(set)
    };
    let mut restored = Engine::default();
    restored.deserialize(&fresh.serialize()).unwrap();
    [fresh, restored]
}

fn check(engines: &[Engine; 2], host: &str, path: &str, expected: [bool; 2]) {
    for (kind, block) in ["script", "image"].into_iter().zip(expected) {
        let url = format!("https://{host}/{path}");
        let parsed = Request::new(&url, "https://source.test/", kind, "get").unwrap();
        let prepared = Request::new_preparsed(&url, host, "source.test", kind, true, "get");
        for engine in engines {
            for request in [&parsed, &prepared] {
                let result = engine.check_network_request(request);
                assert_eq!(
                    result.should_block(),
                    block,
                    "{kind} {host}/{path} {result:?}"
                );
                assert!(
                    !result.important
                        && result.redirect.is_none()
                        && result.rewritten_url.is_none()
                );
            }
        }
    }
}

pub fn replay(data: &[u8]) {
    let label: String = data
        .iter()
        .take(20)
        .map(|b| char::from(b'a' + b % 26))
        .collect();
    let host = format!("ad{label}.test");
    let script = format!("||{host}^$script,third-party");
    let cancel = format!("||{host}^$third-party,badfilter,script");
    let image = format!("||{host}^$image,third-party");
    let noise = format!("||other{label}.test^");
    let debug = data.first().is_some_and(|x| x & 1 != 0);
    // Two tokenless patterns with the same mask exercise actual fusion.
    let mut patterns = [
        format!("*left{label}*$script"),
        format!("*right{label}*$script"),
    ];
    for _ in 0..2 {
        for optimized in [false, true] {
            let engines = compile(&patterns, debug, optimized);
            for side in ["left", "right"] {
                check(&engines, &host, &format!("{side}{label}.js"), [true, false]);
            }
            check(&engines, &host, "miss.js", [false, false]);
        }
        patterns.reverse();
    }
    for (mut lists, expected) in [
        (vec![script.clone(), noise.clone()], [true, false]),
        (
            vec![format!("@@{script}"), format!("@@{image}")],
            [false, false],
        ),
        (
            vec![format!("{script}\n{image}"), cancel, noise],
            [false, true],
        ),
    ] {
        for _ in 0..2 {
            for optimized in [false, true] {
                check(
                    &compile(&lists, debug, optimized),
                    &host,
                    "banner.js",
                    expected,
                );
            }
            lists.reverse();
        }
    }
}
