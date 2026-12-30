# dom-parser

[![Build Status](https://github.com/fgsch/dom-parser/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/fgsch/dom-parser/actions/workflows/ci.yml)
[![Crate](https://img.shields.io/crates/v/dom-parser.svg)](https://crates.io/crates/dom-parser)
[![docs.rs](https://docs.rs/dom-parser/badge.svg)](https://docs.rs/dom-parser)

`dom-parser` is an HTML DOM library for Rust built on `html5ever`. It lets
you inspect and extract content from HTML without a browser engine.

- Parse full documents or fragments in the context of an HTML element.
- Query a document or subtree with a subset of CSS Selectors Level 4.
- Parse selectors once and reuse them across queries.
- Traverse the tree and read text and attributes through borrowed node handles.
- Recover from malformed HTML and optionally retain a bounded list of parse
  errors.

DOM mutation and HTML serialization are planned for a future release.

## Installation

Requires Rust 1.88 or later. Install from
[crates.io](https://crates.io/crates/dom-parser):

```sh
cargo add dom-parser
```

## Usage

In Rust, the crate name is `dom_parser`. This example prints the text and
destination of each link in a navigation menu:

```rust
fn main() -> Result<(), dom_parser::SelectorError> {
    let html = r#"
        <nav>
            <a href="/tea">Tea</a>
            <a href="/coffee">Coffee</a>
        </nav>
    "#;
    let document = dom_parser::parse(html);

    for link in document.select("nav a")? {
        if let Some(href) = link.attr("href") {
            println!("{} -> {href}", link.text());
        }
    }

    Ok(())
}
```

See the [API documentation](https://docs.rs/dom-parser/latest/dom_parser/)
for supported selectors, parsing options, and more examples.

## Development

Install the `rustfmt` and `clippy` Rust components, then run:

```sh
make check
```

Run `make help` to list all targets. Coverage requires `cargo-llvm-cov`.
For AFL setup and fuzzing commands, see [FUZZING.md](FUZZING.md).

## Acknowledgments

The API shape is inspired by [`kuchikiki`](https://github.com/brave/kuchikiki),
a fork of the original `kuchiki`. `dom-parser` is an independent implementation
built directly on `html5ever` with flat-tree storage and borrowed node handles.

## License

Licensed under the [MIT License](LICENSE).
