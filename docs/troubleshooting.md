# Troubleshooting

[Documentation](README.md) | [Design and Trust Model](../DESIGN.md#trust-and-interfaces)

Running CI normally is the fallback, not an error: a claim skips work only when verification succeeds.

Start with the gate's [job summary](github-actions.md#job-summaries) on the workflow run's Summary page. It shows the matched scope, or why CI ran normally.

To check locally, save the claim or PR description and run [verify](cli.md#verify-a-claim) with the workflow's gate and file selection. Its JSON report tells a missing claim, a non-matching claim, and an error apart. It checks the local HEAD commit, not uncommitted changes, GitHub's queued merge, or a different workflow revision.

## CI Ran Despite a Claim

The gate job's summary says why it ran CI. Without a matching claim, it reads:

<img src="../assets/screenshots/run-normally.png" alt="Already Tested job summary reading Run CI normally. No matching claim was found for this gate and committed content." width="570">

Check these in order:

1. The event is `pull_request`, not `push`. Pushes intentionally run CI, including default-branch pushes.
2. The full claim is in the PR description, with its hidden canonical comment intact. PR comments are not read.
3. The workflow includes the `edited` activity type, so changing the description triggers another run.
4. The workflow path and check identity match. For globs, the claim must cover the gate's entire scope, not merely overlap.
5. The CLI and Action use matching versions.
6. File filters match on both sides. A default all-files claim does not satisfy a filtered gate.
7. The tested files and executing workflow are unchanged. Changes brought in from the base branch can require a new claim.
8. The queued source (`GITHUB_SHA`, normally the PR merge) and executing workflow (`GITHUB_WORKFLOW_SHA`) commits exist in the runner's checkout. Keep the default PR merge checkout with `fetch-depth: 2`; full history also works. Checking out the PR head does not change the source the verifier uses.
9. Installation and Git operations succeeded. Missing objects, unsupported platforms, invalid inputs, and verification resource limits run CI normally.

If the Action's `skip` output is `true` and work still ran, check your step and job conditions. A claim cannot skip a step without the condition, or a job outside a prerequisite gate.

## Cannot Generate a Claim

Commit all tracked changes first, including staged changes and changes to files outside the selection. Ignored and untracked files are never included, so commit the test inputs you mean to claim.

Use a tracked `.yml` or `.yaml` workflow directly under `.github/workflows/`. Paths are relative to the repository root, not the current directory. File filters must select tracked files and cannot use attribute-based pathspecs. Selected symlinks, submodules, invalid UTF-8 paths, and Git output above 64 MiB are rejected.

Keep command and environment metadata on one line, quote shell patterns, and don't combine `--raw` with display metadata. `already-tested --help` and `already-tested --version` work without a repository.

## Different Local and CI Environments

A match never compares environments, so a slightly different macOS version is not automatically equivalent. Follow the project's [environment policy](agents.md#environment-matching), and always disclose the actual local versions. If the policy or required versions are unclear, omit the claim and let CI run; don't broaden the claim or relabel the local environment.

## Failed or Skipped Prerequisite

Use the full job condition from [Skip All Remaining Jobs](skip-jobs.md#complete-workflow), including `!cancelled()` and the verifier result check. A plain `if: needs.verify.outputs.skip != 'true'` keeps GitHub's success-only dependency behavior, so a failed prerequisite skips the work.

Keep existing dependencies and success requirements when adding the gate. Jobs that need build artifacts or external services may need to stay independent even when local unit tests passed.

## Operational Limits

Installation and verification errors run CI normally. Failure to write `GITHUB_OUTPUT` fails the Action instead, because it cannot deliver its decision.

Scope compilation is limited to 1 MiB each for the DFA and the determinization workspace, and comparisons visit at most 16,384 state pairs over check names of up to 128 characters. Verification considers at most 32 distinct scopes, including the gate. If you reach these limits, simplify the pattern or remove obsolete claims.

## What Claims Do Not Prove

Anyone who can edit a PR description can forge a claim; [signing](signed-claims.md) only shows who made it. Hashes bind committed files, check name, file selection, and the executing workflow. They do not prove that tests ran, that environments are equivalent, or anything about external state or files outside the selection. Keep CI on the default branch, and keep independent checks for work that wasn't reproduced locally.
