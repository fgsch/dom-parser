// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

use std::fs;

pub(super) fn replay(dir: &str, fuzz_one: fn(&[u8])) {
    let mut seeds = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect::<Vec<_>>();
    assert!(!seeds.is_empty(), "empty seed corpus: {dir}");
    seeds.sort_unstable();

    for seed in seeds {
        eprintln!("Replaying {}", seed.display());
        fuzz_one(&fs::read(seed).unwrap());
    }
}
