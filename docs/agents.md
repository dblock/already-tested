# Agent Instructions

[Documentation](README.md) | [CLI Reference](cli.md)

The guide bundled with the CLI tells agents how to inspect CI workflows, run complete checks, and publish honest claims. Your own `AGENTS.md` only needs project-specific policy that CI doesn't describe.

## Release-Matched Instructions

`already-tested agent-instructions show` prints the instructions bundled with the installed CLI, offline and without a Git repository. The output names its version and covers honest claims, measured timing labels, verification, and publishing. It is not this project's contributor `AGENTS.md`.

Every native archive also contains this guide as `agent-instructions.md`. For users without the CLI, each release also publishes it and `agent-instructions.md.sha256` as separate assets. Use an explicit release tag, not a moving latest URL. The checksum detects corruption, not an untrusted release publisher.

The guide does not broaden project policy or make environments equivalent. Installing or upgrading the CLI never changes project instructions.

### Adopt in a Project

Run this once from anywhere inside the project's Git working tree:

```sh
already-tested agent-instructions update
```

It writes the installed binary's guide and picks the entry point at the working tree root:

| Existing Instructions | Managed Guide | Reference Updated |
| --- | --- | --- |
| `.github/copilot-instructions.md` | `.github/instructions/already-tested.instructions.md` | `.github/copilot-instructions.md` |
| Otherwise | `.already-tested/agent-instructions.md` | `AGENTS.md`, created if absent |

An existing Copilot file wins even when `AGENTS.md` also exists, and `AGENTS.md` is then left alone. Guides ending in `.instructions.md` get `applyTo: "**"` front matter. The command adds or refreshes only its marked reference in the entry point and keeps your handwritten policy. It does not fetch files, run tests, stage, or commit. Track both files so agents can read them offline.

To put the guide elsewhere, pass a repository-relative path, even from a subdirectory:

```sh
already-tested agent-instructions update --path docs/local-ci.md
```

The path does not change which entry point gets the reference. It cannot leave the working tree, point into Git metadata, or be either entry point. Keep project-specific commands and environment policy outside the managed guide, and don't copy this repository's contributor instructions into another project.

### Upgrade Instructions

Upgrade the CLI, update the Action and any separately pinned CI verifier to the same release, then run `already-tested agent-instructions update` again, with the same `--path` if you used one. Review and commit both file diffs with those upgrades. Changing the path leaves old copies and references behind for you to remove.

Running an unchanged update does nothing. An unedited guide from an older release is replaced offline; a checksum of its body detects local edits, but does not prove authenticity. Customized or unrecognized guides are refused unless you pass `--force`, so move local policy to the entry point first. `--force` never overrides handwritten policy or malformed reference markers. Symbolic links and targets that are not regular files are always rejected. Each file is replaced atomically.

## Project Setup

Copy the [two-line agent setup](../README.md#usage) into your project's `AGENTS.md` or `.github/copilot-instructions.md`. The agent installs the CLI and reads the guide for its release. CI workflows remain the source of truth for commands, check names, and environments. The same setup works for [individual steps](github-actions.md) and [blanket gates](skip-jobs.md).

To have agents hand CI a file instead of skipping a check, such as the slowest tests on one platform, add that policy to your instructions and follow [Claim Payloads](payloads.md).

## Agent Skill

The `already-tested` skill lets agents use already-tested without project setup. Install it as a plugin from the `dblock` marketplace. In Claude Code, run this in a session:

```
/plugin install already-tested --marketplace dblock/agent-marketplace
```

From a shell, use two steps; for GitHub Copilot CLI, replace `claude` with `copilot`:

```sh
claude plugin marketplace add dblock/agent-marketplace
claude plugin install already-tested@dblock
```

Or add it to any agent that reads skills:

```sh
npx skills add dblock/already-tested
```

The skill installs the CLI if it is missing, then follows the project's managed guide or `already-tested agent-instructions show`. It doesn't copy the guide, so its instructions always match the installed release. When asked to adopt already-tested, it runs `already-tested agent-instructions update` and leaves committing to you.

## Environment Matching

By default, match the CI environment exactly: OS version, CPU architecture, compiler or runtime, and any SDK or system dependencies the check uses. If a difference isn't explicitly allowed, or the agent can't establish the required versions, omit the claim and let CI run. A label such as `macos-latest` is not a fixed OS version; check the runner instead of assuming it matches a local Mac.

`already-tested` does not inspect or compare environments. `--environment` is descriptive only: it is neither hashed nor checked. The Action and `verify` can match a claim whose declared OS or toolchain differs from CI, but that match is not permission to skip an environment the project's policy doesn't cover.

### Project-Approved Differences

Maintainers may document narrow exceptions in the project's `AGENTS.md`, naming the check, the permitted version range, and what must still match. Agents follow that policy; they don't invent one because versions look close.

| Difference | Default | Possible Explicit Policy |
| --- | --- | --- |
| macOS 26.6.1 versus 26.6.2 | Run CI | Permit patch differences within 26.6.x for one named check, with matching architecture and pinned tools |
| Different macOS major or minor versions | Run CI | Do not assume compatibility; require a separately approved policy or test the target version |
| Intel versus ARM64 | Run CI | Keep separate checks unless the project explicitly accepts a substitute for that check |
| Different compiler/runtime, Xcode, or SDK versions | Run CI | OS patch permission alone does not permit these differences |

For example, a maintainer may accept OS patch differences for one check. Review and adapt this sample; it is not a built-in default, and macOS patch releases don't always behave identically:

```markdown
## Local CI Environment Policy

- Require the CI job's exact environment unless a check-specific exception below applies.
- For `test-macos-26.6-arm64` only, accept macOS 26.6.x patch differences, such as a local run on 26.6.2 for CI on 26.6.1.
- This exception still requires ARM64, the same pinned compiler/runtime and dependency versions, and the same Xcode/SDK versions when used by the check.
- Run the complete check. Record the actual local OS, CPU, toolchain, and SDK versions in `--environment`; never substitute CI's versions in the disclosure.
- If any requirement cannot be confirmed, omit the claim and let CI run.
- Do not extend this exception to other checks, OS major/minor versions, architectures, or toolchains.
```

Use distinct check IDs, such as `test-macos-26.6-arm64` and `test-macos-26.6-x86_64`, for environments that must stay separate. Apply exceptions to each job a glob or blanket claim covers: permission for one macOS job doesn't cover other matrix environments or the whole workflow.
