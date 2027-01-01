---
name: feature
description: Build a new feature in Market Miner end to end, from branch to a self-checked, reviewed PR. Use when the user asks for new behaviour in the scraper, database, API or dashboard.
argument-hint: <what to build>
---

Build: $ARGUMENTS

1. **Understand.** Read the code the feature touches (use `scout` when it means searching many files). If the feature changes the schema, API shape or scraper strategy, get a design from `architect` first. If it changes the API shape, note the matching types in
   `web/src/api.ts`. If the request is ambiguous in a way that changes the design, ask before coding.
2. **Branch.** `git fetch origin`, then `git switch -c feat/<short-slug> origin/master`, or from the base branch
   the user named. If there is uncommitted work, stop and ask.
3. **Test first** where practical: a failing unit test, fixture case or `#[sqlx::test]` that describes the behaviour.
4. **Implement** following CLAUDE.md. Hand fully specified mechanical parts to `builder`. Rules: SQL in `db.rs`, parsing in `parse.rs`, new tables via a new migration, why-only comments.
5. **Self-check.** `bash scripts/check.sh changed` until it passes. Don't weaken a test or add `#[allow]` to get there.
6. **Review.** Run the `reviewer` agent on the branch and fix everything it reports as a real problem.
7. **Commit** in logical steps, each with a conventional message (`feat(api): …`, `test(db): …`). Update README
   sections (API table, configuration) in the same commit as the behaviour they document.
8. **Ship.** `git push -u origin HEAD`, then `gh pr create --base <base> --title "<conventional title>" --body …`.
   The body covers what changed, why, how it was tested, and any follow-ups. Don't merge.
9. Report the PR URL and anything you couldn't verify.
