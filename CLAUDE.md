# Market Miner

Scrapes the Malawi Stock Exchange mainboard, stores each published snapshot in Postgres, serves it through a
JSON API and an SSE stream, and ships a React dashboard that the Rust binary serves.

## Layout

| Path | Role |
|---|---|
| `src/scraper/parse.rs` | HTML to `MarketSnapshot`. Pure, no I/O. Tested against `tests/fixtures/mainboard.html` |
| `src/scraper/job.rs` | Scrape loop: wait for the next scheduled time, then fetch, save, publish |
| `src/scraper/schedule.rs` | Pure: when the next scrape is due, from the calendar and the interval |
| `src/db.rs` | All SQL. Nothing else touches the database |
| `src/state.rs` | In-memory latest snapshot, scrape status, broadcast channel |
| `src/api/` | Axum routes under `/api`, SSE at `/api/stream`, SPA fallback for the dashboard |
| `src/market.rs` | Core types and calculations (change, movers) |
| `src/portfolio.rs` | Pure: average-cost holdings, gains and trade validation over the trade ledger |
| `src/stats.rs` | Pure calculations over daily closes: period returns, ranges, activity |
| `src/calendar.rs` | MSE session phases and Malawi holidays. The one place the UTC+2 offset lives |
| `migrations/` | sqlx migrations, applied at startup |
| `web/` | Dashboard (React, Vite, TypeScript) |

Key facts:
- `change = close - open`, always computed by us. On MSE, "open" is the previous close and the site's % column is unreliable.
- Snapshots are keyed by the exchange's "as at" time, so re-saving is idempotent.
- Times on the page are Malawi local (UTC+2, no DST). Use `calendar::malawi()`, never a new offset.

## Commands

```sh
bash scripts/setup.sh              # once per clone: git hooks, .env
bash scripts/check.sh              # everything CI runs
bash scripts/check.sh changed      # only areas changed vs origin/master
bash scripts/check.sh rust         # fmt, clippy -D warnings, tests (starts the db container if needed)
docker compose up -d db            # Postgres on localhost:5433
```

DB and API tests use `#[sqlx::test]` and need `DATABASE_URL`. Pure tests run without a database.

## Rules

### Data
- Never commit scraped data, database dumps or copies of MSE pages. Fixtures use made-up symbols and numbers.
- Don't lower the scrape interval below 5 minutes or add bursts of requests to the MSE site.
- No secrets, hostnames, IPs or personal details anywhere in the repo.

### Code
- Comments explain a non-obvious **why**: a quirk of the MSE page, a concurrency ordering, a workaround.
  Don't write comments that restate the code, describe what you changed, or mark sections. No commented-out code.
  If a name or a small function would make a comment unnecessary, do that instead.
- New behaviour gets a test. Parser changes get a fixture case. Bug fixes get a test that fails before the fix.
- Database changes go in a new migration file. Never edit an existing migration.
- Keep SQL in `db.rs`, HTML parsing in `scraper/parse.rs`, and HTTP concerns in `api/`.
- `clippy -D warnings` is the bar. Don't add `#[allow]` without a reason the reviewer would accept.

### Commits
[Conventional Commits](https://www.conventionalcommits.org), checked by `.githooks/commit-msg` and CI.

```
type(scope): lowercase summary, no period, 72 chars max

Optional body: why the change was made.
```

- Types: `feat fix docs style refactor perf test build ci chore revert`. Use `!` for breaking API changes.
- Scopes: `server scraper db api market config web docker ci deps docs factory release`.
- One logical change per commit. Tests go in the same commit as the code they cover.

### Workflow
- Work on a branch: `feat/…`, `fix/…`, `refactor/…`, `chore/…`. Base it on `master`, or on the branch the user names.
- Before finishing, `bash scripts/check.sh changed` must pass. A Stop hook runs it too.
- Then push the branch and open a PR with `gh pr create`. The PR title follows the commit format.
  The user reviews and merges. Never merge, force-push, push to `master`, amend or skip hooks unless the user asks.
- `/feature`, `/fix` and `/release` run the full loop. The `reviewer` agent checks a diff against these rules.

### Model routing
The user has authorized these agents, each with the model and effort set in `.claude/agents/`. Use them by task type:

| Task | Agent | Model, effort |
|---|---|---|
| Find where something lives, list files a change touches | `scout` | haiku, low |
| Fully specified mechanical change: rename, move, docs or fixture sync, test following a pattern | `builder` | sonnet, medium |
| Schema or migration, API shape, scraper strategy, concurrency in state or stream | `architect` first | opus, high |
| Normal feature or fix work | main session | as the user set it |
| Review before commit or PR | `reviewer` | opus, high |

Skip an agent when the task is small enough to do directly. Its result costs less than starting the agent.
