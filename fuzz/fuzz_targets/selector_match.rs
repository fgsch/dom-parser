// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

mod stable_set;

use dom_parser::{Selector, parse};
use stable_set::StableSet;

const MAX_HTML_SIZE: usize = 4 * 1024;
const MAX_SELECTOR_SIZE: usize = 1024;
const INPUT_SEPARATOR: &[u8] = b"\n---HTML---\n";
const MAX_STANDALONE_ELEMENTS: usize = 256;

fn main() {
    afl::fuzz!(|data: &[u8]| {
        fuzz_one(data);
    });
}

fn fuzz_one(data: &[u8]) {
    let (selector, html) = split_input(data);
    let selector = String::from_utf8_lossy(selector);
    let html = String::from_utf8_lossy(html);
    let document = parse(&html);

    if let Ok(selector) = Selector::parse(&selector) {
        let selection = document.select_with(&selector);
        assert_eq!(document.select_first_with(&selector), selection.first());

        assert_eq!(
            selection.len(),
            selection.iter().collect::<StableSet<_>>().len()
        );

        let universal = Selector::parse("*").expect("universal selector should parse");
        let all = document.select_with(&universal);
        if all.len() <= MAX_STANDALONE_ELEMENTS {
            // Pair by document order: handles from different trees are never equal.
            let cold = document.clone();
            let candidates = cold.select_with(&universal);
            assert_eq!(candidates.len(), all.len());
            let pairs = (&all).into_iter().zip(candidates);
            let standalone = pairs.rev().filter_map(|(original, candidate)| {
                selector.matches(candidate.node()).then_some(original)
            });
            assert!(standalone.eq((&selection).into_iter().rev()));

            if let Some(scope) = all.get(all.len() / 2) {
                let root = scope.node();
                let subtree = root.select_with(&selector);
                assert_eq!(root.select_first_with(&selector), subtree.first());
                let expected = selection.iter().filter(|element| {
                    *element == scope || element.node().ancestors().any(|node| node == root)
                });
                assert!(subtree.iter().eq(expected));
            }
        }
    }
}

fn split_input(data: &[u8]) -> (&[u8], &[u8]) {
    if let Some(index) = find_separator(data) {
        return bounded_parts(&data[..index], &data[index + INPUT_SEPARATOR.len()..]);
    }

    let split = data.len() / 2;
    bounded_parts(&data[..split], &data[split..])
}

fn bounded_parts<'a>(selector: &'a [u8], html: &'a [u8]) -> (&'a [u8], &'a [u8]) {
    (
        &selector[..selector.len().min(MAX_SELECTOR_SIZE)],
        &html[..html.len().min(MAX_HTML_SIZE)],
    )
}

fn find_separator(data: &[u8]) -> Option<usize> {
    data.windows(INPUT_SEPARATOR.len())
        .position(|window| window == INPUT_SEPARATOR)
}

#[cfg(test)]
mod corpus;

#[test]
fn replay_corpus() {
    corpus::replay("in-match", fuzz_one);
}
