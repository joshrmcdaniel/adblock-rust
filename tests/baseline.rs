//! Standalone probes. These use the public engine on a matching local target.
pub mod ledger {
    include!("baseline/ledger.rs");

    #[cfg(test)]
    mod failures {
        use super::*;

        fn fails(expected: &str, f: impl FnOnce() + std::panic::UnwindSafe) {
            let err = std::panic::catch_unwind(f).expect_err("negative control passed");
            let message = err.downcast_ref::<String>().unwrap();
            assert!(message.contains(expected), "{message}");
        }

        #[test]
        fn malformed_rows_with_matching_digests() {
            for fixture in [REQUESTS, UBLOCK, LIVE] {
                let text = format!(
                    "{}bogus",
                    fixture.header.map_or(String::new(), |h| format!("{h}\n"))
                );
                let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
                fails(&format!("{}#1 decode", fixture.path), || {
                    Fixture {
                        count: 1,
                        ..fixture
                    }
                    .decode::<BrowserRequest>(&text, &digest);
                });
            }
        }

        #[test]
        fn changed_input_and_missing_or_repeated_ids() {
            let fixture = Fixture {
                count: 3,
                ..REQUESTS
            };
            let text = "1\n2\n3";
            let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
            fails("digest", || {
                fixture.decode::<usize>("1\n2\n4", &digest);
            });
            let rows = fixture.decode::<usize>(text, &digest);
            let mut dropped = rows.clone();
            dropped.rows.remove(1);
            fails("decode: expected #2", || dropped.reconcile("decode", 3));
            let mut duplicate = rows.clone();
            duplicate.rows[1] = duplicate.rows[0];
            fails("execute: expected #2, got #1", || {
                duplicate.run("duplicate", |_, _| {})
            });
            let mut short = rows;
            short.rows.pop();
            fails("execute at #3", || short.run("short", |_, _| {}));
        }
    }
}

#[cfg(not(feature = "embedded-domain-resolver"))]
#[test]
fn external_resolver() {
    use adblock::url_parser::{ResolvesDomain, parse_url, set_domain_resolver};
    use adblock::{Engine, request::Request};
    use std::sync::atomic::{AtomicUsize, Ordering};
    static PSL_CALLS: AtomicUsize = AtomicUsize::new(0);
    struct Resolver;
    impl ResolvesDomain for Resolver {
        fn get_host_domain(&self, host: &str) -> (usize, usize) {
            let start = match host {
                "cdn.example.co.uk" | "www.example.co.uk" => 4,
                _ => 0,
            };
            (start, host.len())
        }
        fn is_public_suffix(&self, domain: &str) -> bool {
            PSL_CALLS.fetch_add(1, Ordering::Relaxed);
            domain == "co.uk" || !domain.contains('.')
        }
    }
    assert!(std::panic::catch_unwind(|| parse_url("https://cdn.example.co.uk/")).is_err());
    assert!(set_domain_resolver(Box::new(Resolver)).is_ok());
    assert_eq!(
        parse_url("https://cdn.example.co.uk").unwrap().domain(),
        "example.co.uk"
    );
    // Broad-only destination buckets are deliberately skipped by the builder.
    let broad = Engine::new_with_list_text("*$to=co.uk,script,1p");
    let engine = Engine::new_with_list_text("*$to=example.co.uk,script,1p");
    assert!(PSL_CALLS.load(Ordering::Relaxed) > 0);
    for (source, expect) in [
        ("https://www.example.co.uk", true),
        ("https://other.co.uk", false),
        ("", false),
    ] {
        let req = Request::new("https://cdn.example.co.uk/a.js", source, "script", "get").unwrap();
        assert_eq!(req.is_third_party, !expect);
        assert!(!broad.check_network_request(&req).should_block());
        assert_eq!(engine.check_network_request(&req).should_block(), expect);
    }
}

#[cfg(not(feature = "full-regex-handling"))]
#[test]
fn reduced_regex() {
    use adblock::filters::network::{NetworkFilter, NetworkFilterError};
    use adblock::{Engine, request::Request};
    let regex = "/asset[0-9]+/$script";
    assert!(matches!(
        NetworkFilter::parse(regex, false, Default::default()),
        Err(NetworkFilterError::FullRegexUnsupported)
    ));
    let engine = Engine::new_with_list_text(format!("{regex}\n||ordinary.test^$script"));
    for (host, expected) in [("ordinary.test", true), ("other.test", false)] {
        let url = format!("https://{host}/asset42");
        let req = Request::new_preparsed(&url, host, "source.test", "script", true, "get");
        assert_eq!(engine.check_network_request(&req).should_block(), expected);
    }
}

