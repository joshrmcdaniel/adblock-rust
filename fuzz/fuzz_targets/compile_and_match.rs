#![no_main]

#[path = "../../tests/baseline/compile.rs"]
mod compile;

libfuzzer_sys::fuzz_target!(|data: &[u8]| compile::replay(data));
