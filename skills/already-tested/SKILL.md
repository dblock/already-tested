---
name: already-tested
description: Adds claims of tests and lints that passed locally to pull-request descriptions with already-tested, so GitHub Actions can skip checks that already passed on the same committed files. Use when setting up already-tested in a project, when a project's instructions mention already-tested or local CI claims, or when asked to stop CI from re-running checks that already ran locally.
---

# already-tested

`already-tested` lets an agent record which complete CI checks passed locally, on exactly which committed files, in the pull-request description. A gate in the GitHub Actions workflow verifies the claim and skips the matching job's steps; a missing, stale, or malformed claim runs CI normally. A claim is a statement, not proof, so claim only checks that actually passed.

## Install the CLI

Run `already-tested --version`. If the command is missing, install it with the steps at https://github.com/dblock/already-tested/blob/master/docs/cli.md#installation, which pin the latest release. When the project's workflow already uses `dblock/already-tested@<version>`, install that same version.

## Follow the Release-Matched Guide

Do not rely on this skill for how to create, sign, or publish claims; the guide bundled with each CLI version does that. Read the first one that exists and follow it:

1. The managed guide in the project, `.github/instructions/already-tested.instructions.md` or `.already-tested/agent-instructions.md`, or the path the project's `AGENTS.md` or `.github/copilot-instructions.md` references.
2. The output of `already-tested agent-instructions show`.

Project-specific check mappings, commands, and environment policy in the project's own instructions take precedence over the guide.

## Set Up a Project

Only when the user asks to adopt already-tested in a project:

1. Add the gate to the project's workflows as described in https://github.com/dblock/already-tested#installation and https://github.com/dblock/already-tested/blob/master/docs/github-actions.md.
2. Run `already-tested agent-instructions update` from the project's working tree. It writes the managed guide and adds a reference to it in `.github/copilot-instructions.md`, or in `AGENTS.md` when there is none.
3. Show the user the changes. Commit them only when asked, and never disable CI on the default branch.
