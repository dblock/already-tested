# Signed Claims

Anyone who can edit a pull-request description can write a claim into it. Signing a claim, like signing a Git commit, ties it to the PR author's GitHub account, so reviewers can see that the author made it. The Action labels the claim Verified or Unverified, and can require a Verified claim before it skips CI.

A signature shows who made a claim, not that tests ran.

## Sign a Claim

`already-tested claim` signs with the key and format Git uses for commit signing:

| Git Setting | Use |
| --- | --- |
| `gpg.format` | `openpgp` (default) or `ssh`; `x509` cannot sign claims |
| `user.signingkey` | A GPG key ID, an SSH private key path, or a literal SSH public key such as `key::ssh-ed25519 ...` for a key held by `ssh-agent` |
| `gpg.program`, `gpg.openpgp.program`, `gpg.ssh.program` | Signing programs, as for commits |

Without `user.signingkey`, OpenPGP signing uses Git's committer identity, as `git commit -S` does. If signing fails, the command fails without printing a claim.

Whether to sign comes from the first of these that is set:

1. `--sign` or `--no-sign` on the command line.
2. `git config already-tested.sign true` or `false`.
3. `commit.gpgsign`, so a repository that signs commits also signs claims.

Otherwise the claim is unsigned. Unsigned claims still match unless signatures are required.

The signature is a second hidden comment right after the claim, `<!-- already-tested:signature {"format":"ssh","signature":"..."} -->`. It covers the exact bytes of the canonical claim; SSH signatures use the `already-tested` namespace. `--raw` prints the claim followed by its signature; paste both together. Changing the claim requires signing it again, but editing the surrounding text does not.

The disclosure also shows the key the signature names, such as **Signature:** `GPG key 75BF031B7C94E183`. It is read from the signature for reviewers' convenience; only the Action's verification shows whose key it is. Here is a signed claim, expanded:

<img src="../assets/screenshots/claim.png" alt="Expanded macOS test claim listing Ran, Environment, Workflow, Check, Commit, Signature GPG key 75BF031B7C94E183, and Content SHA-256." width="600">

## Register Your Key

The Action trusts the signing keys on the PR author's GitHub account, the same keys GitHub uses for Verified commits. Add a [GPG key](https://docs.github.com/en/authentication/managing-commit-signature-verification/adding-a-gpg-key-to-your-github-account) or an [SSH signing key](https://docs.github.com/en/authentication/managing-commit-signature-verification/telling-git-about-your-signing-key) to your account. SSH keys added only for authentication do not count. OpenPGP subkeys count when GitHub marks them as able to sign.

## Labels

The job summary for a signed matching claim has a Signature row:

| Label | Row | Meaning |
| --- | --- | --- |
| Verified | ✅ `Signed by @author with GPG key 75BF031B7C94E183.` | The signature matches the claim and a signing key on the PR author's GitHub account |
| Unverified | ❌ followed by the reason | The signature is malformed or tampered with, was made with another account's key, or the author's keys could not be read |

<img src="../assets/screenshots/job-summary.png" alt="Already Tested job summary for a signed lint claim: linked workflow and source commit, matched claim, and a Signature row with a green check reading Signed by @dblock with GPG key 75BF031B7C94E183." width="628">

Unsigned claims get no label.

The Action also annotates the job: a notice for Verified and a warning for Unverified, shown on the run page and in the checks of the PR. When `require-signature` rejects a claim, a warning says why.

<img src="../assets/screenshots/annotations.png" alt="Workflow run Annotations listing three Already Tested notices, each reading Verified: Signed by @dblock with GPG key 75BF031B7C94E183." width="700">

Later steps can use the `signature` output: `verified`, `unverified`, or `none` for an unsigned claim or no match:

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

Signatures need already-tested 0.4.0 or later. With `require-signature: true`, only a Verified claim from a PR author with write access (owner, organization member, or collaborator) skips CI. Anything else runs CI normally, and the job summary says why. If several claims match, one Verified claim is enough.

The Action reads the PR author's public keys from the GitHub REST API with the `token` input, which defaults to the workflow's `GITHUB_TOKEN`. These endpoints need no permissions, so the read-only token of a PR from a fork works; the token only raises the rate limit. GitHub Enterprise Server works through `GITHUB_API_URL`. Verification is built into the binary, so runners need neither `gpg` nor `ssh-keygen`. Keys that GitHub reports as revoked or expired don't count.
