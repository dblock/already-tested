# Claim Payloads

A claim can hand CI a file instead of skipping it. For example, an agent that ran the full test suite locally can give CI a list of the slowest tests to skip, and CI runs everything else. The claim records only the file's SHA-256 digest. The file itself is a Git blob that the CLI pushes next to the branch; it never goes in the PR description.

Payloads need already-tested 0.5.0 or later; older verifiers never match a payload claim and run CI normally. A payload claim never sets `skip` to `true`. The Action fetches the file from the PR head repository, checks it against the digest, and returns its path in the `payload` output. Your workflow decides what the file means.

## Create a Payload Claim

Commit first, run the tests, then pass the file to `--payload`:

```sh
already-tested claim --workflow .github/workflows/test.yml --check test-macos-latest --payload skip.txt
```

The CLI stores the file, at most 1 MiB, as a Git blob and pushes it to `refs/already-tested/<sha256>` with your own Git credentials. It pushes to the branch's push remote: `branch.<name>.pushRemote`, `remote.pushDefault`, the branch's upstream remote, or `origin`, in that order. Pushing the same file again succeeds. These refs are not branches and don't appear in the branch list.

To keep payloads elsewhere, pass `--payload-ref <prefix>`, such as `refs/ci/payloads`, and set the Action's `payload-ref` input to the same prefix. The claim doesn't record the prefix. It gains a `payload` field, which the disclosure also shows:

```text
<!-- already-tested:v1 {"workflow":".github/workflows/test.yml","check":"test-macos-latest","hash":"sha256:…","payload":"sha256:…"} -->
```

Signing covers the payload digest. With `require-signature: true`, only a Verified payload claim from an author with write access delivers its payload.

Don't also add a full claim for the same check: a matching full claim skips the gated work, and the payload claim is ignored.

## Use the Payload in a Workflow

```yaml
- name: Check Already Tested
  id: tested
  uses: dblock/already-tested@v0.5.0
  with:
    check: test-${{ matrix.os }}
- name: Run Tests
  if: steps.tested.outputs.skip != 'true'
  shell: bash
  env:
    PAYLOAD: ${{ steps.tested.outputs.payload }}
  run: |
    args=()
    if [ -n "$PAYLOAD" ]; then
      while IFS= read -r name; do
        [ -z "$name" ] || args+=("--skip=$name")
      done < "$PAYLOAD"
      args+=(--exact)
    fi
    cargo test --locked --workspace --all-targets -- "${args[@]}"
```

When no payload claim matches or the file can't be fetched, the output is empty and the step runs every test. Treat the file as untrusted input from the PR author: pass it through environment variables and arguments, never into a shell command or expression.

The Action reads `<payload-ref>/<sha256>` (`refs/already-tested/<sha256>` by default) from `pull_request.head.repo` with its `token`, so a fork's payloads come from the fork. A private repository needs `contents: read`. A fetch failure, a file over 1 MiB, or a digest mismatch runs CI normally with a warning.

## Prune Payloads

Payload refs stay in the repository until you prune them. Run `prune` from your checkout after PRs merge or close:

```bash
already-tested prune --dry-run
already-tested prune
```

It lists `refs/already-tested/*` on the push remote and reads every open PR in the base repository with the [GitHub CLI](https://cli.github.com/) (`gh`, signed in). It keeps each payload that a claim in an open PR still carries, and deletes the rest with `git push --delete` and your own Git credentials:

```text
Kept refs/already-tested/ab1a22… (#39).
Deleted refs/already-tested/022d55….
Deleted 1 payload ref from origin; kept 1.
```

| Option | Meaning |
| --- | --- |
| `--remote <name>` | Remote to prune; defaults to the push remote that `claim` uses |
| `--payload-ref <prefix>` | Ref prefix to prune; defaults to `refs/already-tested` |
| `--repository <owner/name>` | Repository whose open PRs keep payloads; defaults to the GitHub repository of the `upstream` remote, or else of the pruned remote |
| `--dry-run` | Print what would be deleted without deleting it |

If `gh` is missing or can't list open PRs, nothing is deleted. A payload whose claim isn't in an open PR yet is deleted; run `claim` again to push it back. Pruning too much is safe: a missing payload only runs CI normally.

## Skip the Slowest Tests

This example hands CI the slowest tenth of the tests that passed locally. Run these steps on committed source.

1. Run every test and record its time. Rust's test harness reports per-test times only with unstable options, so use them locally, never in CI:

   ```sh
   RUSTC_BOOTSTRAP=1 cargo test --locked --workspace --all-targets -- \
     -Z unstable-options --format json --report-time > results.json
   ```

2. List the tests that passed, slowest first. `fromjson?` skips lines that tests print themselves:

   ```sh
   jq -rR 'fromjson? | select(.type == "test" and .event == "ok") | "\(.exec_time) \(.name)"' results.json |
     sort -rn | cut -d' ' -f2 > passed.txt
   ```

3. Keep the slowest tenth, rounded up:

   ```sh
   count=$(wc -l < passed.txt)
   head -n $(( (count + 9) / 10 )) passed.txt > skip.txt
   ```

4. Claim the check with the list as its payload:

   ```sh
   already-tested claim --workflow .github/workflows/test.yml --check test-macos-latest --payload skip.txt
   ```

The whole run must pass: the claim states that every test passed locally, including those CI will skip.
