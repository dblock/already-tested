# CLI Installation and Reference

[Documentation](README.md) | [Agent Instructions](agents.md)

The CLI generates claims after you run tests and verifies claims against committed files. It never runs the command you supply. It needs Git 2.29+, not Cargo, Rust, or Node/npm.

## Installation

Use the same version for the CLI and the workflow Action. To change the version, update both the download URL and the installer argument.

### macOS and Linux

```sh
curl -fsSL https://github.com/dblock/already-tested/releases/download/v0.5.0/install.sh | sh -s -- --version v0.5.0
export PATH="$HOME/.local/bin:$PATH"
already-tested --version
already-tested agent-instructions show
```

### Windows

Run in PowerShell:

```powershell
$installer = "$env:TEMP\already-tested-install.ps1"
Invoke-WebRequest https://github.com/dblock/already-tested/releases/download/v0.5.0/install.ps1 -OutFile $installer
& $installer -Version v0.5.0
$env:PATH = "$HOME\.local\bin;$env:PATH"
already-tested --version
already-tested agent-instructions show
```

The installer picks the Linux, macOS, or Windows build for x86_64 or ARM64, and verifies the archive checksum and executable version before replacing an install. The checksum detects corruption, not an untrusted release publisher. The `PATH` changes above last for the current shell; add the directory to your shell profile to keep it.

### Custom Installation Directory

```sh
curl -fsSL https://github.com/dblock/already-tested/releases/download/v0.5.0/install.sh |
  sh -s -- --version v0.5.0 --bin-dir "$HOME/tools/already-tested"
export PATH="$HOME/tools/already-tested:$PATH"
already-tested agent-instructions show
```

On Windows, pass `-BinDir "$HOME\tools\already-tested"` to the downloaded installer. The default directory is `~/.local/bin`. To see which native target would be installed, pass `--print-target`, or `-PrintTarget` on Windows.

