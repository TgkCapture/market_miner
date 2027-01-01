---
name: release
description: Prepare a Market Miner release - version bump, changelog from conventional commits, release PR. Use when the user asks to cut or prepare a release.
argument-hint: "[major|minor|patch|<version>]"
disable-model-invocation: true
---

Prepare release: $ARGUMENTS

1. `git fetch origin --tags` and start from an up-to-date `origin/master` on a `chore/release-<version>` branch.
2. **Version.** If none is given, derive it from the commits since the last tag: breaking change means major,
   `feat` means minor, otherwise patch (while below 1.0, breaking changes bump the minor version).
   Confirm the version with the user.
3. **Changelog.** Run `npx --yes git-cliff --tag v<version> -o CHANGELOG.md`. It uses `cliff.toml`. Read the result
   and fix entries that are unclear to a user; don't invent entries.
4. **Bump** `version` in `Cargo.toml` and `web/package.json`, then run `cargo check` so `Cargo.lock` updates.
5. **Self-check.** `bash scripts/check.sh` (all of it).
6. **Commit** `chore(release): v<version>`, push, and open a PR titled the same. Don't tag or merge.
7. Tell the user that after merging they tag it: `git tag v<version> <merge-sha> && git push origin v<version>`.
