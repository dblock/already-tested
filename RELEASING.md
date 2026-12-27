# Releasing

We release using the principles of [Releases as Code](https://code.dblock.org/2026/11/12/releases-as-code.html).

The manual Release workflow uses [rust-crate-release](https://github.com/dblock/rust-crate-release) to publish the exact verified Cargo archive to crates.io, push the release commit and tag, create a GitHub Release, and push the next development version. It then attaches all six native archives and their checksums, both installer scripts, and `agent-instructions.md` with its checksum. Installation needs only the native binary, not Cargo.

Publishing, tags, credentials, protection changes, and release dispatch each require explicit authorization.

## One-Time Setup

Follow the upstream [first-publication and trusted-publishing instructions](https://github.com/dblock/rust-crate-release/blob/master/docs/actions.md). crates.io requires a first publication with a short-lived API token before GitHub OIDC trusted publishing can be configured. Use Cargo's interactive login; never put credentials in commands, repository files, or chat. Confirm publication and revoke the token. Don't dispatch Release for that version; first advance and synchronize the next unpublished version.

On crates.io, configure a trusted publisher for owner `dblock`, repository `already-tested`, workflow `release.yml`, and environment `release`. Restrict that GitHub environment to the default branch and require maintainer approval. The release job requests `actions: read`, `contents: write`, and `id-token: write`; no long-lived Cargo token secret is used.

**The release engine pushes release and development commits directly to `master`, which PR-only protection blocks.** Before authorizing a release, a maintainer must separately approve and configure a narrow exception for the release identity and allow `vX.Y.Z` tags. Workflow permissions alone do not bypass rules. Normal development remains PR-only.

## Version and Validation

Check crates.io and GitHub Releases before choosing a version, and keep an unpublished version unchanged. Follow the [versioning rules](.github/copilot-instructions.md#versioning-and-releases): keep the Cargo manifest, lock file, and Action binary version in sync, with pending notes under `[Unreleased]`.

`rcr.toml` selects Keep a Changelog, all workspace tests, strict lint, and native package validation. rust-crate-release defaults to the next patch version, so there is no `next-version` override. The `[Unreleased]` comparison starts at the last published tag; each dated section lists only changes in that release.

The release Action caches compiled dependencies for its own workspace and this one. Only compiler work is reused: tests, lint, archive checks, preservation guards, and next-development validation still run.

The workflow builds and validates all six native archives before publishing to the registry. Each native job runs its installed executable on the matching OS and CPU; Linux uses musl and Windows links the CRT statically. The release job installs Rust components, Dylint, and musl tooling before invoking the Action, so it doesn't need `setup-command`. Release validation also tests the prepared source and its actual `.crate`. Never substitute rebuilt archives for the retained validated ones.

## Run a Release

Merge the intended version and changelog notes to `master`. Verify the one-time setup, current registry state, and release rules. Only after explicit authorization, dispatch Release at that revision with `publish=true`. With `publish=false`, it only builds native artifacts, without publishing or tagging.

Don't create the tag in advance: rust-crate-release dates the changelog and creates the release commit and tag. Before publishing to crates.io, it preserves and independently verifies the uploaded recovery archive, Git bundle, and source inputs. The Action is pinned to a full reviewed release commit, and the `rust-crate-release` crate in `xtask/Cargo.toml` must be on the same version. Dependabot updates both in one pull request.

Native artifacts stay outside the checkout, so next-development validation cannot replace them. After the crate release succeeds, `cargo xtask publish-native-assets` checks that the release tag differs from the native-build source only in `CHANGELOG.md`, verifies all six checksums, and uploads the retained archives and the installers from the tag. It rejects a missing, draft, or `prerelease` GitHub Release. Existing assets must match byte for byte; changed assets are never overwritten.

Each native archive contains the instructions its executable prints with `agent-instructions show`, and the source crate includes their template. The standalone instruction assets are rendered from that template at the release tag with the released version, never from next-development files, and are checked on upload like archives and installers.

After publication, verify the released version and checksum on crates.io, all native assets, both versioned installer URLs, the instructions and their checksum, and the tag. Install with automatic selection and with an explicit version. Verify the Action installs that same release, not a rebuilt tree or a moving HEAD.

## Next Development Version

rust-crate-release moves the Cargo manifest and lock file to the next patch development version, turns `[Unreleased]` into a dated release section, updates comparison links, and adds a fresh `[Unreleased]` section.

The `cargo xtask release-metadata` hook then:

- Moves the Action defaults in `action.yml` and `scripts/action.sh` to that development version.
- Points Action and installer references and release-tagged installation links in README and `docs/`, and `.github/ci-version`, at the version actually published.
- Regenerates `.github/instructions/already-tested.instructions.md` and its reference in `.github/copilot-instructions.md` with the next development binary, keeping the body version and checksum in sync. It never overrides customized guides or handwritten policy; `AGENTS.md` points to the shared Copilot instructions.

Design and contributor prose avoid version numbers that would need updating.

The engine validates these edits, then commits and pushes them directly to `master`; there is no next-version PR. Pushes made with the workflow token don't trigger ordinary CI, so release validation runs all configured tests, lint, and native package checks before the push.

## Recovery

Publication can succeed and a later push, GitHub Release, development update, or native upload still fail. Check the actual crates.io, Git, and GitHub state before retrying, and don't start a fresh run against the advanced development version.

Follow the upstream [recovery instructions](https://github.com/dblock/rust-crate-release/blob/master/docs/recovery.md) with the original run's retained crate, bundle, and source inputs. Never move a published tag, discard unrelated changes, or overwrite published versions.

If only the native upload failed, keep the original run's twelve native artifact files and use the original source checkout with its release tag. After explicit authorization, rerun `cargo xtask publish-native-assets` with `NATIVE_ARCHIVE_DIRECTORY` pointing to those files, `RELEASED_VERSION` set to the released numeric version, the original build's `GITHUB_SHA`, and the usual `GH_REPO`, `GH_TOKEN`, and optional `GITHUB_STEP_SUMMARY` values. It uploads only missing assets and verifies existing ones; it never creates a release or republishes the crate.
