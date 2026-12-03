# Skip All Remaining Jobs

[Documentation](README.md) | [Skip Individual Steps](github-actions.md)

A small prerequisite job verifies one blanket claim and skips every covered job before it allocates a runner. The claim states that the agent ran all covered checks and environments; `already-tested` does not discover your jobs or prove they ran.

An omitted or empty Action `check`, like an omitted CLI `--check`, defaults to `*`.

## Complete Workflow

Save this as `.github/workflows/test.yml`, replace `<version>` with an Action tag, and replace the commands with your full checks. One blanket claim covers both test and lint:

```yaml
name: Test
on:
  push:
  pull_request:
    types: [opened, synchronize, reopened, edited]
permissions:
  contents: read
jobs:
  verify:
    name: Verify Local Claim
    runs-on: ubuntu-latest
    outputs:
      skip: ${{ steps.claims.outputs.skip }}
    steps:
      - name: Check Out Source
        uses: actions/checkout@v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - name: Check Local Claim
        uses: dblock/already-tested@<version>
        id: claims

  test:
    name: Test
    needs: verify
    if: >-
      ${{ !cancelled() &&
          (needs.verify.result != 'success' ||
           needs.verify.outputs.skip != 'true') }}
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7.0.1
      - run: ./script/test

  lint:
    name: Lint
    needs: verify
    if: >-
      ${{ !cancelled() &&
          (needs.verify.result != 'success' ||
           needs.verify.outputs.skip != 'true') }}
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7.0.1
      - run: ./script/lint
```

Put your normal setup and dependency steps inside each covered job; they skip with it. Add both `needs` and `if` to every job you want to cover. Jobs without them run independently. Keep required check names and existing dependencies.

The condition checks the verifier result, so missing or stale claims, verifier failures, and skipped verification all run CI normally. `!cancelled()` replaces GitHub's implicit success-only dependency check while still honoring cancellation. Pushes always run CI. A matching claim skips the dependent jobs, but does not cancel the workflow run.

The [job summary](github-actions.md#job-summaries) explains the decision. Dependent jobs still show as skipped in GitHub; the report doesn't change their status or comment on the PR.

The verifier only compares committed content, so a Linux runner can verify claims about other environments. The agent must still test each of them.

## Agent Instructions

Use the same [agent setup](../README.md#usage) in your project's `AGENTS.md` or `.github/copilot-instructions.md`:

```markdown
## Local CI Claims

- Install `already-tested` using https://github.com/dblock/already-tested/blob/v0.5.0/docs/cli.md#installation.
- Run `already-tested agent-instructions show` and follow its guidance before generating or updating claims.
```

Omitting `--check` claims the gate's entire scope, so the agent must first run every covered job and matrix environment. If it can't reproduce some of that work locally, let CI run or use a narrower gate.

## Existing Dependencies

If a job already depends on `build`, keep that dependency, add `verify`, and keep the success requirement:

```yaml
needs: [verify, build]
if: >-
  ${{ !cancelled() &&
      needs.build.result == 'success' &&
      (needs.verify.result != 'success' ||
       needs.verify.outputs.skip != 'true') }}
```

This fragment replaces the job's `needs` and `if`. If the gate also covers `build`, give `build` the verification condition too. Without a matching claim, `build` runs and the job runs after it succeeds; with one, both skip. Don't overwrite an existing branch restriction or other job condition with the simple one; combine them without weakening the original.

Keep jobs that need real artifacts, secrets, or external services outside the gate when local checks can't reproduce their work. Review downstream conditions and branch protection before relying on skipped jobs.

## Selective Job Groups

To skip only test jobs and leave lint independent, set the prerequisite's `check: 'test-*'`. The agent generates `--check 'test-*'` after running every covered test environment. See the [complete group example](configuration.md#complete-group-example).

One claim must cover the gate's entire scope: a `test-linux` claim cannot satisfy a `test-*` gate, and a `test-*` claim cannot satisfy the default `*` gate. Separate partial claims are never combined.