For mirrors or archive tests, set `ALREADY_TESTED_DOWNLOAD_BASE_URL` to an HTTPS directory or `file://` URL containing the archive and checksum. Other schemes are rejected, and an empty value uses the default release URL. The POSIX installer also reads `ALREADY_TESTED_VERSION` and `ALREADY_TESTED_BIN_DIR`. See [binary distribution](../DESIGN.md#binary-distribution) for platform targets.

## Agent Instructions

```sh
already-tested agent-instructions show
already-tested agent-instructions update
already-tested agent-instructions update --path docs/local-ci.md
already-tested agent-instructions update --force
```

`show` prints the guide bundled with the installed CLI, offline and without Git or a repository. Read it before creating claims.

`update` writes that guide into the project and adds a reference to it in `.github/copilot-instructions.md`, or in `AGENTS.md` when there is none. `--path` changes where the guide goes, and `--force` replaces a locally edited guide. See [adoption and upgrades](agents.md#adopt-in-a-project).

## CI Selection

`claim`, `verify`, and `ci` accept `--ci auto` (the default), `--ci github-actions`, or `--ci azure-pipelines`. `auto` always selects GitHub Actions, in CI and locally; it doesn't look at environment variables, remotes, workflow filenames, or repository contents. Select Azure Pipelines explicitly:

```sh
already-tested claim --ci github-actions --workflow .github/workflows/test.yml --check test-linux
already-tested claim --ci azure-pipelines --workflow azure-pipelines.yml --check test-linux
```

The CI system controls workflow validation and which adapter runs, not the v1 claim or hash format. GitHub Actions workflows must be directly under `.github/workflows/`; Azure Pipelines accepts any repository-relative YAML path.

### Rust API

The Rust library selects the CI system with `Options.ci`, which defaults to `Ci::Auto`:

```rust
use already_tested::{Ci, Options, create_claim};

let mut options = Options::new(".", ".github/workflows/test.yml", "test-linux");
options.ci = Ci::GitHubActions;
let claim = create_claim(&options)?;
```

`Ci::Auto.resolve()` resolves to `Ci::GitHubActions`. The claim and verification functions never fetch data or run tests.

## Create a Claim

Run your actual complete checks, commit the tested files, then generate a claim:

```sh
./script/ci
git add src tests .github/workflows/test.yml
git commit -m "Update tested source"
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --command './script/ci' \
  --environment '<actual OS, CPU, and toolchain versions>'
```

Adapt the paths to your inputs, and the command and environment to your actual run. The tracked working tree must be clean. The claim hashes the source and workflow committed at HEAD; untracked and ignored files are excluded.

<img src="../assets/screenshots/claim.png" alt="An expanded claim in a pull-request description, listing Ran, Environment, Workflow, Check, Commit, Signature, and Content SHA-256." width="600">

Copy the entire expandable output into the PR description, not into a comment or a file. Keep its hidden canonical comment unchanged; see the [claim protocol](../DESIGN.md#cli-and-claim-format) for its format. The displayed command and environment are not hashed or compared. Record the versions you actually used, even when a [project-approved difference](agents.md#environment-matching) lets them differ from CI.

## Options

```text
already-tested claim --workflow <path> [--ci <system>] [--check <name-or-glob>] [options]
```

| Option | Meaning |
| --- | --- |
| `--ci <system>` | `auto` (default), `github-actions`, or `azure-pipelines`; `auto` selects GitHub Actions |
| `--workflow <path>` | Required tracked `.yml`/`.yaml` file; GitHub Actions requires `.github/workflows/`, while Azure accepts repository-relative paths |
| `--check <name-or-glob>` | Named check or glob; defaults to `*` when omitted |
| `--files <pattern>` | Repeat to select tracked files; omitted means all tracked files |
| `--summary <text>` | Expandable label; default `<check> - passed`, or `All workflow checks - passed` for `*` |
| `--command <text>` | Command already validated; recorded, never executed |
| `--environment <text>` | Environment actually validated; recorded, not compared or inferred |
| `--payload <path>` | Push a file of at most 1 MiB as a Git blob to `refs/already-tested/<sha256>` on the push remote and record its digest; such a claim does not skip; see [Claim Payloads](payloads.md) |
| `--payload-ref <prefix>` | With `--payload`, push to `<prefix>/<sha256>` instead; it must start with `refs/`, cannot be under `refs/heads/` or `refs/tags/`, and may contain only letters, digits, `.`, `_`, `-`, and `/`; the workflow's `payload-ref` input must match |
| `--raw` | Canonical comment only, followed by its signature when signed; incompatible with summary, command, and environment metadata |
| `--sign`, `--no-sign` | Sign or do not sign, overriding `already-tested.sign` and `commit.gpgsign`; see [Signed Claims](signed-claims.md) |
| `--help` | Usage; no repository needed |
| `--version` | Package version; must be used alone; no repository needed |

Quote globs to prevent shell expansion. `--check ''` is invalid; only omitting it defaults to `*`. The Action, unlike the CLI, treats an empty `check` as `*`.

Metadata must be nonempty, single-line, and free of NUL characters. Summary HTML is escaped, and backticks are safe in inline code. On success the command exits zero. Invalid options or repository state exit one with an error on stderr and no claim.

## Prune Payloads

`already-tested prune [--remote <name>] [--payload-ref <prefix>] [--repository <owner/name>] [--dry-run]` deletes payload refs that no claim in an open PR carries. It needs the GitHub CLI. See [Prune Payloads](payloads.md#prune-payloads).

## Custom Summary and Raw Output

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --summary 'Linux tests - passed' \
  --command './script/ci' \
  --environment '<actual Linux, CPU, and toolchain versions>'

already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --raw
```

The first command sets a custom disclosure label; the second prints only the hidden canonical comment. Prefer the normal disclosure, so reviewers can see what the agent says it ran.

## Verify a Claim

Verify a claim or an entire PR description before publishing it. The command reads UTF-8 text from standard input, or from `--body-file`:

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check 'test-*' > claim.md

already-tested verify \
  --workflow .github/workflows/test.yml \
  --check test-linux < claim.md

already-tested verify \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --body-file claim.md \
  --json
```

Generate the `test-*` claim only after running every covered test environment. Don't commit `claim.md`. The verifier accepts a full disclosure or a raw canonical comment, alone or inside other description text.

`--workflow`, `--check`, and repeated `--files` mean the same as in the gate, and an omitted `--check` defaults to `*`. `--body-file` is relative to the current directory; workflow and file paths are repository-relative. `verify` does not accept `--summary`, `--command`, `--environment`, `--raw`, `--sign`, or `--no-sign`.

The verifier checks the source and workflow committed at HEAD, ignoring changes in the working tree or index. It never changes files or the index, runs tests, fetches Git objects, or reads or edits a PR on GitHub. A local match doesn't cover uncommitted changes, and doesn't guarantee a match against GitHub's [queued merge or executing workflow](github-actions.md#events-and-checkout).

### Exit Codes

| Code | Meaning | Agent Response |
| --- | --- | --- |
| `0` | A canonical claim covers the entire gate with matching committed content and selection | The claim matches the local preview |
| `1` | No matching claim | Check the gate and selection; retest and regenerate stale claims |
| `2` | Invalid arguments, unreadable input, invalid repository/policy, or verification error | Fix the error; never treat it as a match |

These exit codes apply only to `verify`. It validates the workflow, scope, file selection, and repository even when the input has no claim. Input must be valid UTF-8 of at most 1 MiB.

### JSON Reports

`--json` writes one JSON object to stdout for a match, no match, or error, with no other output mixed in. Verdicts include the requested workflow and check, and the matched scope:

```json
{"skip":true,"reason":"matched","message":"A canonical claim covers this gate and committed content.","workflow":".github/workflows/test.yml","check":"test-linux","matched_check":"test-*"}
```

| Reason | Meaning |
| --- | --- |
| `matched` | Verification succeeded; `matched_check` identifies the canonical claim's scope |
| `matched_payload` | A claim with a payload matched; `skip` is false, `payload` is its digest, and the exit code is `0` |
| `missing_claim` | No supported claim marker was found in the supplied text |
| `no_matching_claim` | No canonical claim covers the gate with matching committed files, file selection, and workflow |
| `error` | Input or verification failed; `message` contains the error |

For no match or an error, `skip` is false and `matched_check` is null. `payload` is null unless a payload claim matched; `verify` never downloads it. Errors may lack workflow and check fields, because argument parsing may have failed. Without `--json`, verdicts go to stdout and errors to stderr.

Claims contain one combined digest, not a list of files, so a non-match can't say which file changed, or whether the content or the file selection differs.

## CI Adapters

`already-tested ci` publishes a skip decision through the selected CI system. It accepts `--ci`, `--workflow`, `--check`, repeated `--files`, and `--body-file`, but not claim display options or `--json`.

On GitHub Actions, the event supplies the source, description, and executing workflow, and omitted check and file options come from the Action inputs. An explicit `--workflow` must be the executing workflow. `already-tested action` remains as a fixed GitHub Actions entry point for existing binary releases and wrappers.

For Azure Pipelines, `already-tested ci --ci azure-pipelines --workflow azure-pipelines.yml --check test-linux` reads the description from `stdin` or `--body-file` and emits the Azure `skip` output variable. See the [Azure Pipelines guide](azure-pipelines.md) for the step template and its limits.
