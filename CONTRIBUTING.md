# Contributing to YAW

For suspected vulnerabilities, follow [SECURITY.md](SECURITY.md) to report them privately.

## Reporting a bug

Include the YAW version or commit, Windows version and a brief description of your setup.
Give the shortest steps that reproduce the problem, what you expected and what happened.
Use synthetic examples and remove personal details, paths and secrets. Keep real settings
files and pictures private.

## Submitting a change

Read [AGENTS.md](AGENTS.md) for setup, privacy and project rules. From the repository root,
run `node scripts/check.mjs ui-install` once to install the UI dependencies.

Write tests first for behavior changes and keep them in the test folders listed in AGENTS.md.
Run `node scripts/check.mjs dev` before committing.

In the pull request, explain what changed and why, what you tested, what you left untested
and why each new dependency is needed. The **CI gate** must pass. The maintainer reviews the
change and decides whether to merge it.
