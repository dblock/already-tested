# Changelog

All notable changes are documented here using [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Added

- [#20](https://github.com/dblock/already-tested/pull/20): Add Azure Repos and Azure Pipelines support with `--ci azure-pipelines`, verification of the queued merge commit, and an Azure Pipelines step template - [@dblock](https://github.com/dblock).

### Changed

- [#42](https://github.com/dblock/already-tested/pull/42): This repository's Test workflow skips the slowest tests that a payload claim lists and runs the rest; agents claim `test-macos-latest` with that payload and other checks in full, as the README describes - [@dblock](https://github.com/dblock).
- [#46](https://github.com/dblock/already-tested/pull/46): Speed up the Coverage workflow by installing `cargo-llvm-cov` from its release binary and running the release fixture test only on Ubuntu - [@dblock](https://github.com/dblock).
- [#54](https://github.com/dblock/already-tested/pull/54): Update serde to 1.0.230, because 1.0.229 was yanked - [@dblock](https://github.com/dblock).
- [#53](https://github.com/dblock/already-tested/pull/53): Pin GitHub Actions to commit SHAs, and have Dependabot update rust-crate-release and its Action in one pull request - [@dblock](https://github.com/dblock).
- [#56](https://github.com/dblock/already-tested/pull/56): Update rust-crate-release to 0.8.0, which checks the release prerequisites before it edits or publishes anything - [@dblock](https://github.com/dblock).

### Fixed

- [#48](https://github.com/dblock/already-tested/pull/48): Remove `package.homepage`, which Cargo warned was redundant with `package.repository` - [@dblock](https://github.com/dblock).

## [0.5.0] - 2026-12-03

### Added

- [#37](https://github.com/dblock/already-tested/pull/37): Add a screenshot of the job summary that runs CI normally on push events to the GitHub Actions docs - [@dblock](https://github.com/dblock).
- [#38](https://github.com/dblock/already-tested/pull/38): Add claim payloads: `claim --payload <file>` pushes a file of at most 1 MiB as a Git blob to `refs/already-tested/<sha256>` and records its digest in the claim, and the Action fetches it from the PR head repository, checks its digest, and returns its path in a new `payload` output instead of skipping - [@dblock](https://github.com/dblock).
- [#39](https://github.com/dblock/already-tested/pull/39): Add `claim --payload-ref <prefix>` and the Action's `payload-ref` input to keep payloads under a ref prefix other than `refs/already-tested` - [@dblock](https://github.com/dblock).
- [#41](https://github.com/dblock/already-tested/pull/41): Add `already-tested prune`, which deletes payload refs that no claim in an open pull request carries, reading pull requests with the GitHub CLI - [@dblock](https://github.com/dblock).

### Changed

- [#45](https://github.com/dblock/already-tested/pull/45): Find the work tree and resolve the source commit with one Git process, making claim creation and verification about 4 ms faster - [@dblock](https://github.com/dblock).
- [#44](https://github.com/dblock/already-tested/pull/44): Simplify the documentation and fix a broken link, a wrong return type, and incomplete interface lists - [@dblock](https://github.com/dblock).
- [#38](https://github.com/dblock/already-tested/pull/38): `Verification::Matched` has a `payload` field, `visit_matching_claims` passes the payload digest to its callback, `Options` has a `payload` field, and `verify --json` reports `payload` and the `matched_payload` reason - [@dblock](https://github.com/dblock).

## [0.4.0] - 2026-11-30

### Added

- [#32](https://github.com/dblock/already-tested/pull/32): Sign claims with Git's GPG or SSH signing key, label signed claims Verified or Unverified against the PR author's GitHub keys, add `require-signature` to skip only for Verified claims from authors with write access, add a `signature` output and annotations, show the signing key in claim disclosures, and link the workflow and source commit in job summaries - [@dblock](https://github.com/dblock).
- [#33](https://github.com/dblock/already-tested/pull/33): Add screenshots of skipped steps, PR-description claims, job summaries, and signature annotations to the README and docs - [@dblock](https://github.com/dblock).
- [#35](https://github.com/dblock/already-tested/pull/35): Add a 30-second narrated explainer video to the README, with its editable source in `assets/video` - [@dblock](https://github.com/dblock).
- [#36](https://github.com/dblock/already-tested/pull/36): Add an `already-tested` agent skill and plugin manifest for Claude Code and GitHub Copilot CLI marketplaces and `npx skills` - [@dblock](https://github.com/dblock).

## [0.3.0] - 2026-11-13

### Added

- [#28](https://github.com/dblock/already-tested/pull/28): Add `agent-instructions update` with Copilot/`AGENTS.md` detection, custom guide paths, managed policy references, local-edit protection, and release metadata refresh - [@dblock](https://github.com/dblock).
- [#27](https://github.com/dblock/already-tested/pull/27): Add `agent-instructions show` with release-matched consumer guidance in the CLI, native archives, and checksummed release assets - [@dblock](https://github.com/dblock).
- [#23](https://github.com/dblock/already-tested/pull/23): Add shared `--ci` selection with GitHub Actions and automatic defaults, a matching Rust API, and a neutral CI command - [@dblock](https://github.com/dblock).

### Fixed

- [#31](https://github.com/dblock/already-tested/pull/31): Commit release fixture inputs independently of unreleased notes and validate the already-dated release snapshot - [@dblock](https://github.com/dblock).
- [#30](https://github.com/dblock/already-tested/pull/30): Pin agent installation guidance to release-tagged documentation and advance its links during release - [@dblock](https://github.com/dblock).
- [#22](https://github.com/dblock/already-tested/pull/22): Verify claims against the queued PR merge instead of PR head so untested base-branch changes run CI - [@dblock](https://github.com/dblock).

### Changed

- [#26](https://github.com/dblock/already-tested/pull/26): Require measured elapsed time in claim labels, such as `lint - passed (29s)`, in contributor and user agent instructions - [@dblock](https://github.com/dblock).
- [#25](https://github.com/dblock/already-tested/pull/25): Require agents to publish eligible local CI claims after validation instead of omitting portable lint claims when a platform-specific environment is uncertain - [@dblock](https://github.com/dblock).
- [#19](https://github.com/dblock/already-tested/pull/19): Upgrade rust-crate-release to v0.1.2 to cache release-tool compilation dependencies without skipping release validation - [@dblock](https://github.com/dblock).

## [0.2.0] - 2026-11-13

### Added

- [#17](https://github.com/dblock/already-tested/pull/17): Add read-only local claim verification with text/JSON reports and distinct match, no-match, and error exit codes - [@dblock](https://github.com/dblock).
- [#16](https://github.com/dblock/already-tested/pull/16): Add automatic GitHub job summaries explaining matching claims and when to run normal CI without changing skip decisions - [@dblock](https://github.com/dblock).
- [#14](https://github.com/dblock/already-tested/pull/14): Add reproducible claim-generation and verification benchmarks using real Git repositories - [@dblock](https://github.com/dblock).
- [#12](https://github.com/dblock/already-tested/pull/12): Support check globs in claims and workflow gates, requiring each claim to cover the gate's entire scope - [@dblock](https://github.com/dblock).
- [#11](https://github.com/dblock/already-tested/pull/11): Default to a blanket workflow claim and document a prerequisite job that skips dependent CI jobs before runner allocation - [@dblock](https://github.com/dblock).

### Changed

- [#18](https://github.com/dblock/already-tested/pull/18): Document environment matching, explicit project-approved version differences, and honest agent disclosures - [@dblock](https://github.com/dblock).
- [#15](https://github.com/dblock/already-tested/pull/15): Organize detailed user documentation and complete workflow examples under `docs/`, preserving root design and contributor guides - [@dblock](https://github.com/dblock).
- [#14](https://github.com/dblock/already-tested/pull/14): Simplify scope verification and reuse committed snapshots across candidate claims to avoid repeated glob compilation and Git reads without changing matching behavior - [@dblock](https://github.com/dblock).
- [#10](https://github.com/dblock/already-tested/pull/10): Explain agent test-run claims in the README introduction and link to the introductory blog post - [@dblock](https://github.com/dblock).

## [0.1.1] - 2026-11-12

### Fixed

- [#9](https://github.com/dblock/already-tested/pull/9): Allow release tests to run against an already-dated changelog during release validation - [@dblock](https://github.com/dblock).

### Added

- [#8](https://github.com/dblock/already-tested/pull/8): Show the published crates.io version in a README badge - [@dblock](https://github.com/dblock).

### Changed

- [#3](https://github.com/dblock/already-tested/pull/3): Lead README setup with GitHub Actions and agent instructions, and document version-pinned release installers - [@dblock](https://github.com/dblock).
- [#6](https://github.com/dblock/already-tested/pull/6): Adopt rust-crate-release 0.1.1 for crates.io/GitHub publication and validated version/changelog updates, with Rust tasks for verified Dylint setup and native asset publication - [@dblock](https://github.com/dblock).
- [#7](https://github.com/dblock/already-tested/pull/7): Use the released verifier for repository CI, prepare the next patch development version, and adopt Keep a Changelog with synchronized release metadata - [@dblock](https://github.com/dblock).

## [0.1.0] - 2026-11-12

### Added

- [#1](https://github.com/dblock/already-tested/pull/1): Port the complete JavaScript project to Rust with compatible claims, native platform binaries, automatic installation, separate CI workflows, and general-purpose/spelling Dylint checks following `excalc-rs` - [@dblock](https://github.com/dblock).
- [#2](https://github.com/dblock/already-tested/pull/2): Simplify release-ready installation, GitHub Actions setup, and local claims, with AI agent instructions - [@dblock](https://github.com/dblock).

### Fixed

- [#4](https://github.com/dblock/already-tested/pull/4): Fix native Windows ARM64 selection under Git Bash and replacement of installed Windows binaries - [@dblock](https://github.com/dblock).

### Changed

- [#5](https://github.com/dblock/already-tested/pull/5): Speed up Dylint CI with verified upstream binaries and cached tooling, and fix driver builds after the Clippy branch rename - [@dblock](https://github.com/dblock).

[Unreleased]: https://github.com/dblock/already-tested/compare/v0.5.0...master
[0.5.0]: https://github.com/dblock/already-tested/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/dblock/already-tested/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/dblock/already-tested/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/dblock/already-tested/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/dblock/already-tested/compare/v0.1.0...v0.1.1

[0.1.0]: https://github.com/dblock/already-tested/releases/tag/v0.1.0
