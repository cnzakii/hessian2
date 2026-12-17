# Contributing

Bug fixes, interoperability cases, documentation, API feedback, and measured
performance improvements are welcome. Please follow the
[Code of Conduct](CODE_OF_CONDUCT.md). Report suspected vulnerabilities
privately as described in [SECURITY.md](SECURITY.md), not in public issues.

Discuss new public APIs, dependencies, or substantial design changes in an
issue before starting them. A small fix with a reproducer can go directly to
a pull request.

## Development

You need CPython 3.11+, Rust stable, uv, Make, and a C compiler/linker.

```console
rustup component add rustfmt clippy
uv sync --locked
make check
```

- `make lint` runs rustfmt, Clippy, Ruff, and ty; their output is the style.
- `make test-rust` runs the Rust tests; `make test-python` builds the
  extension in release mode and runs the Python tests.
- `make check` runs all of them. CI runs the full Python, platform, and
  minimum-Rust matrix; locally, run the focused tests and `make check`.

On Windows, use a shell with Make or run the commands in the Makefile
individually. To test free-threaded Python without changing your main
environment:

```console
UV_PROJECT_ENVIRONMENT=target/dev-314t uv sync --locked --python 3.14t
UV_PROJECT_ENVIRONMENT=target/dev-314t uv run --locked --python 3.14t pytest
```

## Design

- Hessian 2.0 serialization is the whole product. RPC envelopes, framework
  conventions, transports, and other formats belong to callers.
- The Python API comes first. The Rust crate `hessian2-core` is published as
  a by-product and is never a reason to bend the Python side.
- Wire parsing, encoding forms, and per-stream tables live in the Rust core,
  which does not depend on PyO3. The binding maps Python values and keeps
  inputs, outputs, and errors natural for Python, following mainstream
  serialization libraries such as `pickle`, `json`, and msgspec.
- Validate where data enters: the peer's bytes and the arguments of public
  functions. Code a caller registers (converters, post-init methods, default
  factories) is trusted.
- Input checks are never bypassed for speed.
- The extension supports free-threaded CPython. Another thread, or code an
  iteration runs, can change a caller's dict or set: iterate a copy or check
  for changes, as PyO3's dict iterator panics on a size change.
- Before 1.0, replace an incorrect design directly, without aliases or
  compatibility layers.

## Interoperability

Java decides wire behavior. Write what Caucho's reference implementation and
hessian-lite write. Read whatever the
[specification](http://hessian.caucho.com/doc/hessian-serialization.html)
allows or Java peers actually send, whichever is looser. Where the
specification contradicts itself, follow Java. Changes must preserve
reference numbering, class/type tables, UTF-16 string lengths, and error
handling.

Install JDK 17 and Go to regenerate and check the pinned peers; set
`JAVA_HOME` if Java is not on PATH:

```console
make fixtures-java fixtures-go
make test-python-live-java test-python-live-go
```

Inspect fixture diffs; never update expected output just to make a test pass.
Add the smallest case reproducing a bug, and tell peer differences from bugs
in this library.

## Tests

- A test states one claim about a contract (the wire format, what Java peers
  write and read, a docstring, or an error a caller can act on) and fails on
  a plausible wrong implementation. When a test needs an input the contract
  excludes, fix the test; never add guards or fallbacks to the code for it.
- Put it where the contract is owned: wire forms, chunking, stream tables,
  and malformed bytes in `crates/hessian2-core/tests`; the mapping between
  Python and Hessian values in `crates/hessian2-python/tests`; golden peer
  bytes, with their provenance, in `crates/hessian2-python/tests/fixtures`.
- Take edge cases from the wire format: the first and last value of each
  compact form and one past each end; empty, chunked, and maximal strings and
  binary; surrogate pairs and lone surrogates; `-0.0` and NaN; references to
  self, to a value still being decoded, and out of range; truncation at every
  byte; unknown tags; trailing data; nesting at `max_depth` and one past it.
- Use Hypothesis and cargo-fuzz for hostile input; see
  [fuzz/README.md](fuzz/README.md).

README examples run in `test_readme.py`, and Rust README examples run as
doctests. The Pydantic example needs the `readme` dependency group and is
skipped without it:

```console
uv run --with pydantic pytest crates/hessian2-python/tests/test_readme.py
```

To reproduce the coverage reports CI uploads (the Rust one needs
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov)):

```console
uv run --locked pytest --cov=hessian2 --cov-branch --cov-report=term-missing
cargo llvm-cov -p hessian2-core --locked
```

## Performance

Build the release extension before measuring:

```console
uv --directory crates/hessian2-python run --locked maturin develop --release
uv run --locked --group bench python benchmarks/bench_paths.py --fast -o target/paths.json
uv run --locked --group bench python benchmarks/bench.py --fast -o target/formats.json
```

For before/after measurements, use separate release builds with the same
Python version and samples, then `python -m pyperf compare_to BEFORE AFTER`.
Check small objects and short strings as well as the workload being
optimized, and keep only changes that measurably help. Report the machine,
versions, sample construction, and whether strings were already UTF-8 cached
in the pull request. Results from other formats are not wire-equivalent.

For the same Hessian samples across Python, Java, and Go:

```console
make interop-java
uv run --locked --group bench python benchmarks/bench_hessian.py
```

## Pull requests

- Describe behavior and breaking changes in the pull request.
- A contract changes in one pull request: for Python, its runtime code,
  exports, `_core.pyi` stub, tests, README examples, and changelog; for Rust,
  its code, rustdoc, tests, and changelog.
- Add an entry under `Unreleased` in [CHANGELOG.md](CHANGELOG.md) for any
  user-visible change, a line or two each.
- Do not commit raw benchmark files: they contain machine paths and host
  metadata.
- Pull requests are squash-merged: the title and description become the
  commit message on `main`, so keep both current.

Releases are described in [RELEASING.md](RELEASING.md).

## License

Contributions are licensed under the project's [MIT License](LICENSE).
