# Signed Claims

Anyone who can edit a pull-request description can write a claim into it. Signing a claim works like signing a Git commit. It binds the claim to the PR author's GitHub account, so reviewers can see that the author made it. The Action then labels the claim Verified or Unverified and can optionally require a Verified claim before it skips CI.

A signature shows who made a claim, not that tests ran. A Verified claim is still a trusted statement from its author.

## Sign a Claim

`already-tested claim` signs with the key and format Git uses for commit signing:

| Git Setting | Use |
| --- | --- |
| `gpg.format` | `openpgp` (default) or `ssh`; `x509` cannot sign claims |
| `user.signingkey` | A GPG key ID, an SSH private key path, or a literal SSH public key such as `key::ssh-ed25519 ...` for a key held by `ssh-agent` |
| `gpg.program`, `gpg.openpgp.program`, `gpg.ssh.program` | Signing programs, as for commits |

Without `user.signingkey`, OpenPGP signing uses Git's committer identity, as `git commit -S` does. If signing fails, the command fails without printing a claim, as `git commit` does.

Signing happens when the first of these settings is present:

1. `--sign` or `--no-sign` on the command line.
2. `git config already-tested.sign true` or `false`.
3. `commit.gpgsign`, so a repository that signs commits also signs claims.

Otherwise the claim is unsigned. Unsigned claims are unchanged, and they still match the Action unless signatures are required.

The signature is a second hidden comment immediately after the claim, `<!-- already-tested:signature {"format":"ssh","signature":"..."} -->`. It covers the exact bytes of the canonical claim; SSH signatures use the `already-tested` namespace. The disclosure also lists the key the signature names, such as **Signature:** `GPG key 75BF031B7C94E183`, read from the signature itself. This line is a convenience for reviewers, and only the Action's verification shows whose key it is. `--raw` prints the claim followed by its signature. Paste both together; changing the claim requires signing it again, while editing the surrounding prose does not.

A signed claim in a pull-request description, expanded, with its Signature line:

<img src="../assets/screenshots/claim.png" alt="Expanded macOS test claim listing Ran, Environment, Workflow, Check, Commit, Signature GPG key 75BF031B7C94E183, and Content SHA-256." width="600">

## Register Your Key

The Action trusts the keys on the PR author's GitHub account, the same keys GitHub uses to show Verified commits. Add a [GPG key](https://docs.github.com/en/authentication/managing-commit-signature-verification/adding-a-gpg-key-to-your-github-account) or an [SSH signing key](https://docs.github.com/en/authentication/managing-commit-signature-verification/telling-git-about-your-signing-key) to your account. SSH keys added only for authentication do not count. OpenPGP subkeys count when GitHub marks them as able to sign.

## Labels

Every Action job summary for a signed matching claim includes a Signature row:

| Label | Row | Meaning |
| --- | --- | --- |
| Verified | ✅ `Signed by @author with GPG key 75BF031B7C94E183.` | The signature matches the claim and a signing key on the PR author's GitHub account |
| Unverified | ❌ followed by the reason | The signature is malformed or tampered with, was made with another account's key, or the author's keys could not be read |

<img src="../assets/screenshots/job-summary.png" alt="Already Tested job summary for a signed lint claim: linked workflow and source commit, matched claim, and a Signature row with a green check reading Signed by @dblock with GPG key 75BF031B7C94E183." width="628">

Unsigned claims get no label.

The Action also annotates the job with the label: a notice for Verified and a warning for Unverified, both shown on the run page and in the checks of the PR. When `require-signature` rejects a claim, a warning says why.

<img src="../assets/screenshots/annotations.png" alt="Workflow run Annotations listing three Already Tested notices, each reading Verified: Signed by @dblock with GPG key 75BF031B7C94E183." width="700">

The `signature` output is `verified`, `unverified`, or `none` for an unsigned claim or no matching claim, so later steps can act on it:

```yaml
      - name: Require a Verified Claim
        if: steps.tested.outputs.signature != 'verified'
        run: echo 'This PR has no Verified claim.'
```

## Require Signed Claims

```yaml
- uses: dblock/already-tested@<version>
  id: tested
  with:
    check: test-linux
    require-signature: true
```

Signatures need already-tested 0.4.0 or later. With `require-signature: true`, only a Verified claim from a PR author with write access (owner, organization member, or collaborator) skips CI. Unsigned or Unverified claims, and Verified claims from authors without write access, run CI normally, and the job summary says why. If the description holds several matching claims, any Verified one is enough.

The Action reads the PR author's public keys from the GitHub REST API with the `token` input, which defaults to the workflow's `GITHUB_TOKEN`. Those endpoints need no permissions, so the read-only token of a pull request from a fork works. The token only raises the API rate limit. GitHub Enterprise Server is supported through `GITHUB_API_URL`. Verification is built into the binary, so runners need neither `gpg` nor `ssh-keygen`. Keys that GitHub reports as revoked or expired do not count.
