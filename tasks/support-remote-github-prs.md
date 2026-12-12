# Support Remote GitHub PR URLs Without Local Checkout

## Description
Code review workflows (such as `/yft-code-review`) often inspect a GitHub PR URL when there is no local checkout of the target repository.

## Suggested Fix
Add a `--pr <url-or-owner/repo#number>` input mode to `scrutineer-cli` that fetches changed file lists and before/after file contents via `gh api` (or GitHub REST API) at the PR's base and head SHAs, feeding them into the existing `FileDiffInput` pipeline.
