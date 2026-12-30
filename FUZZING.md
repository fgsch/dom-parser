# Fuzzing

The fuzz package contains AFL++ harnesses for selector parsing, selector
matching, and full-document/fragment parsing. Selector and HTML payloads are
capped inside each harness after the input framing has been decoded.

## Corpus replay

Run `make fuzz-check` from the repository root to replay the files in
`fuzz/in-dom`, `fuzz/in-match`, and `fuzz/in-parse` through their respective
harnesses. This requires only Rust and Make, not AFL++. It runs as part of
`make check`. On pull requests and pushes to `main`, CI also replays the seeds
with `RUSTFLAGS="--cfg fuzzing" make fuzz-check` to exercise the fuzzing build.
If a test fails, the last seed printed by that test identifies the input to
reproduce.

## Campaigns

Install `cargo-afl` with a C compiler and Make available. It builds AFL++
for the active Rust toolchain.

```sh
cargo install --locked cargo-afl --version 0.18.2
```

From the repository root, build and run a target:

```sh
make fuzz-dom         # document and fragment parsing/traversal
make fuzz-parse       # selector parser
make fuzz-match       # selector matching against parsed HTML
```

AFL runs until interrupted with Ctrl-C. To limit a run to five minutes, use
`make fuzz-dom FUZZ_ARGS="-V 300"`. The default output directories are
`fuzz/out-dom`, `fuzz/out-match`, and `fuzz/out-parse`. Resume an existing
campaign by using `-` as the AFL input corpus while preserving its output
directory, for example:

```sh
make fuzz FUZZ_TARGET=dom_parse FUZZ_INPUT=- FUZZ_OUT=out-dom
```

Use `make -C fuzz clean` to remove AFL output directories and the fuzz package's
build artifacts.

## Scheduled fuzzing

The **Fuzzing** workflow runs each target for five minutes on Linux every
night. Each job reports bitmap coverage, stability, executions per second,
new corpus inputs, crashes, and hangs in both the job summary and the workflow
logs. To run it manually, select
**Actions → Fuzzing → Run workflow**.
A crash or hang fails the affected job. For newly discovered failures,
download the job's `afl-*.tar.gz` artifact and extract it at the repository
root. If an initial seed fails, AFL++ reports its name in the job log instead
of saving an artifact. Use the corresponding file in `fuzz/in-*`.

## Corpus formats

### `dom_parse`

The first byte selects a fragment context from `body`, `tbody`, `select`,
`template`, and `noscript` using the byte value modulo five. In the second byte,
bit 0 enables retention of up to eight parse errors and bit 1 enables scripting
for fragment parsing. Full-document parsing uses the default options. The
remaining bytes are HTML, capped at 4 KiB. For both parses, the harness checks
the error limit, node identity, and parent/child links. It compares `*` matches
with element descendants in document order, including separate walks of
template contents.

When the error buffer is full (including a limit of zero), verifying truncation
requires a second parse with one extra slot. `make fuzz-check` always performs
this check. Live AFL++ campaigns sample about one in 16 inputs using a fixed
hash of the capped input. Replaying the same input with the same build makes
the same choice.

For readable prefixes, `A` through `E` select the five contexts in order
and `0` through `3` set the two flags. For example, `B1<tr><td>cell` parses
the HTML in a `tbody` context with error retention enabled.

### `selector_match`

Preferred seeds contain a selector and HTML separated by this exact byte
sequence:

```text
---HTML---
```

For example:

```text
main > article.featured
---HTML---
<main><article class="featured">match</article></main>
```

When the separator is absent, the input is split in half. The harness consumes
at most 1 KiB of selector and 4 KiB of HTML. Besides crash detection, it checks
selection/first-match consistency and duplicate results. For documents with
at most 256 elements, it compares document and subtree queries with
`Selector::matches`, including the subtree root when it matches. The standalone
checks visit a fresh clone in reverse document order so they start with empty
sibling-position caches and populate them in a different order.

### `selector_parse`

The entire file is interpreted as a selector after lossy UTF-8 decoding. At
most 4 KiB is consumed.

## Reproducing a crash or hang

Locate saved inputs with:

```sh
find fuzz/out-* -type f \( -path '*/crashes/id:*' -o -path '*/hangs/id:*' \)
```

To replay a single input, build the relevant target and pipe the file to it:

```sh
make -C fuzz fuzz-build FUZZ_TARGET=dom_parse
fuzz/target/debug/dom_parse < fuzz/out-dom/dom_parse/default/crashes/id:000000,...
```

Use the actual path printed by `find`; AFL output layouts and crash filenames can
vary by version. Preserve minimized reproductions by adding readable seeds to
the corresponding `fuzz/in-*` directory.
