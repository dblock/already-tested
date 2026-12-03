# Skip Individual Steps

[Documentation](README.md) | [Skip All Remaining Jobs](skip-jobs.md)

Use step gates when each job or matrix environment has its own claim, or when you want required check names to remain unchanged. The job still starts a runner, but matching claims skip the expensive setup and test steps.

## Complete Workflow

Save this as `.github/workflows/test.yml`, replacing `./script/ci` with your project's complete test command:

```yaml
name: Test
on:
  push:
  pull_request:
    types: [opened, synchronize, reopened, edited]
permissions:
  contents: read
jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - name: Check Out Source
        uses: actions/checkout@v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - name: Check Local Claim
        uses: dblock/already-tested@v0.4.0
        id: tested
        with:
          check: test-linux
      - name: Set Up Runtime
        if: steps.tested.outputs.skip != 'true'
        run: ./script/setup
      - name: Install Dependencies
        if: steps.tested.outputs.skip != 'true'
        run: ./script/dependencies
      - name: Run Tests
        if: steps.tested.outputs.skip != 'true'
        run: ./script/ci
```

<img src="../assets/screenshots/skipped-steps.png" alt="Test on macos-latest job that succeeded in 8 seconds: Check Local CI Claim ran, then Set Up Rust, Cache Rust Dependencies, and Run Tests were skipped." width="720">

Replace or remove the setup/dependency commands as appropriate. Apply the condition to every replaceable step; an unconditioned step still runs even when a claim matches. Preserve steps with independent responsibilities, such as uploading artifacts from an actual test run, and ensure they do not assume skipped steps produced files.

The Action automatically selects, downloads, and verifies its native binary. The workflow runner does not need a compiler or a separate CLI installation. Pin a reviewed Action commit when you need immutable workflow dependencies.

## Generate the Matching Claim

