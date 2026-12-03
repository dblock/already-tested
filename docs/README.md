# Documentation

These guides cover `already-tested` in detail. For what it does and why claims are not evidence, see the [README](../README.md). For the motivation and measured CI savings, read [Use Agent Test Run Claims to Skip CI](https://code.dblock.org/2026/11/12/use-agent-test-run-claims-to-skip-ci.html).

## Getting Started

Add a workflow gate from the [README quick start](../README.md#installation), then copy the [agent setup](../README.md#usage) into your project's `AGENTS.md` or `.github/copilot-instructions.md`. The agent installs the CLI and does the rest.

Then choose how much work to skip and adapt a complete example:

| Guide | What You Will Build |
| --- | --- |
| [Skip Individual Steps](github-actions.md) | A named gate before setup, dependency installation, and tests, including matrix jobs |
| [Skip All Remaining Jobs](skip-jobs.md) | A small prerequisite job that skips every covered job before allocating runners |
| [Azure Pipelines](azure-pipelines.md) | An Azure Repos PR gate for a single-repository YAML pipeline |
| [Agent Instructions](agents.md) | Release-matched guidance, check mappings, and environment policies |
| [CLI Installation and Reference](cli.md) | Platform installers, bundled instructions, claim commands, and options |
| [Signed Claims](signed-claims.md) | Sign claims with your Git key, Verified labels, and requiring signatures |
| [Claim Payloads](payloads.md) | Hand CI a signed file, such as a list of the slowest tests to skip |
| [Configuration](configuration.md) | Check globs, shared gates, file filters, and complete matching examples |
| [Troubleshooting](troubleshooting.md) | Why CI ran, checkout requirements, errors, and limitations |

## Internals and Development

[Design and Claim Protocol](../DESIGN.md) | [Contributing and Benchmarks](../CONTRIBUTING.md) | [Releasing](../RELEASING.md) | [Changelog](../CHANGELOG.md) | [Repository Agent Instructions](../AGENTS.md).
