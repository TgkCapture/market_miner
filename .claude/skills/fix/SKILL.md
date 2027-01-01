---
name: fix
description: Fix a bug in Market Miner with a regression test, self-check, review and PR. Use when something is broken, e.g. the scraper fails after an MSE page change, a wrong calculation or an API error.
argument-hint: <bug description or issue number>
---

Fix: $ARGUMENTS

1. **Reproduce.** If it's an issue number, read it with `gh issue view`. Find the cause in code before changing anything.
   For scraper breakage, ask the user for the new markup's tag and class names. Never fetch and commit the page.
2. **Branch.** `git fetch origin`, then `git switch -c fix/<short-slug> origin/master`, or from the base the user named.
3. **Regression test** that fails for the reported reason. For parser bugs, change the synthetic fixture's markup
   and keep its data made up.
4. **Fix** the cause, not the symptom. Keep the diff small. Don't refactor unrelated code in the same PR.
5. **Self-check.** `bash scripts/check.sh changed` must pass.
6. **Review** with the `reviewer` agent and address real findings.
7. **Commit** as `fix(<scope>): …`. The body says what was wrong and why. Add `Closes #<n>` if there's an issue.
8. **Ship.** Push the branch and `gh pr create` with a conventional title. Don't merge.
9. Report the root cause, the fix and the PR URL.
