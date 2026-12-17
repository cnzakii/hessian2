# Releasing

This applies only to maintainers preparing and publishing a release.

## Versions

The Python package `hessian2` and the Rust crate `hessian2-core` share
`[workspace.package].version` in the root Cargo.toml, but have separate
package artifacts and READMEs. The binding crate is not published. During
0.x, use a minor version for breaking public API changes and a patch version
for compatible fixes.

The minimum Rust version is `rust-version` in Cargo.toml; when changing it,
update the minimum-Rust jobs in `.github/workflows/ci.yml` and
`.github/workflows/release.yml` too.

## Prepare

Confirm package-index ownership and release approval before publishing, then
prepare the release in a focused pull request:

1. Set the workspace version, update lockfiles if needed, and move the
   `Unreleased` changelog entries under a `## [X.Y.Z] - YYYY-MM-DD` heading,
   with the UTC date. The tag run fails unless that heading exists for the
   tagged version. Keep an empty `Unreleased` section for later changes.
2. Run `make check` with Java and Go, inspect regenerated fixture
   differences, and check the minimum Rust version and the supported Python
   matrix.
3. Build and test distributions, not just the editable development install:

   ```console
   uv run --locked maturin build --release --locked --sdist \
     --manifest-path crates/hessian2-python/Cargo.toml --out target/dist
   cargo package -p hessian2-core --locked
   uv run --locked --group release twine check --strict target/dist/*
   ```

   `--sdist` builds the wheel from the source archive, checking that its Rust
   sources and READMEs are complete. Install the archives into clean
   environments and check import, version, nested objects, shared
   references, and free-threaded behavior. Per-version wheels are required;
   this project does not use abi3.

## Publish

Merge the release pull request, then push a tag such as `v0.1.0` and approve
the `release` deployment. The tag must match the workspace version and point
to a commit on `main`.

The **Release** workflow (`.github/workflows/release.yml`) runs on
release-related pull requests, manual dispatch, and `v*` tags; only tag runs
publish. It builds and tests a wheel for each supported CPython and platform
(its matrix is the authoritative list) and the source archive, checks the
complete artifact set, publishes that Python artifact set without rebuilding
it, and publishes the Rust crate from the same commit. It then creates the
GitHub Release from the version's changelog entry.

Publishing uses Trusted Publishing, so no registry token is stored. PyPI
(`hessian2`) and crates.io (`hessian2-core`) both trust owner `cnzakii`,
repository `hessian2`, workflow `release.yml`, and environment `release`,
which accepts only `v*` tags and waits for maintainer approval. Renaming the
workflow file or the environment breaks publishing until both registries are
updated.

If publication partially succeeds, rerun only the failed jobs using the
original artifacts. Never replace an uploaded file or rewrite a released tag;
use a new version for bad artifacts.
