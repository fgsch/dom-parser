// Copyright (c) 2026 Federico G. Schwindt
// SPDX-License-Identifier: MIT

//! Offline page workloads. Keep the individual selectors visible: two queries
//! over the same links can change in opposite directions as the matcher evolves.

use criterion::{BatchSize, BenchmarkId, Criterion, criterion_group, criterion_main};
use dom_parser::{Document, Selector, parse};
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Duration;

struct Page {
    name: &'static str,
    html: String,
    queries: [(&'static str, usize); 5],
    // Root selector, query inside each root, expected matches per root.
    scoped: (&'static str, &'static str, usize),
    position: (&'static str, usize),
}

fn archive() -> Page {
    let mut html = String::from(
        "<!doctype html><nav><a href='/'>Home</a></nav><main><table class='posts'><tbody>",
    );
    for i in 0..240 {
        writeln!(
            html,
            "<tr><td class='date'>Day {i}</td><td><a href='/post/{i}'>Post {i}</a></td></tr>"
        )
        .unwrap();
    }
    html.push_str("</tbody></table></main><footer><a href='/about'>About</a><a href='/feed'>Feed</a></footer>");
    Page {
        name: "archive",
        html,
        queries: [
            (".posts a[href]", 240),
            ("tr a", 240),
            ("footer a", 2),
            ("a", 243),
            ("table.posts td.date", 240),
        ],
        scoped: ("tr", "td a", 1),
        position: ("tr:nth-child(odd)", 120),
    }
}

fn releases() -> Page {
    let mut html = String::from("<!doctype html><main><section class='history'>");
    for i in 0..120 {
        writeln!(html, "<article class='release'><h2><a href='/v/{i}'><span class='release__version'>1.{i}</span></a></h2>
            <div><time datetime='2026-01-01'>January 1</time><a href='/files/{i}'>Download</a></div></article>").unwrap();
    }
    html.push_str("</section></main><aside><a href='/help'>Help</a></aside>");
    Page {
        name: "releases",
        html,
        queries: [
            (".release .release__version", 120),
            (".release time", 120),
            (".release .release__version, .release time", 240),
            ("aside a", 1),
            (".release a[href]", 240),
        ],
        scoped: ("article.release", "h2 a", 1),
        position: ("article:nth-last-child(2n)", 60),
    }
}

fn guide() -> Page {
    let mut html = String::from("<!doctype html><nav><ol>");
    for i in 0..16 {
        writeln!(html, "<li><a href='#s{i}'>Section {i}</a></li>").unwrap();
    }
    html.push_str("</ol></nav><main><article>");
    for i in 0..16 {
        writeln!(
            html,
            "<section class='content-section' id='s{i}'><h2>Section {i}</h2>"
        )
        .unwrap();
        for j in 0..8 {
            writeln!(html, "<p>See <a href='/api/{j}'>the reference</a> for <code>item_{j}</code> or read <a href='/examples/{j}'>an example</a>.</p>").unwrap();
        }
        html.push_str("<div class='example'><pre><code>run()</code></pre></div></section>");
    }
    html.push_str("</article></main>");
    Page {
        name: "guide",
        html,
        queries: [
            (".content-section a[href]", 256),
            ("nav a", 16),
            ("pre > code", 16),
            ("main section h2", 16),
            ("aside a", 0),
        ],
        scoped: ("section", "p a", 16),
        position: ("a:nth-of-type(2)", 128),
    }
}

fn extract(document: &Document, selectors: &[Selector]) -> usize {
    let mut bytes = 0;
    for selector in selectors {
        for element in document.select_with(selector) {
            bytes += match element.tag_name() {
                "a" => element.attr("href").unwrap().len(),
                "time" => element.attr("datetime").unwrap().len(),
                _ => element.text().len(),
            };
        }
    }
    bytes
}

fn pages(c: &mut Criterion) {
    for fixture in [archive, releases, guide] {
        let page = fixture();
        let doc = parse(&page.html);
        let selectors = page.queries.map(|(text, expected)| {
            let selector = Selector::parse(text).unwrap();
            let matches = doc.select_with(&selector);
            assert_eq!(matches.len(), expected, "{text}");
            assert_eq!(doc.select_first_with(&selector), matches.first(), "{text}");
            selector
        });
        let mut group = c.benchmark_group(page.name);
        group.sample_size(20);
        group.warm_up_time(Duration::from_millis(250));
        group.measurement_time(Duration::from_secs(1));
        for ((text, _), selector) in page.queries.iter().zip(&selectors) {
            group.bench_function(BenchmarkId::new("select", text), |b| {
                b.iter(|| doc.select_with(black_box(selector)).len());
            });
        }
        group.bench_function("select_five", |b| {
            b.iter(|| {
                selectors
                    .each_ref()
                    .map(|s| doc.select_with(black_box(s)).len())
            });
        });
        group.bench_function("first_five", |b| {
            b.iter(|| {
                selectors
                    .each_ref()
                    .map(|s| doc.select_first_with(black_box(s)))
            });
        });
        group.bench_function("extract", |b| {
            b.iter(|| extract(&doc, black_box(&selectors)));
        });
        group.bench_function("parse", |b| {
            b.iter(|| parse(black_box(&page.html)));
        });
        group.bench_function("parse_extract", |b| {
            b.iter(|| extract(&parse(black_box(&page.html)), black_box(&selectors)));
        });

        let (root, text, expected) = page.scoped;
        let roots = doc.select(root).unwrap();
        let selector = Selector::parse(text).unwrap();
        assert!(!roots.is_empty());
        for element in &roots {
            assert_eq!(element.select_with(&selector).len(), expected);
        }
        group.bench_function("scoped", |b| {
            b.iter(|| {
                roots
                    .iter()
                    .map(|r| r.select_with(black_box(&selector)).len())
                    .sum::<usize>()
            });
        });

        let (text, expected) = page.position;
        let position = Selector::parse(text).unwrap();
        // Leave the original document's sibling positions uninitialized.
        let warm = doc.clone();
        assert_eq!(warm.select_with(&position).len(), expected);
        group.bench_function("position_cold", |b| {
            b.iter_batched_ref(
                || doc.clone(),
                |fresh| fresh.select_with(black_box(&position)).len(),
                BatchSize::PerIteration,
            );
        });
        group.bench_function("position_warm", |b| {
            b.iter(|| warm.select_with(black_box(&position)).len());
        });
        group.finish();
    }
}

criterion_group!(benches, pages);
criterion_main!(benches);
