#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| blackhash_fuzz::thresholds::run(data));
