// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

use std::collections::HashSet;
use std::hash::{BuildHasherDefault, DefaultHasher};

// Randomized hash probes can change AFL++ coverage when replaying the same input.
pub(super) type StableSet<T> = HashSet<T, BuildHasherDefault<DefaultHasher>>;
