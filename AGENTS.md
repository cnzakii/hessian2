# hessian2 Agent Guide

This file is an entry point. [CONTRIBUTING.md](CONTRIBUTING.md) is the
guide for every change: read its Design, Interoperability, Tests, and Pull
requests sections before editing, and its Performance section before
optimizing. [RELEASING.md](RELEASING.md) covers releases.

`hessian2` maps Hessian 2.0 serialization bytes to Python objects and back:
`crates/hessian2-core` is the Rust reader and writer, `crates/hessian2-python`
the PyO3 extension, Python package, stub, and tests; `interop/java` and
`interop/go` are the pinned peers behind the golden bytes in
`crates/hessian2-python/tests/fixtures`.

## Rules for agents

- Ask before adding public API, a dependency, or a substantial design
  change, and before changing wire behavior; bring what Java peers do.
- Never update fixtures or expected output to make a test pass.
- Iterate with `make lint`, `make test-rust`, or `make test-python`, then run
  `make check`.
