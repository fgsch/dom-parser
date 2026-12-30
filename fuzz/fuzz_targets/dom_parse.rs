// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

mod stable_set;

use dom_parser::{
    Document, NodeRef, ParseOpts, Selector, parse, parse_fragment_with_options, parse_with_options,
};
use stable_set::StableSet;
use std::hash::{DefaultHasher, Hasher};

const MAX_HTML_SIZE: usize = 4 * 1024;
const CONTEXTS: &[&str] = &["body", "tbody", "select", "template", "noscript"];

fn main() {
    afl::fuzz!(|data: &[u8]| {
        fuzz_one(data);
    });
}

fn check_full_buffer(data: &[u8]) -> bool {
    if cfg!(test) {
        return true;
    }

    // A fixed seed keeps AFL++ calibration and crash replays on the same path.
    let mut hasher = DefaultHasher::new();
    hasher.write(data);
    hasher.finish().is_multiple_of(16)
}

fn fuzz_one(data: &[u8]) {
    let data = &data[..data.len().min(2 + MAX_HTML_SIZE)];
    let check_full = check_full_buffer(data);
    let context = CONTEXTS[data.first().copied().unwrap_or_default() as usize % CONTEXTS.len()];
    let flags = data.get(1).copied().unwrap_or_default();
    let html = String::from_utf8_lossy(&data[data.len().min(2)..]);

    exercise_document(&parse(&html), 0, check_full, |max_parse_errors| {
        parse_with_options(
            &html,
            ParseOpts {
                max_parse_errors,
                ..ParseOpts::default()
            },
        )
    });

    let fragment = |max_parse_errors| {
        let mut options = ParseOpts {
            max_parse_errors,
            ..ParseOpts::default()
        };
        options.tree_builder.scripting_enabled = flags & 2 != 0;
        parse_fragment_with_options(&html, context, options)
    };
    let limit = usize::from(flags & 1) * 8;
    exercise_document(&fragment(limit), limit, check_full, fragment);
}

fn exercise_document(
    document: &Document,
    limit: usize,
    check_full: bool,
    reparse: impl FnOnce(usize) -> Document,
) {
    let retained = document.parse_errors().len();
    assert!(retained <= limit);
    if retained < limit {
        assert!(!document.parse_errors_truncated());
    } else if check_full {
        // A full buffer alone does not tell us whether the parser dropped an error.
        let truncated = reparse(limit + 1).parse_errors().len() > limit;
        assert_eq!(document.parse_errors_truncated(), truncated);
    }

    let universal = Selector::parse("*").expect("universal selector should parse");
    let mut roots = vec![document.root()];
    #[expect(
        clippy::mutable_key_type,
        reason = "NodeRef equality and hashing depend only on document and node identity"
    )]
    let mut visited = StableSet::default();

    while let Some(root) = roots.pop() {
        assert!(visited.insert(root));
        let all = root.select_with(&universal);
        assert_eq!(root.select_first_with(&universal), all.first());
        let mut elements = all.iter();
        for node in root.descendants() {
            assert!(visited.insert(node));
            if let Some(parent) = node.parent() {
                assert!(parent.children().any(|child| child == node));
            }
            if let Some(element) = node.as_element() {
                assert_eq!(elements.next(), Some(element));
                if let Some(contents) = element.template_contents() {
                    roots.push(contents);
                }
            }
            exercise_node(node);
        }
        assert!(elements.next().is_none());
        exercise_node(root);
    }
}

fn exercise_node(node: NodeRef<'_>) {
    let _ = node.text();
    let _ = node.children().count();
    let _ = node.ancestors().count();
    let _ = node.as_text();
    let _ = node.as_comment();
    let _ = node.as_doctype();
}

#[cfg(test)]
mod corpus;

#[test]
fn replay_corpus() {
    corpus::replay("in-dom", fuzz_one);
}
