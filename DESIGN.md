# Design

## Trust and Interfaces

Claims in a PR description are trusted statements that let CI skip work it would repeat against the same committed source and workflow. They are not execution evidence or a security boundary: anyone who can edit the description can write an unsigned claim. [Signed claims](#signed-claims) tie a claim to the PR author's GitHub signing keys, which only attributes the statement.

The stable interfaces are `already-tested claim`, `already-tested verify`, and `already-tested ci`, the v1 claim/hash protocol, the signature comment, and the Action's inputs and string outputs: `skip` (`true` or `false`), `signature` (`verified`, `unverified`, or `none`), and `payload` (a file path, or empty). Project languages and toolchains are independent of this implementation. The JavaScript predecessor is [already-tested-js](https://github.com/dblock/already-tested-js).

Rust implements the shared library, CLI, and CI adapters. `already-tested ci` is the neutral CI entry point; `already-tested action` remains a fixed GitHub Actions entry point for compatibility, including for wrappers that select older binary releases. Git 2.29+ is the only external command needed for unsigned claims. Signing also runs the configured `gpg` or `ssh-keygen`, and the Action uses `curl` to read signing keys and payloads. The executable needs no Node/npm, Rust runtime, separate service, or test-runner adapter, and never runs tests.

`Options.ci` and CLI `--ci` select `auto`, `github-actions`, or `azure-pipelines`. The Rust `Ci` type defaults to `Auto`, which resolves to GitHub Actions; Azure Pipelines is always selected explicitly, and the system is never inferred from the environment, remotes, workflow filenames, or repository contents. The selection controls workflow validation and adapter routing, not canonical claim bytes or hash framing.

## CLI and Claim Format

```sh
already-tested claim --workflow .github/workflows/test.yml --check unit
```

Paths are repository-relative, even from a subdirectory. Workflows must be tracked `.yml`/`.yaml` files; GitHub Actions requires files directly under `.github/workflows/`, while Azure Pipelines accepts repository-relative YAML paths without traversal. Named check IDs are 1-128 ASCII letters, numbers, periods, underscores, colons, slashes, or hyphens, starting with a letter or number. Checks may also be case-sensitive globs in [globset syntax](https://docs.rs/globset/latest/globset/#syntax): `*`, `?`, character classes, ranges, negation, and brace alternatives. Backslash escaping is enabled on every platform, and ordinary wildcards match `/` too. Patterns are 1-128 ASCII characters without whitespace or control characters, and must match at least one valid named ID. Omitting `--check` defaults to `*`: a statement that all work covered by the workflow's gate ran.

See the [CLI options](docs/cli.md#options). Running without arguments prints usage.

Default output is one `details` section with a final newline and no progress logs. Its tight bullets hold the supplied command and environment, workflow, check, commit, and visible content SHA-256; the canonical comment is hidden inline on the hash bullet. Sections concatenate without outer bullets or blank separators; GitHub controls the margins.

Display metadata must be nonempty, single-line, and NUL-free. Summary HTML is escaped, and inline code fences safely contain backticks. Metadata is trusted prose, not a hash input. Errors exit one on stderr without a claim; success exits zero. Help and version need no repository.

The canonical representation is byte-compatible with JavaScript v1:

```text
<!-- already-tested:v1 {"workflow":".github/workflows/test.yml","check":"unit","hash":"sha256:0000000000000000000000000000000000000000000000000000000000000000"} -->
```

Verification searches the description for the exact expected canonical string. A candidate with a different check scope must cover the gate's entire scope, and its hash is recomputed with the claim's own pattern. Alternate JSON formatting, unknown versions, malformed claims, and changed hashes never match. Named-check v1 bytes and the hash algorithm are unchanged from JavaScript.

`already-tested verify` reads a claim or description of at most 1 MiB of UTF-8 from standard input or `--body-file`, and checks the source and workflow committed at HEAD. It ignores working-tree and index changes and never fetches or edits PRs. Exit codes are `0` for a match, `1` for no match, and `2` for an input or verification error. Optional JSON reports, including errors, go to stdout without human diagnostics mixed in. They include `skip`, a reason and message, the matched scope, and any payload digest; verdicts also name the requested workflow and check. See [local verification](docs/cli.md#verify-a-claim).

The shared `verify_committed_claim` entry point validates the repository and policy even when no supported claim is supplied, while `verify_claim` and `verify_claim_details` keep a missing-claim fast path for CI. All share the same canonical matching, committed snapshots, and resource limits. A non-match does not identify changed files or distinguish changed content from a changed selection policy.

## File Selection and Hashing

Omitting filters selects all tracked files. Otherwise both sides use the same Git pathspecs: repeated CLI `--files` and newline-separated Action and Azure template `files`. Patterns are trimmed of ECMAScript whitespace, stripped of duplicates, and sorted by UTF-16 code units, as in JavaScript. Equivalent-looking policies remain distinct. Attribute-based pathspecs and selections matching no tracked files are errors.

```sh
already-tested claim --workflow .github/workflows/test.yml --check unit \
  --files 'src/**' --files 'test/**'
```

The executing workflow is always included. The hash covers JSON `["already-tested",1,workflow,check,patterns]` plus LF, then, for each file in UTF-16 path order, JSON `[path,mode,byteLength]`, LF, and exactly that many raw blob bytes. It uses SHA-256 and JavaScript-compatible compact JSON escaping. Commit IDs are not hash inputs, so identical inputs across commits or Git object formats can reuse claims.

The CLI rejects any staged or unstaged tracked change, regardless of filters, and hashes HEAD. Ignored and untracked files are excluded, so all intended inputs must be committed. The Action hashes the queued source commit from `GITHUB_SHA`, normally GitHub's synthetic PR merge, with the executing workflow from `GITHUB_WORKFLOW_SHA`. Base-branch changes to selected files or the executing workflow invalidate old claims; different commit IDs alone do not.

Temporary Git indexes evaluate pathspecs without changing the caller's index. Only committed blobs are read, replacement objects are disabled, claim text and working-tree filters are never executed, and nothing is fetched automatically. Each Git command's output is capped at 64 MiB. Regular, executable, and binary files work; selected symlinks, submodules, and invalid UTF-8 paths are errors.

Each verification loads one committed snapshot and reuses its entries and blob bytes across candidate scopes, hashing each candidate with its own check identity. Snapshots are never cached across calls, and the executing workflow revision always supplies the workflow bytes, regardless of source filters.

## GitHub Action

The composite Action runs a platform-selected native binary, so workflows need no separate CLI installation. See [inputs and outputs](docs/github-actions.md#inputs-and-output).

An omitted, empty, or `'*'` `check` requires coverage of all valid check IDs. A claim must cover the gate's entire scope: a `test-*` claim covers a `test-linux` or `test-l*` gate, but a `test-linux` claim does not cover `test-*`, and `test-*` does not cover `*`. Overlap is not enough, and separate partial claims are never combined.

Scope containment uses bounded deterministic automata over valid named IDs, not glob text matched against other glob text or an inventory of claims in the PR. Compilation is limited to 1 MiB each for the DFA and the determinization workspace, and comparisons visit at most 16,384 state pairs over IDs of up to 128 characters. Verification considers at most 32 distinct relevant scopes, including the gate. Invalid or empty scopes and exceeded limits run CI normally.

For all-or-nothing job skipping, a prerequisite job exposes `skip`, and each covered job uses `needs` and `if` with a status expression such as `!cancelled()` and a check of the prerequisite's result, so a failed verifier runs CI instead of silently skipping dependent jobs. This avoids allocating dependent runners, but adds a prerequisite runner and scheduling delay when CI must run. See [Skip All Remaining Jobs](docs/skip-jobs.md).

Only `pull_request` events can skip CI, on `opened`, `synchronize`, `reopened`, and `edited`. A depth-2 checkout keeps the queued source and executing workflow commits; custom and reusable workflows must make those commits available and test that same source. Checkout HEAD cannot override verification, and missing or invalid source IDs run CI without falling back to the PR head.

Missing, stale, or malformed claims, missing objects, unsupported inputs, installation or download failures, and other verification errors run CI normally. Failure to write `GITHUB_OUTPUT` fails the Action rather than pretending to deliver a decision. Matching claims skip conditioned steps or dependent jobs, never the enclosing workflow.

`verify_claim_details` returns the matching claim's scope; `verify_claim` keeps the Boolean interface. After writing its decision to `GITHUB_OUTPUT`, the Action appends an escaped, bounded report to `GITHUB_STEP_SUMMARY`. It shows the gate, matched scope, workflow, and source commit when verification completes, or why CI runs normally. Reports never treat display metadata as evidence or infer which downstream jobs skipped. Summary failures only warn, and installer failures also produce a report without weakening the fallback. See [job summaries](docs/github-actions.md#job-summaries).

## Payloads

A claim may carry `"payload":"sha256:<hex>"`, the digest of an opaque file of at most 1 MiB, such as tests to skip. The field follows `hash`, so claims without it keep their v1 bytes, and the signature covers it. Verifiers that predate payloads never match such a claim, because matching is exact, so they run CI normally. A payload claim never skips: the Action returns the file's path in its `payload` output, and the workflow decides what it means. A full claim for the gate wins over a payload claim.

The CLI writes the file as a blob and pushes it to `<prefix>/<hex>` on the branch's push remote with the user's Git credentials. The prefix defaults to `refs/already-tested`. `--payload-ref` and the Action's `payload-ref` input change it, so the CLI and workflow agree on it and the claim never records it. A prefix must start with `refs/` and stay out of `refs/heads/` and `refs/tags/`, where a blob would look like a broken branch or tag. It is limited to URL-safe ref characters because the Action puts it in an API path. GitHub allows refs to point directly at blobs; they are not branches.

The Action reads that ref from `pull_request.head.repo` through the REST API, because a fork's objects are not readable through the base repository, then fetches the raw blob, checks its size and digest, and writes it to `RUNNER_TEMP`. It fetches only for an accepted claim, after `require-signature`. The PR description never contains the file, and GitHub's undocumented attachment uploads are not used.

Rules for future sources:

1. The digest is the payload's identity. Its `sha256:` prefix leaves room for other algorithms, and an unknown or malformed digest never matches.
2. The workflow, not the claim, decides where payloads may come from. Today the only source is the head repository ref; a later Action input, such as `payload-sources`, could allow more.
3. A claim that must name a location adds a new optional field, such as `payload-location`. `payload` never changes meaning.
4. Anything a verifier does not recognize, or cannot fetch and check, runs CI normally.

`already-tested prune` deletes payload refs nobody needs. Only someone who can push to the head repository can delete its refs, and the base repository's Action token cannot write to a fork, so pruning is a CLI command that uses the contributor's Git credentials. It lists `<prefix>/*` on the push remote with `git ls-remote` and reads every open PR description in the base repository with `gh api --paginate`. It keeps a ref when a claim in any open PR carries its digest, whoever opened the PR, because the digest is the payload's identity, and deletes the rest with one `git push --delete` per 100 refs. If `gh` or the listing fails, it deletes nothing, because an incomplete keep set would delete live payloads. Deleting too much is safe by rule 4: a missing payload only runs CI normally. The repository defaults to the `upstream` remote's GitHub repository, else the pruned remote's.

## Signed Claims

A signature is a separate hidden comment, `<!-- already-tested:signature {"format","signature"} -->`, immediately after the claim it signs. It is a detached OpenPGP or SSH signature (namespace `already-tested`) over the exact canonical claim bytes, so v1 claim bytes, hashing, and older verifiers are unchanged, and prose edits do not invalidate it. Verifiers consider at most eight distinct signatures per claim.

The CLI signs with Git's commit-signing configuration (`gpg.format`, `user.signingkey`, and signing programs). `--sign`/`--no-sign` take precedence over `already-tested.sign`, then `commit.gpgsign`; otherwise claims are unsigned. Signing failures fail the command without output. `x509` is unsupported.

The Action binds a signature to the `pull_request.user` account by fetching its GPG keys and SSH signing keys, not authentication keys, from the REST API (`GITHUB_API_URL`, up to ten pages of 100). The token is passed to `curl` on standard input, never on the command line. Signing must use the author's own keys, agents, and devices, so it runs the configured program as Git does. Verification is in-process and needs neither program on the runner. [rPGP](https://github.com/rpgp/rpgp) (`pgp`) parses GitHub's `raw_key` and accepts the primary key or a subkey with a valid binding when GitHub marks it signing-capable, and RustCrypto's `ssh-key` checks SSH signatures. Both are permissively licensed pure Rust, unlike Sequoia's LGPL and default C backend. Keys GitHub reports as revoked or expired are ignored. Keys are fetched once per run, and only when a matching claim is signed. The repository is not part of the signed bytes: claims already depend on source and workflow hashes, and the signer's identity is what the signature adds.

Signed matching claims add a Verified or Unverified row to the job summary; lookup failures are Unverified, never errors. Without `require-signature`, labels never change the decision. With it, verification continues past unverified matches to any Verified one, and skipping also requires `author_association` OWNER, MEMBER, or COLLABORATOR. Invalid `require-signature` values run CI normally.

Hashes do not prove execution, environment equivalence, external state, dependencies outside selected files, or compatibility with a newer base. Keep independent integration and platform checks and branch protection.

## Azure Pipelines

`ci --ci azure-pipelines` reads the PR description from `stdin` or `--body-file`, with the same limits as `verify`, and prints the Azure `skip` output variable. It can only skip for `BUILD_REASON=PullRequest` on Azure Repos (`BUILD_REPOSITORY_PROVIDER=TfsGit`). It verifies the queued merge commit in `BUILD_SOURCEVERSION`, which must be available locally, for both source and pipeline bytes; it never uses the PR head or checkout, and never fetches. Payload claims, `INPUT_REQUIRE_SIGNATURE=true`, and any error print `skip=false` and exit successfully; invalid arguments exit nonzero. Because the agent hides logging commands, it prints a readable `already-tested:` decision line first, escaped so it can't become a logging command.

The step template `templates/azure-pipelines.yml` holds the gate inline, because Azure doesn't run scripts from template repositories. The pipeline installs the binary in an earlier step and passes its path. The gate sets `skip=false` first, reads the PR description through the REST API with `System.AccessToken`, and writes it to the binary's `stdin`, so any failure leaves CI running normally. It passes the check and files to the binary as `INPUT_CHECK` and `INPUT_FILES`, which `ci` reads for every CI system, rather than as arguments, which PowerShell on Linux and macOS would expand as globs. It sets them inside the script, because Azure's task library deletes `INPUT_*` step variables before the script runs. See the [Azure guide](docs/azure-pipelines.md) for setup and limits.

## Binary Distribution

`already-tested agent-instructions show` prints version-matched guidance embedded from `assets/agent-instructions.md`, without repository or network access. The source crate includes the template; native archives contain the rendered document next to the executable and license, and releases publish it standalone with a checksum, rendered from the tagged template. Upgrading a binary never edits downstream policy.

`already-tested agent-instructions update` is an explicit offline operation that writes the managed guide and a marked reference in the project's entry point, leaving handwritten content alone; see [adoption](docs/agents.md#adopt-in-a-project). A checksum of the guide's body identifies unedited guides from older releases offline. It detects edits; it is not a security boundary.

| Platform | Target |
| --- | --- |
| Linux x86_64 | `x86_64-unknown-linux-musl` |
| Linux ARM64 | `aarch64-unknown-linux-musl` |
| macOS Intel | `x86_64-apple-darwin` |
| macOS Apple Silicon | `aarch64-apple-darwin` |
| Windows x86_64 | `x86_64-pc-windows-msvc` |
| Windows ARM64 | `aarch64-pc-windows-msvc` |

Linux links musl statically; Windows links the MSVC runtime statically; macOS uses the OS system libraries. There is no universal binary. Installers detect the OS and CPU, including Apple Silicon under Rosetta and the native Windows architecture, then select `already-tested-<target>.tar.gz`.

Each archive contains the executable and MIT license, with an adjacent `.sha256` file. Installers verify the SHA-256 and executable version before replacing an install; this detects corruption, not an untrusted release publisher. Each GitHub Release also includes `install.sh` and `install.ps1`, so versioned URLs and version arguments pin both installer and binary. Installers default to the latest release and `~/.local/bin`, and never modify shell profiles. They need only the OS shell and its HTTPS download, archive, and checksum tools. See [installation](docs/cli.md#installation) for options and mirrors.

Release orchestration uses rust-crate-release for exact Cargo archive publication, durable preservation, changelog updates, Git tags and commits, GitHub hosting, and next-development validation. A project metadata hook keeps Action defaults on the development version while pinning user references to the published version. Native archives are validated before publication, kept outside the checkout, and attached unchanged afterward with the tagged installer scripts. Dylint setup and native asset publication are Rust `xtask` commands; workflows keep only cache handling and thin task calls. See [Releasing](RELEASING.md).

`ALREADY_TESTED_BINARY` selects an already-built verifier for Action integration tests; ordinary users leave it unset.

## Development and Artwork

See [Contributing](CONTRIBUTING.md) for the toolchain, validation commands, lint framework, and CI workflows.

Preserve the original editable MIT-licensed [green SVG](assets/logo.svg) from already-tested-js: `#28a745`, transparent background, accessible title and description, system fonts, and outer margin. Keep it first in README at width 160. It is not a certification mark.

The explainer video in the README is a GitHub attachment rendered from the editable source in [assets/video](assets/video): narration in `script.json`, one HTML scene per chapter, and screenshots from real runs. Its voice is ElevenLabs' Brian and its music bed is synthesized by `music/synth.py`. Rebuild it with `assets/video/build.sh`, which documents its requirements, then upload the new `video.mp4` and update the README link.

The [agent skill](skills/already-tested/SKILL.md) and its [plugin manifest](.claude-plugin/plugin.json) let agents and plugin marketplaces discover already-tested. The skill only installs the CLI and defers to the release-matched guide, so it never repeats claim instructions that could drift from the installed version. The manifest has no version: the marketplace's pinned release tag identifies the plugin, so releases need no extra synchronization.

Keep this document focused on current behavior and constraints, not implementation diaries.
