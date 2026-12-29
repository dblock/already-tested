# Contributing

## Setup and Validation

Install Rust through rustup, and Git 2.29+. `rust-toolchain.toml` selects stable Rust 1.100.1 with formatting and Clippy. No Node/npm tooling is needed.

```sh
cargo install --locked cargo-dylint dylint-link --version 6.4.0
cargo test --locked --workspace --all-targets
cargo xtask lint
cargo xtask package
```

`cargo xtask lint` runs formatting, Clippy, document checks, and all configured Dylint libraries, and fails on warnings. Dylint is the default framework for new lint rules. Its CLI tools are pinned to 6.4.0, which builds drivers against the current Clippy default branch; the general-purpose suite and [dylint-spellcheck](https://github.com/dblock/dylint-spellcheck) are pinned separately. Dylint provisions their nightly compiler without changing normal builds. Spelling covers Rust comments, root Markdown documents, `docs/`, and `.github/copilot-instructions.md`; add genuine vocabulary to `.spellcheck.txt` and fix real typos.

`cargo xtask setup-dylint` installs checksum-verified Dylint 6.4.0 binaries into Cargo's bin directory with curl and tar, checking both archives before replacing installed tools. It needs a host with published upstream binaries; elsewhere, use the source installation above. The Dylint CI job runs it on a cache miss and caches the tools, nightly compiler, driver, and built lint libraries, keyed on platform, manifests, `Cargo.lock`, toolchain, setup task, and workflow configuration. Lint results are never cached.

CI follows [excalc-rs](https://github.com/dblock/excalc-rs): separate Test, Coverage, Lint, and Package workflows, with separate formatting/Clippy/document and Dylint jobs in Lint. Dylint runs `cargo dylint --all --fail-on-no-libraries -- --locked --workspace --all-targets --all-features` with `DYLINT_RUSTFLAGS="-D warnings"`. Markdown, YAML, and shell checks that no Dylint library covers stay in `cargo xtask docs`. There are no optional features, so there are no per-feature runs.

`cargo xtask package` builds, inspects, installs, and exercises the native archive, including checksum rejection. Run it on the target OS and CPU; CI covers all six targets. On Linux it needs the matching musl Rust target and `musl-tools` (see the Package workflow); on Windows it uses PowerShell and the OS tar. `cargo package --locked --allow-dirty` also verifies the source crate.

Run tests and lint right before committing for every development push. For distribution, installer, public-interface, or packaging changes, also run `cargo xtask package`. Reuse results only while content and configuration are unchanged. Run focused tests with `cargo test <name>`.

For coverage, install `cargo-llvm-cov` 0.9.3 and the toolchain's `llvm-tools-preview` component, then run `cargo llvm-cov --locked --workspace --all-targets --summary-only`. Inspect meaningful line and branch gaps; don't exclude real code or add trivial assertions to inflate coverage.

## Benchmarks

`cargo bench --locked --bench claims` measures the library against temporary Git repositories with 10 and 200 distinct 4,096-byte source files plus a workflow. Cases cover claim creation, matching named and glob claims, missing claims, stale named claims, and 31 distinct stale scopes that each cover the gate. Timings include Git process startup, reading committed files, scope matching, and hashing, but not fixture setup or claim preparation.

The harness reports the median, minimum, and maximum of nine samples after one warm-up per case. Compare release-mode runs on the same host under similar load. File system caches are warm; these are local latency measurements, not CI savings or statistical guarantees. Missing claims may measure below the printed millisecond resolution. `cargo test --locked --workspace --all-targets` runs a one-sample smoke check on the small fixture instead.

## Tests

Core tests use isolated real Git repositories, real CLI and Action processes, SHA-1 and SHA-256 object formats, and committed protocol conformance fixtures. Tests don't need Node. Maintenance tests cover heading and paragraph rules, YAML names, and platform selection. Package checks install real checksummed archives and test the installed CLI and Action.

Release tests use rust-crate-release's `GitProject` and `ReleaseTestProject` to copy the source, run the metadata hook through the real engine, and inspect released and development files in a disposable remote. The fixture runs focused Cargo and document checks; the outer suite runs full validation. Only native GitHub asset uploads use a small local command fixture, for interrupted uploads, retries, modified assets, and source or checksum mismatches. Dylint setup tests use real local archives and checksums, including rejected downloads that leave installed tools intact. Never use live credentials or publish from tests.

Workflows use explicit `matrix.entry` lists of compact inline objects, without generated axes or include/exclude. Coverage runs on Linux, macOS, and Windows with parallel Coveralls reporting. It always runs in CI, because local claims cannot upload coverage. Prefer verified current stable tools while keeping supported targets.

## Local CI Claims

Repository CI uses the released verifier named in `.github/ci-version`, before setting up Rust or running checks; it doesn't build one from source. Keep this pin on a published release even while Cargo and Action versions move to the next development version. Failed installation or verification runs CI normally. The Preview workflow builds the verifier of each PR from source and reports how it sees each gate's claim, including signatures, without gating anything, so you can see unreleased verifier changes on real PRs.

Claim only complete commands that passed, against the exact committed source, on the matching OS and CPU. Use the built CLI after committing:

```sh
target/debug/already-tested claim --workflow .github/workflows/test.yml --check test-macos-latest \
  --command 'cargo test --locked --workspace --all-targets' --environment '<actual Rust version, OS, and CPU>'
```

Test check IDs are `test-ubuntu-latest`, `test-macos-latest`, and `test-windows-latest`. `cargo xtask lint` covers both the portable `lint` and `dylint` checks. Package uses `package-<target>` after a native `cargo xtask package --target <target>`. Never claim other platforms, focused tests as full jobs, archive validation you didn't run, or Coverage, which runs only in CI.

Don't use file filters: repository CI hashes all tracked files. Paste the default disclosures unmodified and adjacent, without blank lines or outer bullets, with the actual command and environment and the canonical claims hidden inline. Regenerate after tracked changes.

Claim `test-macos-latest` with a payload rather than a full claim: run the complete suite with per-test times, list the slowest tenth, and pass that list as the payload, following [Skip the Slowest Tests](docs/payloads.md#skip-the-slowest-tests). Test then runs every other test on macOS. Don't also add a full claim for that check. Claim every other eligible check, such as `lint`, `dylint`, and `package-<target>`, in full, so PRs show both kinds.

## Pull Requests

Read [Design](DESIGN.md) and [Agent Instructions](AGENTS.md). Keep the README quick start short and put detailed user examples in the [documentation](docs/README.md); DESIGN, CONTRIBUTING, and RELEASING stay at the repository root. Documentation checks validate nested pages and relative links, and release metadata updates Action and installer pins in README and `docs/`.

Use `<username>/<topic>` branches from `master` in the existing checkout; use worktrees only for parallel tasks. Check status and worktrees first, and preserve unrelated changes.

Keep one coherent PR commit and squash-merge. Never develop/push directly on `master`, force-push it, or merge, publish, configure credentials, create tags/releases, or dispatch publication without explicit authorization.

Amend task-owned commits without asking after verifying ownership, recording the remote tip, reconciling changes, and validating locally. Push with `--force-with-lease` against that recorded SHA; never plain force or another task's work.

Keep Markdown paragraphs on one source line and headings/workflow display names in title case. Add meaningful changes under `[Unreleased]` in the Keep a Changelog category that fits, using linked PR/author format and predicting then verifying the PR number. Minor typos need no entry.

Include `Co-authored-by: Copilot <223556219+Copilot@users.noreply.github.com>` in AI-assisted commits; disclose AI authorship on behalf of `@dblock` in PRs/comments. Close issues through PR references, not manually.

After local validation, report pending CI without waiting. After an authorized merge, fetch with pruning and verify on GitHub that it merged and nothing unmerged or dependent remains; then switch to `master` and remove clean task-owned worktrees and merged branches. Never delete dirty worktrees, active PR branches, or `master`.

Follow [versioning rules](.github/copilot-instructions.md#versioning-and-releases) and [Releasing](RELEASING.md). The explicitly authorized standard release workflow publishes to crates.io and pushes validated release/development commits; it requires separately approved release-identity protection configuration. Normal development remains PR-only. Document released breaking changes, including `0.x`, in `UPGRADING.md` and link it from README.
