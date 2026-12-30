#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| seekling_fuzz::release(data));
