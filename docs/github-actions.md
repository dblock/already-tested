# Skip Individual Steps

[Documentation](README.md) | [Skip All Remaining Jobs](skip-jobs.md)

Use step gates when each job or matrix environment has its own claim, or to keep required check names unchanged. The job still starts a runner, but a matching claim skips the expensive setup and test steps.

## Complete Workflow

Save this as `.github/workflows/test.yml` and replace `./script/ci` with your complete test command:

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

Replace or remove the setup and dependency commands as needed. Add the condition to every step you want to skip: a step without it runs even when a claim matches. Keep steps that do independent work, such as uploading artifacts from a real test run, and make sure they don't expect files from skipped steps.

The Action selects, downloads, and verifies its own native binary, so the runner needs no compiler or CLI installation. Pin a reviewed Action commit if you need immutable workflow dependencies.

## Generate the Matching Claim

Run the same complete check locally on Linux with the matching CPU and toolchain, commit the tested source, and generate the claim with the [CLI](cli.md#installation):

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --command './script/ci' \
  --environment '<actual OS, CPU, and toolchain versions>'
```

Paste the entire output into the PR description. A macOS run cannot justify a Linux claim. Agents learn these steps from `already-tested agent-instructions show`; see [project setup](agents.md#project-setup).

## Matrix Jobs

Give each environment a distinct check name, so the agent can claim only the environments it actually tested:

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

Use a test command that works on each runner. For example, after a complete macOS run, generate `--check test-macos`; Linux and Windows still run without their own claims. When you test more than one runtime version on the same OS, include the version in the check names.

## Events and Checkout

Only `pull_request` events can skip work. Pushes always run CI, including on the default branch. The `edited` trigger reruns the workflow when an agent adds or updates claims in the PR description, without another push.

Keep GitHub's default PR merge checkout. The Action hashes the queued source commit from `GITHUB_SHA`, which is normally a synthetic merge of the PR branch into its target branch, not the PR head. `fetch-depth: 2` keeps the merge and its parents; full history (`0`) also works.

If the merge changes covered files or the executing workflow, a claim made against the PR head cannot skip CI. Identical covered content still matches even when commit IDs differ. With a file filter, changes outside the selection don't invalidate the claim unless the executing workflow changes. To claim the merged content, merge the target branch locally, run the complete checks, and generate a new claim.

Verification reads committed source at `GITHUB_SHA` and the workflow at `GITHUB_WORKFLOW_SHA`, not working-tree files or the checked-out HEAD. Custom checkouts and reusable workflows must make both commits available and test that same source. Don't use the gate to skip tests of a different revision. Missing or invalid commit IDs or Git objects run CI normally; the Action never falls back to the PR head.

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

Compare the output string explicitly: `if: steps.tested.outputs.skip != 'true'`. Installation and verification failures run CI normally. A failure writing `GITHUB_OUTPUT` fails the Action, so it never reports a result it could not deliver.

## Job Summaries

The Action adds an Already Tested report to the workflow run's Summary page, under the job that ran the gate. To find it, open Checks on the pull request, follow the gate job to its run, and select Summary. It needs no extra steps or permissions.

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

The workflow links to the workflow file at the executing commit, and the source commit links to its commit page, built from `GITHUB_SERVER_URL` and `GITHUB_REPOSITORY`. Without a plausible repository, the values are not linked. A signed matching claim adds a Signature row: ✅ with the signer for Verified, or ❌ with the reason for Unverified. Unsigned claims have no such row. When `require-signature` rejects a matching claim, the report says **Run CI normally** and why.

<img src="../assets/screenshots/job-summary.png" alt="Already Tested job summary for a signed lint claim: linked workflow and source commit, matched claim, and a Signature row with a green check reading Signed by @dblock with GPG key 75BF031B7C94E183." width="628">

The report shows the gate and the matching claim's scope separately, so you can see when a glob or blanket claim covers a named gate. It reports the gate's decision, not which jobs or steps were skipped; your workflow's conditions control that.

<img src="../assets/screenshots/run-normally.png" alt="Already Tested job summary reading Run CI normally. No matching claim was found for this gate and committed content." width="570">

If no claim matches, the report says **Run CI normally**. Other reports say that only pull-request events can skip CI, that verification failed, or that the verifier could not be installed. A failed match can't tell whether the source, workflow, scope, or file selection changed, so the report doesn't guess.

<img src="../assets/screenshots/push-event.png" alt="Already Tested job summary on a push to master reading Run CI normally. Only pull-request events can skip CI." width="570">

Reports never copy PR-description text, declared commands, or declared environments. Dynamic values are escaped and long values shortened. Each gate appends its own report. If writing the summary fails, the Action logs a warning without changing `skip` or failing the check. Without `GITHUB_STEP_SUMMARY`, such as outside GitHub Actions, there is no report.
