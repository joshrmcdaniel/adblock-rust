//! Timing companion for the currently supported literal query operation.
//! Run as a separate executable on each side, never as a wall-clock assertion.
use adblock::{Engine, request::Request};
use std::{hint::black_box, time::Instant};

fn request(path: &str) -> Request {
    Request::new(
        &format!("https://login.test/{path}"),
        "https://source.test/",
        "xmlhttprequest",
        "POST",
    )
    .unwrap()
}

fn main() {
    let engine = Engine::new_with_list_text("*$removeparam=state");
    let late = format!("callback?{}state=S", "code=K&".repeat(32));
    let kept = format!(
        "https://login.test/callback?{}",
        vec!["code=K"; 32].join("&")
    );
    for (name, path, expected) in [
        (
            "literal",
            "callback?code=K&state=S",
            Some("https://login.test/callback?code=K"),
        ),
        ("miss", "callback?code=K", None),
        (
            "duplicates",
            "callback?state=A&code=K&state=B",
            Some("https://login.test/callback?code=K"),
        ),
        ("late", late.as_str(), Some(kept.as_str())),
    ] {
        let r = request(path);
        let mut samples = Vec::with_capacity(10_000);
        for i in 0..10_512 {
            let start = Instant::now();
            let result = black_box(engine.check_network_request(black_box(&r)));
            let elapsed = start.elapsed().as_nanos();
            assert_eq!(result.rewritten_url.as_deref(), expected);
            assert!(!result.should_block());
            if i >= 512 {
                samples.push(elapsed);
            }
        }
        println!("{name} {}", serde_json::to_string(&samples).unwrap());
    }
}
