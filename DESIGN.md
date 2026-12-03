# Design

## Trust and Interfaces

Trusted PR-description claims avoid duplicate CI against matching committed source and workflows. They are not execution evidence or a security boundary. Anyone who can edit the description can write an unsigned claim. [Signed claims](#signed-claims) bind a claim to the PR author's GitHub signing keys, which only attributes the statement.

The stable interfaces are `already-tested claim`, `already-tested verify`, the v1 claim/hash protocol, the signature comment, and Action inputs `check`/`files`/`require-signature`/`token` with string outputs `skip` (`true` or `false`) and `signature` (`verified`, `unverified`, or `none`). Project languages and toolchains are independent of this implementation. The JavaScript predecessor is [already-tested-js](https://github.com/dblock/already-tested-js).

Rust implements the shared library, CLI, and CI adapters. `already-tested ci` is the neutral CI entry point; `already-tested action` remains a fixed GitHub Actions compatibility entry point, including for wrappers selecting older binary releases. Git 2.29+ is the only external runtime command for unsigned claims; signing also runs the configured `gpg` or `ssh-keygen` program, and the Action uses `curl` to read signing keys. No Node/npm, Rust runtime, separate service, automatic test execution, or test-runner adapter is required by the executable.

`Options.ci` and CLI `--ci` share `auto` and `github-actions` selection. The Rust `Ci` type defaults to `Auto`, which currently resolves to GitHub Actions, the only supported system. Selection controls workflow validation and adapter routing, not canonical claim bytes or hash framing. It does not infer a system from remotes, workflow filenames, or repository contents.

## CLI and Claim Format

```sh
already-tested claim --workflow .github/workflows/test.yml --check unit
```

Paths are repository-relative even when called from a subdirectory. Workflows must be tracked `.yml`/`.yaml` files directly under `.github/workflows/`. Named check IDs use 1-128 ASCII letters, numbers, periods, underscores, colons, slashes, or hyphens, beginning with a letter/number. Checks may also be case-sensitive globs using [globset syntax](https://docs.rs/globset/latest/globset/#syntax): `*`, `?`, character classes/ranges/negation, and brace alternatives. Backslash escaping is enabled on every platform; ordinary wildcards match `/` too. Patterns must be 1-128 ASCII characters without whitespace or control characters and match at least one valid named ID. Omitting `--check` defaults to `*`: a trusted statement that all work covered by that workflow's gate ran.

| Option | Meaning |
| --- | --- |
| `--check <identifier>` | Named check or glob; default: `*` |
| `--files <pattern>` | Repeat to select tracked files; default: all |
| `--summary <text>` | Expandable label; default: `<check> - passed`, or `All workflow checks - passed` for `*` |
| `--command <text>` | Command actually validated; recorded, never executed |
| `--environment <text>` | Tested project's toolchain/OS; never inferred |
| `--payload <path>` | Push a file as a blob and record its digest; see [Payloads](#payloads) |
| `--payload-ref <prefix>` | Ref prefix for `--payload`; defaults to `refs/already-tested` |
| `--raw` | Canonical comment only; incompatible with display metadata |
| `--help` | Usage, also printed with no arguments |
| `--version` | Package version; must be used alone |

Default stdout is one `details` section, final newline, no progress logs. Its tight bullets contain supplied command/environment, workflow, check, commit, and visible content SHA-256. The canonical comment is hidden inline on the hash bullet. Concatenate sections without outer bullets or blank separators; GitHub controls visual margins.

Display metadata must be nonempty, single-line, and NUL-free. Summary HTML is escaped and inline code fences safely contain backticks. Metadata is trusted prose, not a hash input. Errors exit one on stderr and produce no claim; success exits zero. Help/version need no repository.

The canonical representation is byte-compatible with JavaScript v1:

```text
<!-- already-tested:v1 {"workflow":".github/workflows/test.yml","check":"unit","hash":"sha256:0000000000000000000000000000000000000000000000000000000000000000"} -->
```

Verification searches for the exact expected canonical string among any description text. If a candidate claim has a different check scope, it must cover the gate's entire scope, and its canonical hash is recomputed using the claim's own pattern. Alternate JSON formatting, unknown versions, malformed claims, and changed hashes cannot match. Named-check v1 bytes and the hash algorithm are unchanged.

`already-tested verify` reads a claim or description from standard input or `--body-file` and checks committed HEAD source and workflow. Input is UTF-8, capped at 1 MiB. It ignores dirty working-tree/index content and never fetches or edits PRs. Exit codes distinguish match (`0`), no match (`1`), and input/verification error (`2`). Optional JSON reports include `skip`, a reason/message, the matched scope, and any payload digest; verdicts also identify the requested workflow/check. Error JSON goes to stdout rather than mixing human diagnostics into the stream. See [local verification](docs/cli.md#verify-a-claim).

The shared `verify_committed_claim` entry point validates the repository and policy even when no supported claim is supplied. Existing `verify_claim` and `verify_claim_details` retain their missing-claim fast path for CI. Both use the same canonical matching logic, committed snapshots, and resource limits. A non-match does not identify individual changed files or distinguish changed content from changed selection policy.

## File Selection and Hashing

Omitting filters selects all tracked files. Otherwise use the same Git pathspecs on both sides: repeated CLI `--files` and newline-separated Action `files`. Trim ECMAScript whitespace, deduplicate, and sort by UTF-16 code units, matching JavaScript. Equivalent-looking policies remain distinct. Attribute-based pathspecs and selections matching no tracked files are errors.

```sh
already-tested claim --workflow .github/workflows/test.yml --check unit \
  --files 'src/**' --files 'test/**'
```

Always include the executing workflow. Hash JSON `["already-tested",1,workflow,check,patterns]` plus LF. For each file sorted by UTF-16 path order, hash JSON `[path,mode,byteLength]`, LF, then exactly that many raw blob bytes. Use SHA-256 and JavaScript-compatible compact JSON escaping. Commit IDs are not hash inputs; identical inputs across commits or Git object formats can reuse claims.

The CLI rejects all staged/unstaged tracked changes, regardless of filters, and hashes HEAD. Ignored/untracked files are excluded: commit all intended inputs. The Action hashes the queued source commit from `GITHUB_SHA`, normally GitHub's synthetic PR merge, and uses the actual executing workflow commit from `GITHUB_WORKFLOW_SHA`. Base-branch changes to selected files or the executing workflow invalidate old claims. Different commit IDs alone do not invalidate identical covered content.

Temporary Git indexes evaluate pathspecs without changing the caller's index. Read committed blobs, disable replacement objects, never execute claim text or working-tree filters, and never fetch automatically. Each Git command's output is capped at 64 MiB. Regular/executable/binary files work; selected symlinks, submodules, and invalid UTF-8 paths are errors.

Each verification loads one committed snapshot and reuses its entries and blob bytes across candidate scopes. Each candidate is still hashed with its own check identity. Snapshots are never cached across calls, and a distinct executing-workflow revision still supplies the workflow bytes regardless of source filters.

## GitHub Action

The composite Action invokes a platform-selected native binary. No separate CLI installation step is needed in the workflow.

| Input/Output | Meaning |
| --- | --- |
| `check` input | Named check or glob; omitted or empty defaults to `*`; a claim must cover its entire scope |
| `files` input | Optional newline-separated Git pathspecs; must match CLI `--files` |
| `require-signature` input | `true` requires a Verified claim from an author with write access |
| `payload-ref` input | Ref prefix of payloads in the PR head repository; defaults to `refs/already-tested` |
| `token` input | Reads the PR author's public signing keys; defaults to `github.token` |
| `version` input | Binary release; defaults to the Action's version |
| `skip` output | String `true` for a matching claim; otherwise `false` |
| `signature` output | `verified`, `unverified`, or `none`; Verified and Unverified also print a notice or warning annotation |

Use `if: steps.tested.outputs.skip != 'true'` on each replaceable step, with `tested` as the Action step ID. Pin a reviewed Action commit for immutable workflow dependencies.

Omit `check`, leave it empty, or explicitly set `check: '*'` to require coverage of all valid check IDs. A `test-*` claim covers a `test-linux` or `test-l*` gate, but a `test-linux` claim does not cover `test-*`, and `test-*` does not cover `*`. Mere overlap is insufficient. One claim must cover the entire gate; separate partial claims are not combined. Agents must run every check and environment covered by their claim's scope.

Scope containment uses bounded deterministic automata over valid named IDs, not matching glob text against other glob text or enumerating claims in the PR as an inventory. Compilation is limited to 1 MiB each for the DFA and determinization workspace; comparisons visit at most 16,384 state pairs and consider IDs up to 128 characters. Verification examines at most 32 distinct relevant scopes including the gate itself. Invalid or empty scopes and exceeded resource limits request normal CI.

For all-or-nothing job skipping, expose `skip` as a prerequisite job output and gate each covered job with `needs` and `if`. Include a status expression such as `!cancelled()` and test the prerequisite result so a failed verifier runs normal CI instead of silently skipping dependent jobs. Existing dependencies and conditions must remain intact. This pattern avoids allocating dependent runners but adds a prerequisite runner and scheduling delay when CI must run; it does not cancel the workflow or skip independent jobs. See [Skip All Remaining Jobs](docs/skip-jobs.md) for a complete workflow and agent instructions.

Only `pull_request` events can skip CI. Trigger on `opened`, `synchronize`, `reopened`, and `edited`; use depth-2 checkout to retain queued source and executing-workflow commits. Custom/reusable workflows must make those specific commits available too and test that same queued source; checkout HEAD cannot override verification. Missing or invalid source IDs request normal CI without falling back to PR head. Distinguish check IDs across jobs and environments.

Missing/stale/malformed claims, missing objects, unsupported inputs, installation/download failures, and other operational verification errors request normal CI. Failure to write `GITHUB_OUTPUT` fails the Action instead of pretending to deliver a decision. Matching claims skip conditioned steps or dependent jobs, never the enclosing workflow itself.

`verify_claim_details` retains the canonical matching claim's scope; `verify_claim` preserves the Boolean interface. The Action appends an escaped, bounded report to `GITHUB_STEP_SUMMARY` after writing its decision to `GITHUB_OUTPUT`. Reports show the gate, matched scope, workflow, and source commit when verification completes, or a normal-CI fallback reason otherwise. They never treat display metadata as evidence or infer which downstream jobs actually skipped. Summary failures only warn; installer failures also produce a report without weakening the normal-CI fallback. See [job summaries](docs/github-actions.md#job-summaries).

## Payloads

A claim may carry `"payload":"sha256:<hex>"`, the digest of an opaque file of at most 1 MiB, such as tests to skip. The field follows `hash`, so claims without it keep their v1 bytes, and the signature covers it. Verifiers that predate payloads never match such a claim, because matching is exact, so they run CI normally. A payload claim never skips; the Action returns the file's path in its `payload` output, and the workflow decides what it means. A full claim for the gate wins over a payload claim.

The CLI writes the file as a blob and pushes it to `<prefix>/<hex>` on the branch's push remote with the user's Git credentials. The prefix defaults to `refs/already-tested`; `--payload-ref` and the Action's `payload-ref` input change it, so the CLI and the workflow agree on it and the claim never records it. A prefix must start with `refs/` and stay out of `refs/heads/` and `refs/tags/`, where a blob would look like a broken branch or tag, and is limited to URL-safe ref characters because the Action puts it in an API path. GitHub allows refs to point directly at blobs; they are not branches. The Action reads that ref from `pull_request.head.repo` through the REST API, because a fork's objects are not readable through the base repository, then fetches the raw blob, checks its size and digest, and writes it to `RUNNER_TEMP`. It fetches only for an accepted claim, after `require-signature`. The PR description never contains the file, and GitHub's undocumented attachment uploads are not used.

Rules for future sources:

1. The digest is the payload's identity. Its `sha256:` prefix leaves room for other algorithms, and an unknown or malformed digest never matches.
2. The workflow, not the claim, decides where payloads may come from. Today the only source is the head repository ref; a later Action input, such as `payload-sources`, could allow more.
3. A claim that must name a location adds a new optional field, such as `payload-location`. `payload` never changes meaning.
4. Anything a verifier does not recognize, or cannot fetch and check, runs CI normally.

`already-tested prune` deletes payload refs nobody needs. Only someone who can push to the head repository can delete its refs, and the base repository's Action token cannot write to a fork, so pruning is a CLI command that uses the contributor's Git credentials. It lists `<prefix>/*` on the push remote with `git ls-remote`, reads every open PR description in the base repository with `gh api --paginate`, and keeps a ref when a claim in any open PR carries its digest, whoever opened the PR, because the digest is the payload's identity. It deletes the rest in one `git push --delete` per 100 refs. If `gh` or the listing fails, it deletes nothing, because an incomplete keep set would delete live payloads. Deleting too much is safe by rule 4: a missing payload only runs CI normally. The repository defaults to the `upstream` remote's GitHub repository, else the pruned remote's.

## Signed Claims

A signature is a separate hidden comment, `<!-- already-tested:signature {"format","signature"} -->`, immediately after the claim it signs. It is a detached OpenPGP or SSH signature (namespace `already-tested`) over the exact canonical claim bytes, so v1 claim bytes, hashing, and older verifiers are unchanged and prose edits do not invalidate it. Verifiers consider at most eight distinct signatures per claim.

The CLI signs with Git's commit-signing configuration (`gpg.format`, `user.signingkey`, and signing programs). `--sign`/`--no-sign` take precedence over `already-tested.sign`, then `commit.gpgsign`; otherwise claims are unsigned. Signing failures fail the command without output. `x509` is unsupported.

The Action binds a signature to the `pull_request.user` account by fetching its GPG keys and SSH signing keys from the REST API (`GITHUB_API_URL`, up to ten pages of 100), not authentication keys. The token is passed to `curl` on standard input, never on the command line. Signing must use the author's own keys, agents, and devices, so it runs the configured program as Git does. Verification is in-process and needs neither program on the runner: [rPGP](https://github.com/rpgp/rpgp) (`pgp`) parses GitHub's `raw_key` and accepts the primary key or a subkey with a valid binding when GitHub marks it signing-capable, and RustCrypto's `ssh-key` checks SSH signatures. Both are permissively licensed pure Rust, unlike Sequoia's LGPL and default C backend. Keys GitHub reports as revoked or expired are ignored. Keys are fetched once per run and only when a matching claim is signed. The repository is not part of the signed bytes: claims already depend on source and workflow hashes, and the signer's identity is what the signature adds.

Signed matching claims add a Verified or Unverified row to the job summary; lookup failures are Unverified, never errors. Without `require-signature`, labels never change the decision. With it, verification continues past unverified matches to any Verified one, and skipping additionally requires `author_association` OWNER, MEMBER, or COLLABORATOR. Invalid `require-signature` values request normal CI.

Hashes do not prove execution, environment equivalence, external state, dependencies outside selected files, or compatibility with a newer base. Preserve independent integration/platform checks and branch protection.

## Binary Distribution

`already-tested agent-instructions show` prints version-matched consumer guidance embedded from `assets/agent-instructions.md`, with no repository or network access. The source crate includes the template; native archives contain the rendered document alongside the executable and license. Release publication renders standalone instructions and their checksum from the tagged template. Project contributor instructions are separate; upgrading a binary does not edit downstream policy.

`already-tested agent-instructions update` is an explicit offline operation on the current Git working tree. When `.github/copilot-instructions.md` exists, it writes `.github/instructions/already-tested.instructions.md` and adds or refreshes a managed reference in the Copilot file, leaving `AGENTS.md` untouched. Otherwise it writes `.already-tested/agent-instructions.md` and updates `AGENTS.md`, creating that entry point if absent. Handwritten content outside the marked reference stays unchanged.

`--path` overrides the guide's repository-relative destination without changing entry-point detection. Files ending in `.instructions.md` include Copilot's repository-wide `applyTo: "**"` front matter. Paths cannot escape the working tree, target Git metadata, or replace either policy entry point. Symbolic links and targets that are not regular files are rejected. Each file is replaced atomically, and identical contents are a no-op. A wrapper checksum identifies unedited managed guides from older releases offline; this is edit detection, not a security boundary. `--force` deliberately replaces customized guides, never handwritten policy. Changing destinations does not delete old copies or references in other entry points.

| Platform | Target |
| --- | --- |
| Linux x86_64 | `x86_64-unknown-linux-musl` |
| Linux ARM64 | `aarch64-unknown-linux-musl` |
| macOS Intel | `x86_64-apple-darwin` |
| macOS Apple Silicon | `aarch64-apple-darwin` |
| Windows x86_64 | `x86_64-pc-windows-msvc` |
| Windows ARM64 | `aarch64-pc-windows-msvc` |

Linux uses musl static linking; Windows statically links the MSVC runtime. macOS uses OS-provided system libraries. There is no single universal binary. Installers detect OS/CPU, including Apple Silicon under Rosetta and native Windows architecture, then select `already-tested-<target>.tar.gz`.

Each archive contains the executable and MIT license, with an adjacent `.sha256` file. Installers verify SHA-256 and executable version before replacing an existing install. These checks detect corruption, not an untrusted release publisher.

Each GitHub Release also includes `install.sh` and `install.ps1` as downloadable assets. Use versioned URLs and version arguments to pin both the installer and binary.

Release orchestration uses rust-crate-release for exact Cargo archive publication, durable preservation, changelog updates, Git tags/commits, GitHub hosting, and next-development validation. A project metadata hook keeps Action defaults synchronized while pinning user references to the published version. Native archives are independently validated before publication, retained outside the checkout, and attached unchanged afterward with tagged installer scripts. Dylint setup and native asset publication live in Rust `xtask` commands; Actions retain cache handling and thin task calls. See [Releasing](RELEASING.md) for authorization, registry setup, direct-push requirements, and partial-release recovery.

POSIX installation accepts `--version VERSION`, `--bin-dir PATH`, and `--print-target`; Windows accepts `-Version`, `-BinDir`, and `-PrintTarget`. Defaults: latest release and `~/.local/bin`. They do not modify shell profiles. Ordinary use requires Git; installation uses OS shell, HTTPS download, archive, and checksum facilities.

For a mirror or local archive test, set `ALREADY_TESTED_DOWNLOAD_BASE_URL` to an HTTPS directory or `file://` URL containing the archive and checksum. Other schemes are rejected; empty overrides use defaults. POSIX also accepts `ALREADY_TESTED_VERSION` and `ALREADY_TESTED_BIN_DIR`.

See the [CLI guide](docs/cli.md#installation) for version-pinned installation examples and the [documentation index](docs/README.md) for detailed user guides.

`ALREADY_TESTED_BINARY` selects an already-built verifier for Action integration tests; ordinary users leave it unset.

## Development and Artwork

Use the pinned stable Rust toolchain, committed Cargo.lock, `cargo test --locked --workspace --all-targets`, and `cargo xtask lint`. The `xtask` maintenance crate combines formatting, Clippy, structural document checks, and Dylint's pinned general-purpose and spelling suites. Dylint is the preferred framework for additional lint rules; specialized Markdown/YAML/shell checks remain where no library covers them. Separate Test, Coverage, Lint, and Package workflows follow `excalc-rs`, with distinct Dylint and formatting/Clippy jobs and parallel Coveralls reporting. Package checks exercise real installed archives. See [Contributing](CONTRIBUTING.md).

Preserve the original editable MIT-licensed [green SVG](assets/logo.svg) from already-tested-js: `#28a745`, transparent background, accessible title/description, system fonts, and outer margin. Keep it first in README at width 160. It is not a certification mark. No artwork changes or third-party fonts were introduced by the port.

The explainer video in the README is a GitHub attachment rendered from the editable source in [assets/video](assets/video): narration in `script.json`, one HTML scene per chapter, and screenshots from real runs. Its voice is ElevenLabs' Brian and its music bed is synthesized by `music/synth.py`. Rebuild it with `assets/video/build.sh`, which documents its requirements, then upload the new `video.mp4` and update the README link.

The [agent skill](skills/already-tested/SKILL.md) and its [plugin manifest](.claude-plugin/plugin.json) exist so agents and plugin marketplaces can discover already-tested. The skill only installs the CLI and defers to the release-matched guide; it never repeats claim instructions that could drift from the installed version. The manifest has no version, so the marketplace's pinned release tag identifies the plugin and releases need no extra synchronization.

Keep this document focused on current behavior and constraints, not implementation diaries.
