// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

//! Allocation budgets for matcher hot paths.
//!
//! Run with `cargo test --test allocation_regressions -- --nocapture` to print
//! the current allocation-count and cumulative-byte baselines.

use dom_parser::{Document, Selector, parse};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::fmt::Write as _;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

struct CountingAllocator;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static REALLOCATIONS: AtomicUsize = AtomicUsize::new(0);
static ALLOCATED_BYTES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static COUNT_THIS_THREAD: Cell<bool> = const { Cell::new(false) };
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if count_this_thread() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if count_this_thread() {
            ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        }
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        if count_this_thread() {
            REALLOCATIONS.fetch_add(1, Ordering::Relaxed);
            ALLOCATED_BYTES.fetch_add(new_size, Ordering::Relaxed);
        }
        unsafe { System.realloc(ptr, layout, new_size) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

fn count_this_thread() -> bool {
    COUNT_THIS_THREAD.try_with(Cell::get).unwrap_or(false)
}

#[derive(Debug, Clone, Copy)]
struct AllocationStats {
    allocations: usize,
    reallocations: usize,
    allocated_bytes: usize,
}

impl AllocationStats {
    fn begin() {
        ALLOCATIONS.store(0, Ordering::Relaxed);
        REALLOCATIONS.store(0, Ordering::Relaxed);
        ALLOCATED_BYTES.store(0, Ordering::Relaxed);
        COUNT_THIS_THREAD.with(|enabled| {
            assert!(
                !enabled.replace(true),
                "allocation measurements cannot nest"
            );
        });
    }

    fn finish() -> Self {
        COUNT_THIS_THREAD.with(|enabled| {
            assert!(
                enabled.replace(false),
                "allocation measurement was not active"
            );
        });
        Self {
            allocations: ALLOCATIONS.load(Ordering::Relaxed),
            reallocations: REALLOCATIONS.load(Ordering::Relaxed),
            allocated_bytes: ALLOCATED_BYTES.load(Ordering::Relaxed),
        }
    }
}

#[test]
fn matcher_allocations_have_bounded_complexity_overhead_and_growth() {
    // Keep all scenarios in one test so no parallel test in this executable can
    // contribute allocations to these process-global counters.
    let small_sibling_document = parse(&sibling_document(250));
    let sibling_document = parse(&sibling_document(1_000));
    let multi_sibling_document = parse(&multi_sibling_document(1_000));
    let nested_document = parse(&nested_document(1_000));
    let small_deep_document = parse(&"<div>".repeat(64));
    let deep_document = parse(&"<div>".repeat(256));
    let mut html = "<div>".repeat(8);
    html.push_str("<section>");
    push_articles(&mut html, 1_000);
    html.push_str("</section>");
    let deep_siblings = parse(&html);

    let small_descendant = measure_selector(&small_sibling_document, "main article", 250);
    let small_sibling = measure_selector(&small_sibling_document, "h2 ~ article", 250);
    let small_sibling_miss = measure_selector(&small_sibling_document, "h3 ~ article", 0);
    let simple = measure_selector(&sibling_document, "article", 1_000);
    let simple_miss = measure_selector(&sibling_document, "aside", 0);
    let two_descendant = measure_selector(&sibling_document, "main article", 1_000);
    let two_descendant_miss = measure_selector(&sibling_document, "section article", 0);
    let three_descendant = measure_selector(&sibling_document, "body main article", 1_000);
    let two_sibling = measure_selector(&sibling_document, "h2 ~ article", 1_000);
    let three_sibling = measure_selector(&sibling_document, "main h2 ~ article", 1_000);
    let two_sibling_miss = measure_selector(&sibling_document, "h3 ~ article", 0);
    let three_sibling_miss = measure_selector(&sibling_document, "main h3 ~ article", 0);
    let multi_sibling_baseline = measure_selector(&multi_sibling_document, "h2 ~ article", 1_000);
    let multi_sibling = measure_selector(&multi_sibling_document, "main h1 ~ h2 ~ article", 1_000);
    let nested_baseline = measure_selector(&nested_document, "html section article", 1_000);
    let nested = measure_selector(
        &nested_document,
        "html :is(body main > section) article",
        1_000,
    );

    for (name, stats) in [
        ("single compound", simple),
        ("single compound miss", simple_miss),
        ("small descendant", small_descendant),
        ("small sibling", small_sibling),
        ("small sibling miss", small_sibling_miss),
        ("two-part descendant", two_descendant),
        ("two-part descendant miss", two_descendant_miss),
        ("three-part descendant", three_descendant),
        ("two-part sibling", two_sibling),
        ("three-part sibling", three_sibling),
        ("two-part sibling miss", two_sibling_miss),
        ("three-part sibling miss", three_sibling_miss),
        ("multi-sibling baseline", multi_sibling_baseline),
        ("multi-sibling", multi_sibling),
        ("nested baseline", nested_baseline),
        ("nested", nested),
    ] {
        println!("{name:27} {stats:?}");
    }

    // Simple misses and first matches need neither result storage nor a
    // matcher cache. Pending siblings must not allocate a traversal stack.
    let pending = parse(&format!(
        "<main>{}{}</main>",
        "<div>".repeat(256),
        "<span></span></div>".repeat(256)
    ));
    let miss = Selector::parse("aside").unwrap();
    for document in [&pending, &deep_document, &sibling_document] {
        assert_eq!(measure(document, &miss, 0).allocated_bytes, 0);
        AllocationStats::begin();
        let missing = black_box(document).select_first_with(black_box(&miss));
        let stats = AllocationStats::finish();
        assert!(missing.is_none());
        assert_eq!(stats.allocated_bytes, 0);
    }
    let first = Selector::parse("span").unwrap();
    AllocationStats::begin();
    let matched = black_box(&pending).select_first_with(black_box(&first));
    let stats = AllocationStats::finish();
    assert_eq!(matched.unwrap().tag_name(), "span");
    assert_eq!(stats.allocated_bytes, 0);

    // A scoped query must walk the links even on a document in arena order.
    let scope = pending.select_first("main").unwrap().unwrap();
    AllocationStats::begin();
    let missing = scope.select_with(black_box(&miss));
    let matched = scope.select_first_with(black_box(&first));
    let stats = AllocationStats::finish();
    assert!(missing.is_empty());
    assert_eq!(matched.unwrap().tag_name(), "span");
    assert_eq!(stats.allocated_bytes, 0);

    let articles = sibling_document.select("article").unwrap();
    let deep_articles = deep_siblings.select("article").unwrap();
    let divs = deep_document.select("div").unwrap();
    let retry_document = parse(&format!(
        "<main><h2></h2><article><div>{}</div></article></main>",
        "<span></span>".repeat(1_000),
    ));
    let spans = retry_document.select("span").unwrap();
    let article = retry_document.select_first("article").unwrap().unwrap();
    for query in [":is(h2 ~ article)", ":not(aside ~ article)"] {
        let selector = Selector::parse(query).unwrap();
        AllocationStats::begin();
        let matched = article.select_first_with(&selector);
        let stats = AllocationStats::finish();
        println!("scoped first {query}: {stats:?}");
        assert_eq!(matched, Some(article), "{query}");
        assert_eq!(stats.allocated_bytes, 0, "{query}: {stats:?}");
    }

    let scoped = parse("<main><h2></h2><article><span></span></article></main>");
    let span = scoped.select_first("span").unwrap().unwrap();
    for query in [
        ":is(aside ~ article, nav ~ article, h2 ~ article) > span",
        ":is(:is(aside ~ article) > span), :where(:is(h2 + article) > span)",
    ] {
        let branches = Selector::parse(query).unwrap();
        AllocationStats::begin();
        let matched = span.select_first_with(&branches);
        let stats = AllocationStats::finish();
        println!("scoped nested sibling branches {query}: {stats:?}");
        assert_eq!(matched, Some(span), "{query}");
        assert_eq!(stats.allocated_bytes, 0, "{query}: {stats:?}");
    }

    for (group, query) in [
        (
            "<h2></h2><article></article><span></span>",
            ":not(h2 ~ article) + span",
        ),
        (
            "<h2></h2><article><span></span></article>",
            ":not(h2 ~ article) > span",
        ),
        (
            "<h2></h2><article><span></span><i></i></article>",
            ":not(h2 ~ article) > span, :first-child > i",
        ),
        (
            "<div><h2></h2><article><h2></h2><article><span></span></article>\
             <span></span></article></div>",
            ":not(h2 ~ article) > span",
        ),
        (
            "<h2></h2><article><span></span><i></i></article>",
            ":not(h2 + article) > span, :not(h2 ~ article) > i",
        ),
        (
            "<section><header></header><article><span><b></b><b></b></span>\
             <span><b></b></span></article></section>",
            ":is(.missing ~ article) > *",
        ),
        (
            "<section><header></header><article><span><b></b></span>\
             <span><b></b></span></article></section>",
            ":is(.missing ~ article) b",
        ),
    ] {
        let selector = Selector::parse(query).unwrap();
        let groups = |count| parse(&format!("<main>{}</main>", group.repeat(count)));
        let small = measure(&groups(250), &selector, 0);
        let large = measure(&groups(1_000), &selector, 0);
        println!("250 independent {query}: {small:?}");
        println!("1000 independent {query}: {large:?}");
        assert_eq!(small.allocated_bytes, large.allocated_bytes, "{query}");
        assert_bounded_overhead(query, simple_miss, large, 0);
    }

    for (candidates, query, expected) in [
        (
            &spans,
            ":is(:empty > article) span, :where(:last-child > article) span",
            1_000,
        ),
        (&articles, ":root article", 1_000),
        (&articles, ":is(:root article)", 1_000),
        (&articles, ":where(:root article)", 1_000),
        (&articles, ":not(:root article)", 0),
        // Complex prefixes that match the first parent or sibling.
        (&deep_articles, ":is(body section) article", 1_000),
        (&deep_articles, ":is(body article) ~ article", 999),
        (&deep_articles, ":is(div > div > section) article", 1_000),
        (
            &deep_articles,
            ":is(div > section > article) ~ article",
            999,
        ),
        // The div misses before the nested sibling search reaches the article.
        (&spans, ":is(h2 ~ article) span", 1_000),
        (
            &spans,
            ":where(aside ~ article, nav ~ article, h2 ~ article) span",
            1_000,
        ),
        (&spans, ":is(aside ~ article) span", 0),
        (&divs, ":is(body div)", 256),
        (&divs, ":where(body div)", 256),
        (&divs, ":not(section div)", 256),
        (&divs, ":is(:where(:not(section div)))", 256),
        (&divs, ":is(body div) > div", 255),
        // Returning from the first branch must restore one-shot matching.
        (&divs, ":is(section div, body div)", 256),
    ] {
        let selector = Selector::parse(query).unwrap();
        AllocationStats::begin();
        let matches = candidates
            .iter()
            .filter(|element| selector.matches(element.node()))
            .count();
        let stats = AllocationStats::finish();
        println!("standalone {query}: {stats:?}");
        assert_eq!(matches, expected, "{query}");
        assert_eq!(stats.allocated_bytes, 0, "standalone {query}: {stats:?}");
    }

    for query in [
        ":root article",
        "html:first-child article",
        ":is(:root) article",
        ":is(html body) article",
        ":where(html) article",
        ":not(main) article",
        "nav article, header article, footer article, main article",
    ] {
        let selector = Selector::parse(query).unwrap();
        let stats = measure(&sibling_document, &selector, 1_000);
        println!("select {query}: {stats:?}");
        assert_bounded_overhead(query, simple, stats, 0);

        AllocationStats::begin();
        let all_match = articles
            .iter()
            .all(|article| article.select_first_with(&selector) == Some(article));
        let stats = AllocationStats::finish();
        println!("scoped first {query}: {stats:?}");
        assert!(all_match, "{query}");
        assert_eq!(stats.allocated_bytes, 0, "scoped {query}: {stats:?}");
    }
    for query in [
        ":empty article",
        "nav article, header article, footer article",
    ] {
        let stats = measure_selector(&sibling_document, query, 0);
        println!("select {query}: {stats:?}");
        assert_bounded_overhead(query, simple_miss, stats, 0);
    }

    let small_positions = small_sibling_document.clone();
    let positions = sibling_document.clone();
    let standalone = sibling_document.clone();
    let candidates = standalone.select("article").unwrap();
    for query in [
        "article:nth-child(odd)",
        "article:nth-last-child(odd)",
        "article:nth-of-type(odd)",
        "article:nth-last-of-type(odd)",
    ] {
        let selector = Selector::parse(query).unwrap();
        let small = measure(&small_positions, &selector, 125);
        let large = measure(&positions, &selector, 500);
        println!("250 {query}: {small:?}");
        println!("1000 {query}: {large:?}");
        assert_bounded_growth(query, 4, small, large);

        AllocationStats::begin();
        let matched = candidates
            .iter()
            .filter(|candidate| selector.matches(candidate.node()))
            .count();
        let stats = AllocationStats::finish();
        println!("standalone positions {query}: {stats:?}");
        assert_eq!(matched, 500, "{query}");
        assert_bounded_overhead(query, simple_miss, stats, 1);
    }

    let distinct_types = |count| {
        let mut html = String::from("<main>");
        for i in 0..count {
            write!(html, "<x-{i}></x-{i}>").unwrap();
        }
        html.push_str("</main>");
        parse(&html)
    };
    let small_distinct = distinct_types(250);
    let large_distinct = distinct_types(1_000);
    for query in [":nth-of-type(even)", ":nth-last-of-type(even)"] {
        let selector = Selector::parse(query).unwrap();
        let small = measure(&small_distinct, &selector, 0);
        let large = measure(&large_distinct, &selector, 0);
        println!("250 distinct {query}: {small:?}");
        println!("1000 distinct {query}: {large:?}");
        assert_bounded_growth(query, 4, small, large);
    }

    let first = nested_document.select_first("article").unwrap().unwrap();
    for query in ["article:nth-child(1)", "article:nth-of-type(1)"] {
        let selector = Selector::parse(query).unwrap();
        AllocationStats::begin();
        let matched = first.select_first_with(&selector);
        let stats = AllocationStats::finish();
        println!("first positions {query}: {stats:?}");
        assert_eq!(matched, Some(first), "{query}");
        assert_eq!(stats.allocated_bytes, 0, "{query}");
    }

    assert_bounded_growth("descendant", 4, small_descendant, two_descendant);
    assert_bounded_overhead("general sibling", simple, two_sibling, 1);
    assert_bounded_overhead("general sibling miss", simple_miss, two_sibling_miss, 1);
    for selector in ["section div", ":is(section div) div"] {
        let small = measure_selector(&small_deep_document, selector, 0);
        let large = measure_selector(&deep_document, selector, 0);
        println!("depth 64 {selector}: {small:?}");
        println!("depth 256 {selector}: {large:?}");
        assert_bounded_growth(selector, 4, small, large);
    }
    assert_bounded_growth("general sibling", 4, small_sibling, two_sibling);
    assert_bounded_growth(
        "missing general sibling",
        4,
        small_sibling_miss,
        two_sibling_miss,
    );

    assert_bounded_overhead("nearby descendant", simple, two_descendant, 0);
    assert_bounded_overhead(
        "shallow descendant miss",
        simple_miss,
        two_descendant_miss,
        0,
    );
    assert_bounded_overhead("three-part descendant", two_descendant, three_descendant, 8);
    assert_bounded_overhead("three-part sibling", two_sibling, three_sibling, 4);
    assert_bounded_overhead(
        "three-part sibling miss",
        two_sibling_miss,
        three_sibling_miss,
        4,
    );
    assert_bounded_overhead(
        "multiple general siblings",
        multi_sibling_baseline,
        multi_sibling,
        8,
    );
    assert_bounded_overhead("nested multi-part selector", nested_baseline, nested, 8);
}

fn assert_bounded_overhead(
    scenario: &str,
    baseline: AllocationStats,
    measured: AllocationStats,
    allocation_budget: usize,
) {
    assert!(
        measured.allocations <= baseline.allocations + allocation_budget,
        "{scenario} exceeded its allocation-count budget: baseline={baseline:?}, measured={measured:?}"
    );
    assert!(
        measured.reallocations <= baseline.reallocations + 1,
        "{scenario} exceeded its reallocation budget: baseline={baseline:?}, measured={measured:?}"
    );
    let byte_budget = baseline.allocated_bytes / 8 + 512;
    assert!(
        measured.allocated_bytes <= baseline.allocated_bytes + byte_budget,
        "{scenario} exceeded its allocation-volume budget: baseline={baseline:?}, measured={measured:?}"
    );
}

fn assert_bounded_growth(
    scenario: &str,
    input_growth: usize,
    small: AllocationStats,
    large: AllocationStats,
) {
    // Vec and hash-table capacity rounding can exceed the exact input ratio.
    // One extra input multiple still distinguishes linear growth from a
    // per-element allocation or quadratic allocation-volume regression.
    let allowed_growth = input_growth + 1;
    assert!(
        large.allocations <= small.allocations + 4,
        "{scenario} allocation count grew with the input: small={small:?}, large={large:?}"
    );
    assert!(
        large.reallocations <= small.reallocations + 4,
        "{scenario} reallocation count grew too quickly: small={small:?}, large={large:?}"
    );
    assert!(
        large.allocated_bytes <= small.allocated_bytes * allowed_growth,
        "{scenario} allocation volume grew faster than linearly: small={small:?}, large={large:?}"
    );
}

fn measure_selector(
    document: &Document,
    selector: &str,
    expected_matches: usize,
) -> AllocationStats {
    let selector = Selector::parse(selector).unwrap();
    measure(document, &selector, expected_matches)
}

fn measure(document: &Document, selector: &Selector, expected_matches: usize) -> AllocationStats {
    AllocationStats::begin();
    let selection = black_box(document).select_with(black_box(selector));
    let stats = AllocationStats::finish();
    assert_eq!(selection.len(), expected_matches);
    black_box(selection);
    stats
}

fn sibling_document(element_count: usize) -> String {
    let mut html = String::from("<main><h2>Heading</h2>");
    push_articles(&mut html, element_count);
    html.push_str("</main>");
    html
}

fn multi_sibling_document(element_count: usize) -> String {
    let mut html = String::from("<main><h1>First</h1><h2>Second</h2>");
    push_articles(&mut html, element_count);
    html.push_str("</main>");
    html
}

fn nested_document(element_count: usize) -> String {
    let mut html = String::from("<!doctype html><main><section>");
    push_articles(&mut html, element_count);
    html.push_str("</section></main>");
    html
}

fn push_articles(html: &mut String, element_count: usize) {
    for index in 0..element_count {
        let _ = write!(html, "<article>{index}</article>");
    }
}
