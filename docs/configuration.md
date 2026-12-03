# Configuration

[Documentation](README.md) | [Action Reference](github-actions.md#inputs-and-output)

By default, a claim covers all tracked files plus the executing workflow. The check name says which work was tested, and file filters say which committed inputs it used. Both must match the workflow's gate.

## Environment Policy

`--environment` is recorded but never compared or hashed, so a content match says nothing about OS, CPU, or toolchain differences. Require exact matching by default, document any approved exceptions in `AGENTS.md`, and put required distinctions in check IDs, such as `test-macos-26.6-arm64`. See [environment matching](agents.md#environment-matching).

## Check Globs

`--check` and the Action's `check` accept names or case-sensitive globs. Quote patterns in the shell and in YAML.

| Pattern | Meaning |
| --- | --- |
| `test-*` | Every check beginning with `test-` |
| `test-?` | Exactly one character after `test-` |
| `test-[lm]*` | Checks beginning with `test-l` or `test-m` |
| `test-[!w]*` | Checks whose first character after `test-` is not `w` |
| `{test,lint}-*` | Either test or lint checks |
| `*` | All valid check names; the default blanket scope |

Names are 1-128 ASCII letters, numbers, periods, underscores, colons, slashes, or hyphens, starting with a letter or number. Patterns are 1-128 ASCII characters without whitespace or control characters, and must match at least one valid name. They use [globset syntax](https://docs.rs/globset/latest/globset/#syntax), including brace alternatives and supported `**` forms. Backslash escapes work on every platform, and ordinary wildcards also match `/`.

### Full-Scope Coverage

One claim must cover every name the gate can match, with matching files and workflow. Overlap is not enough, and separate partial claims are never combined:

| Agent Claim | Workflow Gate | Skips? |
| --- | --- | --- |
| `*` | `test-linux` | Yes |
| `test-*` | `test-linux` | Yes |
| `test-*` | `test-l*` | Yes |
| `test-linux` | `test-*` | No |
| `test-*` | `*` | No |
| `test-l*` | `test-*x` | No |

After running every test environment, an agent can generate:

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check 'test-*' \
  --command '<complete commands actually run for all test jobs>' \
  --environment '<all actual tested OS, CPU, and toolchain versions>'
```

That claim satisfies a step gate with `check: test-linux` or a prerequisite gate with `check: 'test-*'`, but not a `lint` gate or the default `*` gate. To gate a group of jobs, use the [full prerequisite workflow](skip-jobs.md#complete-workflow) and change only its scope.

Matching compares the sets of valid names each scope covers, not the glob text. Patterns too complex to compare run CI normally; see [scope limits](../DESIGN.md#github-action).

### Complete Group Example

This `.github/workflows/test.yml` gates the unit and integration test jobs together, while lint always runs. Replace `<version>` with an Action tag:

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
    name: Verify Test Claims
    runs-on: ubuntu-latest
    outputs:
      skip: ${{ steps.claims.outputs.skip }}
    steps:
      - uses: actions/checkout@v7.0.1
        with:
          fetch-depth: 2
          persist-credentials: false
      - uses: dblock/already-tested@<version>
        id: claims
        with:
          check: 'test-*'

  test:
    name: ${{ matrix.entry.name }}
    needs: verify
    if: >-
      ${{ !cancelled() &&
          (needs.verify.result != 'success' ||
           needs.verify.outputs.skip != 'true') }}
    runs-on: ubuntu-latest
    strategy:
      fail-fast: false
      matrix:
        entry:
          - { name: Unit Tests, command: ./script/unit }
          - { name: Integration Tests, command: ./script/integration }
    steps:
      - uses: actions/checkout@v7.0.1
      - name: Run Tests
        run: ${{ matrix.entry.command }}

  lint:
    name: Lint
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7.0.1
      - run: ./script/lint
```

After running both test commands on the matching Linux environment and committing the source, generate:

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check 'test-*' \
  --command './script/unit && ./script/integration' \
  --environment '<actual Linux, CPU, and toolchain versions>'
```

Paste the complete output into the PR description. Both test jobs skip; lint still runs. A `test-unit` claim cannot skip this group: if only unit tests passed, use [individual named gates](github-actions.md) or let CI run.

## File Selection

Use the same Git pathspecs in the workflow and the claim command. This step-gate fragment selects source, tests, and a dependency lock file:

```yaml
- uses: dblock/already-tested@v0.5.0
  id: tested
  with:
    check: test-linux
    files: |
      src/**
      tests/**
      package-lock.json
```

After running the complete check, commit and generate:

```sh
already-tested claim \
  --workflow .github/workflows/test.yml \
  --check test-linux \
  --files 'src/**' \
  --files 'tests/**' \
  --files 'package-lock.json' \
  --command './script/ci' \
  --environment '<actual OS, CPU, and toolchain versions>'
```

Replace the lock file with your actual dependency files, and include configuration, generated inputs, and anything else that affects the result. Add the usual `skip != 'true'` conditions from the [step guide](github-actions.md#complete-workflow). Filters work with named, glob, and blanket scopes; the claim must use the same selection as its gate.

These are Git pathspecs, not check globs. Patterns are trimmed of ECMAScript whitespace, stripped of duplicates, and sorted by UTF-16 code units, so order and duplicates don't matter. Patterns that look equivalent but are spelled differently still hash differently. Attribute-based pathspecs and selections matching no tracked files are errors.

The executing workflow is always included, even if the filters exclude it. Selected symlinks, submodules, and invalid UTF-8 paths are rejected. Committed changes outside the selection don't invalidate a filtered claim, but the CLI still requires a clean tracked working tree to create one. Never exclude relevant inputs just to keep a claim valid.