Install the matching [CLI](cli.md#installation), then run `already-tested agent-instructions show` for the release-matched guidance. After running the same complete check locally on Linux with the matching CPU and toolchain, commit the tested source and generate the claim:

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --command './script/ci' \
  --environment '<actual OS, CPU, and toolchain versions>'
```

Paste the entire output into the PR description. See [project setup](agents.md#project-setup) for the minimal `AGENTS.md` instructions. A macOS run cannot justify a Linux claim.

## Matrix Jobs

Give each environment a distinct name. This complete workflow allows the agent to claim only the environments it actually tested:

```yaml
name: Test
on:
  push:
  pull_request:
    types: [opened, synchronize, reopened, edited]
permissions:
  contents: read
jobs:
  test:
    name: Test on ${{ matrix.entry.os }}
    runs-on: ${{ matrix.entry.os }}
    strategy:
      fail-fast: false
      matrix:
        entry:
          - { os: ubuntu-latest, check: test-linux }
          - { os: macos-latest, check: test-macos }
          - { os: windows-latest, check: test-windows }
    steps:
      - uses: actions/checkout@v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - uses: dblock/already-tested@v0.4.0
        id: tested
        with:
          check: ${{ matrix.entry.check }}
      - name: Run Tests
        if: steps.tested.outputs.skip != 'true'
        run: ./script/ci
```

Replace the test command with one supported on each runner. For example, after a complete macOS run, generate `--check test-macos`; Linux and Windows continue running without their own matching claims. Include runtime versions in the check IDs when you test more than one version on the same OS.

## Events and Checkout

Only `pull_request` events can skip work. Pushes always run CI, including on the default branch.

Keep GitHub's default PR merge checkout. The Action hashes the queued source commit from `GITHUB_SHA`, normally a synthetic merge of the PR branch and its target branch, rather than the PR head alone. `fetch-depth: 2` retains the merge and its parents; full history (`0`) also works. The `edited` trigger reruns the workflow when an agent adds or updates claims in the PR description, without pushing another commit.

If the merge brings in changes to covered files or the actual executing workflow, a claim made only against PR-head content cannot skip CI. Identical covered content can still match despite different commit IDs, and changes outside an explicitly filtered selection do not invalidate it unless the executing workflow changes. To claim changed merged content, incorporate the target-branch changes locally, run the complete checks, and generate a fresh claim.

Verification reads committed source at `GITHUB_SHA` and the workflow at `GITHUB_WORKFLOW_SHA`, not arbitrary working-tree files or checkout HEAD. Custom checkout and reusable-workflow setups must make both required commits available and ensure the gated tests use that same queued source. Do not use this gate to skip tests against a different custom checkout revision. Missing/invalid commit IDs or Git objects run normal CI without falling back to PR head.

## Inputs and Output

| Name | Meaning |
| --- | --- |
| `check` | Named check or glob; omitted or empty defaults to `*` |
| `files` | Newline-separated Git pathspecs; omit to cover all tracked files; match repeated CLI `--files` arguments |
| `require-signature` | `true` to skip only for Verified claims from PR authors with write access; defaults to `false`; see [Signed Claims](signed-claims.md) |
| `payload-ref` | Ref prefix of claim payloads in the PR head repository; defaults to `refs/already-tested` and must match `claim --payload-ref`; see [Claim Payloads](payloads.md) |
| `token` | Token for reading the PR author's public signing keys; defaults to `github.token` and needs no permissions |
| `version` | Binary release to download; defaults to the Action's version |
| `skip` output | The string `true` for a verified claim, otherwise `false` |
| `signature` output | `verified` or `unverified` for a signed matching claim, otherwise `none`; see [Signed Claims](signed-claims.md#labels) |
| `payload` output | Path to the file a matching payload claim transports, checked against its digest; otherwise empty; see [Claim Payloads](payloads.md) |

Compare the output string explicitly: `if: steps.tested.outputs.skip != 'true'`. Installation and verification failures request normal CI. A failure writing `GITHUB_OUTPUT` fails the Action instead of silently reporting a result.

## Job Summaries

The Action automatically appends an Already Tested report to the workflow run's Summary page, under the job that ran the gate. Open Checks on a pull request, follow the gate job to its workflow run, and select Summary. No additional workflow steps or permissions are needed.

A matching claim produces a report like this:

### Already Tested

**Matching local claim; gated work may be skipped.**

| Field | Value |
| --- | --- |
| Workflow | `.github/workflows/test.yml` |
| Gate | `test-linux` |
| Source commit | `<queued merge SHA>` |
| Matched claim | `test-*` |

Claims are trusted statements, not proof that tests ran.

The workflow links to the workflow file at the executing workflow commit and the source commit links to its commit page, using `GITHUB_SERVER_URL` and `GITHUB_REPOSITORY`; without a plausible repository the values are shown without links. A signed matching claim adds a Signature row, ✅ with the signer for Verified or ❌ with the reason for Unverified; unsigned claims have no such row. When `require-signature` rejects a matching claim, the report says **Run CI normally** and why.

<img src="../assets/screenshots/job-summary.png" alt="Already Tested job summary for a signed lint claim: linked workflow and source commit, matched claim, and a Signature row with a green check reading Signed by @dblock with GPG key 75BF031B7C94E183." width="628">

The report distinguishes the gate from the matching claim's scope, so a named gate covered by a glob or blanket claim is clear. It describes the gate's decision, not a confirmed list of skipped jobs or steps; your workflow's conditions still control that work.

<img src="../assets/screenshots/run-normally.png" alt="Already Tested job summary reading Run CI normally. No matching claim was found for this gate and committed content." width="570">

If no claim matches, the report says **Run CI normally**. Other reports explain that only pull-request events can skip CI, that verification failed, or that the verifier could not be installed. A missing match does not establish whether source, workflow, scope, or file selection changed, so the report does not guess.

<img src="../assets/screenshots/push-event.png" alt="Already Tested job summary on a push to master reading Run CI normally. Only pull-request events can skip CI." width="570">

Reports do not copy PR-description prose, declared commands, or declared environments. Dynamic values are escaped, and long values are shortened. Each gate appends its own report without replacing earlier summary content. If summary writing fails, the Action logs a warning without changing `skip` or failing the check. Outside GitHub Actions, an absent `GITHUB_STEP_SUMMARY` simply disables reports.
