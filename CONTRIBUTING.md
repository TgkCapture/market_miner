# Contributing

Thanks for helping out. Bug reports, fixes and ideas are all welcome.

## Getting set up

Follow **Development** in the [README](README.md). The quickest route is Docker only:

```sh
docker compose up -d --build                  # run the app
docker compose --profile dev run --rm test    # run the Rust checks
cd web && npm install && npm test             # run the dashboard tests
```

Then run `bash scripts/setup.sh` once. It points git at the hooks in `.githooks/` and creates `.env`.

## Before opening a pull request

- `bash scripts/check.sh` passes. It runs rustfmt, clippy with warnings as errors, the Rust tests, and the
  dashboard typecheck, tests and build. Without Rust installed it runs the Rust checks in Docker.
- New behaviour has a test. Parser changes should be tested against a fixture in `tests/fixtures/`.
- Database changes go in a **new** file in `migrations/`. Never edit a migration that has already been released.
- Comments explain a non-obvious *why*. Code that restates itself in a comment will be asked to drop it.

CI runs all of the above on every pull request.

## Commit messages

Commits and PR titles follow [Conventional Commits](https://www.conventionalcommits.org), e.g.
`fix(scraper): handle missing footer timestamp`. The `commit-msg` hook checks this locally. The allowed types and
scopes are listed in [CLAUDE.md](CLAUDE.md#commits). The changelog is generated from these messages.

## Scraping politely, and the data

The scraper reads a public page on a small exchange's website. Keep the default interval (5 minutes) or longer,
and don't add features that send many requests in a short time.

MSE market data is copyrighted and licensed for personal, non-commercial use (see the README, "Data and terms
of use"). Don't commit scraped data, database dumps or copies of MSE pages. Test fixtures must use made-up data.

## Reporting a bug

Please include what you expected, what happened, and the relevant lines from `docker compose logs app`.
If the scraper broke because the MSE page changed, describe the new markup (tag and class names). Don't paste
the full page.