#[cfg(feature = "embedded-domain-resolver")]
pub mod redirect {
    include!("baseline/redirect.rs");
    pub fn negative_controls() {
        for change in 0..5 {
            let mut groups = workloads("");
            match change {
                0 => groups[0].cases[0].redirect = Some(TEXT),
                1 => groups[1].cases.retain(|c| c.redirect.is_none()),
                2 => groups[0].cases.retain(|c| c.block),
                3 => groups[1].cases.retain(|c| c.name != "source"),
                _ => groups[1].spelling = "domain",
            }
            assert!(
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| verify(&groups))).is_err()
            );
        }
    }
}

#[cfg(feature = "embedded-domain-resolver")]
#[test]
fn redirect_preflight() {
    redirect::verify(&redirect::workloads(""));
    redirect::negative_controls();
}

#[cfg(feature = "embedded-domain-resolver")]
#[path = "baseline/compile.rs"]
mod compile;

#[cfg(feature = "embedded-domain-resolver")]
#[test]
fn generated_network_decisions() {
    // Run smallest cases first. Any failure is replayable without libFuzzer.
    compile::replay(b"");
    let mut state = 0x5eed_u32;
    for len in 1..=32 {
        let bytes: Vec<_> = (0..len)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 24) as u8
            })
            .collect();
        if std::panic::catch_unwind(|| compile::replay(&bytes)).is_err() {
            let mut minimal = bytes;
            for i in (0..len).rev() {
                let mut shorter = minimal.clone();
                shorter.remove(i);
                if std::panic::catch_unwind(|| compile::replay(&shorter)).is_err() {
                    minimal = shorter;
                }
            }
            panic!("replay seed=0x5eed len={len} minimized={minimal:?}");
        }
    }
}

#[cfg(feature = "embedded-domain-resolver")]
#[test]
fn local_v11() {
    use adblock::{Engine, FilterSet, engine::DeserializationError, request::Request};
    for debug in [false, true] {
        for optimized in [false, true] {
            let mut set = FilterSet::new(debug);
            set.add_filter_list(
                "||target.test^$script\n@@||allow.target.test^$script\n||other.test^$image".into(),
                Default::default(),
            );
            let fresh = if optimized {
                Engine::new_with_filter_set(set)
            } else {
                Engine::new_with_filter_set_no_optimize(set)
            };
            let bytes = fresh.serialize();
            assert_eq!(bytes[4], 11);
            let name = format!("local-{debug}-{optimized}.dat");
            if let Some(dir) = std::env::var_os("ADBLOCK_DECISIONS") {
                std::fs::write(std::path::Path::new(&dir).join(&name), &bytes).unwrap();
            }
            let input = if let Some(dir) = std::env::var_os("ADBLOCK_PEER") {
                let other = std::fs::read(std::path::Path::new(&dir).join(name)).unwrap();
                // Require byte identity before either loader sees the peer bytes.
                assert!(bytes == other, "peer DAT differs from fresh local output");
                other
            } else {
                bytes.clone()
            };
            for owner in [false, true] {
                let restore = |data: &[u8]| {
                    let mut engine = Engine::default();
                    if owner {
                        // SAFETY: ownership of an immutable local allocation is transferred.
                        unsafe { engine.deserialize_from_owner(data.to_vec()) }?;
                    } else {
                        engine.deserialize(data)?;
                    }
                    Ok::<_, DeserializationError>(engine)
                };
                let loaded = restore(&input).unwrap();
                assert_eq!(loaded.serialize(), bytes);
                for host in [
                    "target.test",
                    "allow.target.test",
                    "target.test.nottarget.test",
                    "unrelated.test",
                ] {
                    let request = Request::new(
                        &format!("https://{host}/a.js"),
                        "https://source.test",
                        "script",
                        "get",
                    )
                    .unwrap();
                    let decision = |e: &Engine| {
                        serde_json::to_value(e.check_network_request(&request)).unwrap()
                    };
                    assert_eq!(decision(&fresh), decision(&loaded));
                }
                let corrupt = |offset: usize| {
                    let mut bad = bytes.clone();
                    bad[offset] ^= 1;
                    bad
                };
                assert!(matches!(
                    restore(&corrupt(0)),
                    Err(DeserializationError::BadHeader)
                ));
                assert!(matches!(
                    restore(&corrupt(4)),
                    Err(DeserializationError::VersionMismatch(10))
                ));
                assert!(matches!(
                    restore(&bytes[..31]),
                    Err(DeserializationError::BadHeader)
                ));
                assert!(matches!(
                    restore(&bytes[..bytes.len() - 1]),
                    Err(DeserializationError::BadChecksum { .. })
                ));
                assert!(matches!(
                    restore(&corrupt(8)),
                    Err(DeserializationError::BadChecksum { .. })
                ));
            }
        }
    }
}
