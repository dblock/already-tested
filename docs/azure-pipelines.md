# Azure Pipelines

[Documentation](README.md) | [CLI Reference](cli.md)

Use claims in Azure Repos PR descriptions to skip steps in an Azure Pipelines YAML build. As on GitHub, a claim is a statement, not proof that tests ran, and anyone who can edit the description can write one. Keep CI on the default branch.

This integration isn't released yet; v0.5.0 doesn't include it. Until a release does, build the binary from a commit with Cargo, as below, which needs Rust on the agent.

## Pipeline Setup

Run the pipeline as a [build validation branch policy](https://learn.microsoft.com/en-us/azure/devops/repos/git/branch-policies#build-validation); Azure Repos ignores YAML `pr` triggers. Install `already-tested` after checkout, then add the [step template](../templates/azure-pipelines.yml). To use it from GitHub, create a [GitHub service connection](https://learn.microsoft.com/en-us/azure/devops/pipelines/library/service-endpoints#github-service-connection); Azure requires one even for public repositories:

```yaml
trigger:
  branches:
    include:
      - main

resources:
  repositories:
    - repository: already-tested
      type: github
      name: dblock/already-tested
      endpoint: <your GitHub service connection>
      ref: refs/heads/master

pool:
  vmImage: ubuntu-latest

steps:
  - checkout: self
    fetchDepth: 0
  - script: cargo install --locked --git https://github.com/dblock/already-tested --rev <commit> --root "$(Agent.ToolsDirectory)/already-tested" already-tested
    displayName: Install already-tested
    continueOnError: true
  - template: templates/azure-pipelines.yml@already-tested
    parameters:
      workflow: azure-pipelines.yml
      check: test-linux
      binary: $(Agent.ToolsDirectory)/already-tested/bin/already-tested
  - script: ./script/ci
    displayName: Run Tests
    condition: and(succeeded(), ne(variables['tested.skip'], 'true'))
```

Without a service connection, copy the template into your repository, for example as `.ci/already-tested.yml`, and use it with `- template: .ci/already-tested.yml`.

| Parameter | Default | Description |
| --- | --- | --- |
| `workflow` | | The pipeline file that is running |
| `check` | `*` | The check name or glob the claim must cover |
| `files` | | Newline-separated Git pathspecs, as in the Action's `files` input; empty covers every tracked file |
| `binary` | `already-tested` | The binary to run, on `PATH` or as a path |
| `name` | `tested` | The gate step's name; later steps read `variables['<name>.skip']` |
| `displayName` | `Verify Local CI Claim` | The gate step's display name |

Add the condition to every setup and test step the claim replaces. The gate skips steps, not the job, so the build validation still reports a result. `continueOnError` keeps a failed installation from failing the build; with the binary missing, the gate runs CI normally. On self-hosted agents, you can install the binary once and skip the install step.

The gate maps `System.AccessToken` to read the PR description; the build service needs only read access to the repository. It never logs the description or the token. Claims don't cover the template, which only decides whether to skip steps.

The checkout must contain `Build.SourceVersion`, the queued merge of the PR into its target branch. The claim is verified against that commit, so a change to a selected file on the target branch runs CI even if the PR didn't change.

To try the gate without skipping anything, add the template without the conditions. Its log shows the decision and its reason, for example `already-tested: Matching claim; duplicate tests may be skipped.`

## Agent Claims

Tell agents in `AGENTS.md` which check to run and in which environment. After running it, commit and create the claim:

```sh
already-tested claim \
  --ci azure-pipelines \
  --workflow azure-pipelines.yml \
  --check test-linux \
  --command './script/ci' \
  --environment '<OS, CPU, and toolchain versions>'
```

Paste the whole output, including its hidden comment, into the PR description. After editing a description, queue the validation again; Azure doesn't rerun it on description edits.

## Limits

- Only Azure DevOps Services and Azure Repos Git are supported. Claims hash only the pipeline's own YAML file; templates, including the gate template, variable groups, and other external inputs aren't hashed.
- Signatures aren't checked. Setting `INPUT_REQUIRE_SIGNATURE=true` always runs CI.
- Payload claims always run CI.
- Builds that aren't PRs, missing or stale claims, unavailable commits, API failures, and missing binaries all run CI normally.

To call the binary from your own wrapper, pipe in the description; it prints its decision, then `##vso[task.setvariable variable=skip;isOutput=true]true` or `false`:

```sh
already-tested ci --ci azure-pipelines --workflow azure-pipelines.yml --check test-linux --body-file description.md
```
