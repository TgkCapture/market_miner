# Market Miner

Live prices and price history for the **Malawi Stock Exchange (MSE) mainboard**.

Market Miner scrapes the public MSE mainboard page on a schedule, stores every published price snapshot in
Postgres, and serves the data through a JSON API, a live update stream and a web dashboard.

- **Scraper**: reads the exchange's "stats as at" time, so re-scraping an unchanged page never stores duplicates.
- **History**: one row per security per published snapshot, ready for charts.
- **API**: latest board, top movers, per-security details and history.
- **Live**: Server-Sent Events push each new snapshot to connected clients.
- **Dashboard**: market overview, movers, sortable board and per-stock charts, in light and dark themes.

> Market Miner is not affiliated with the Malawi Stock Exchange and is not investment advice.
> Read [Data and terms of use](#data-and-terms-of-use) before running it.

## Data and terms of use

This repository contains **code only**. It ships no market data. When you run it, it reads prices from the MSE
website, and that data is copyright of the Malawi Stock Exchange and covered by the
[website's terms](https://mse.co.mw). In summary, those terms say:

- Access to and use of the website and its data is for **personal and non-commercial use only**.
- The data may not be copied, republished or redistributed for any commercial purpose or for profit.
  Anyone who wants to use it commercially must first contact the Exchange and sign a data agreement.
- The data is provided "as is", with no guarantee of accuracy, timeliness or completeness.

**You are responsible for how you use the data.** In practice:

- Running Market Miner for yourself is the intended use.
- **Don't** run a public instance, or publish the database or exports of it, without permission from the MSE.
- **Don't** commit scraped data or copies of MSE pages to this repository. Test fixtures are synthetic.
- Keep the default scrape interval (5 minutes) or longer, so the load on the MSE website stays negligible.

This summary is not legal advice. The terms on the MSE website take precedence.

## Quick start

You need [Docker](https://docs.docker.com/get-docker/).

```sh
cp .env.example .env    # optional; defaults work out of the box
docker compose up -d --build
```

Open <http://localhost:8080>. The first scrape runs at startup, so data appears within a few seconds.

Stop it with `docker compose down` (add `-v` to delete the stored data too).

## How it works

```
mse.co.mw ──scrape every 5 min──▶ parser ──▶ Postgres (securities, quotes)
                                     │
                                     └──▶ in-memory snapshot ──▶ /api/* and /api/stream ──▶ dashboard
```

| Path | What's there |
|---|---|
| [`src/scraper/parse.rs`](src/scraper/parse.rs) | HTML → snapshot. Pure functions, tested against a synthetic fixture |
| [`src/scraper/job.rs`](src/scraper/job.rs) | The timed scrape → save → publish loop |
| [`src/db.rs`](src/db.rs) | All SQL. Schema in [`migrations/`](migrations) |
| [`src/api/`](src/api) | Axum routes and the SSE stream |
| [`src/market.rs`](src/market.rs) | Core types and calculations (change, movers) |
| [`src/portfolio.rs`](src/portfolio.rs) | Average-cost holdings and gains over the trade ledger |
| [`web/`](web) | React + TypeScript dashboard (Vite) |

**About the session clock:** it follows the MSE's published schedule (pre-open 09:00, open 09:30 to 14:30, closing
to 15:00, post-close to 17:00, Malawi time) and Malawi public holidays, with weekend holidays moved to the next
weekday. The MSE doesn't publish its holiday list, so the built-in holidays are an assumption: add closures such as
Eid al-Fitr with `MARKET_HOLIDAYS`, and reopen a holiday with `MARKET_TRADING_DAYS`. The scraper still checks once after
18:00 on every weekday, so a wrong holiday never loses a day's prices.

**About stats:** they use one close per trading day (the day's last snapshot, in Malawi time) and only the history
this instance has recorded. A return appears once the history reaches back far enough, so 1Y needs a year of data.
In the performance ranking, securities without enough history are listed under `insufficient_history`, and ones
with no price in the latest session (suspended or delisted) under `stale`.

**About "change":** on the MSE mainboard the *open* price is the previous session's close, and the site's own
"% Change" column often reads 0. Market Miner always calculates `change = close − open` itself.

## API

All responses are JSON. Errors look like `{"error": "..."}`.

| Endpoint | Description |
|---|---|
| `GET /api/health` | Service status and the last scrape result |
| `GET /api/market/latest` | Latest snapshot: every quote, plus totals, advancers/decliners and how many didn't trade |
| `GET /api/market/movers?limit=5` | Top gainers, losers and most traded |
| `GET /api/market/performance?period=1m` | Every security ranked by return over `1w`, `1m`, `3m`, `ytd`, `1y` or `all` |
| `GET /api/market/session` | Session phase (pre-open, open, closing, post-close, closed), why the market is closed, the next open, the day's schedule, whether the data is behind, and whether the exchange's own status disagrees with the calendar |
| `GET /api/securities` | All securities with first/last seen and data point counts |
| `GET /api/securities/{symbol}` | One security and its latest quote |
| `GET /api/securities/{symbol}/history?from=&to=&limit=` | Price history, oldest first. `from`/`to` are RFC 3339 timestamps |
| `GET /api/securities/{symbol}/stats` | Returns per period, 52-week and all-time high/low, average volume and sessions traded over the last 20 sessions |
| `GET /api/portfolio` | Holdings valued at the latest prices: average cost, market value, unrealised and realised gain, today's change and weight, plus totals and closed positions |
| `GET /api/portfolio/trades?symbol=` | The trade ledger, newest first |
| `POST /api/portfolio/trades` | Record a trade: `{"symbol", "side": "buy"\|"sell", "trade_date", "quantity", "price", "fees", "note"}`. Needs write access. A sell that would take a holding below zero, at its date, is refused with 409 |
| `DELETE /api/portfolio/trades/{id}` | Remove a trade, unless a later sell depends on it (409). Needs write access |
| `GET /api/watchlist` | Watched securities with their latest quote |
| `PUT /api/watchlist/{symbol}` | Watch a security. Needs write access |
| `DELETE /api/watchlist/{symbol}` | Stop watching a security. Needs write access |
| `GET /api/stream` | Server-Sent Events. Each `market` event carries the same JSON as `/api/market/latest` |

Example:

```sh
curl localhost:8080/api/market/movers?limit=3
```

### Watchlist and portfolio

The portfolio is a ledger of your trades. Holdings use average cost: buy fees add to the cost, sell fees come out of
the proceeds, and selling a holding out resets its average. Trades on the same date apply in the order you entered
them. Today's change is the gain during the latest session: shares bought or sold that day count from their trade
price, and the total includes positions sold out that day. A holding without a price in the latest session (a
suspended security, say) is valued at its last recorded close, without a day change.

Both are private to your instance and stored in its database.

- **Reading** is open to anyone who can reach the server at `localhost` or an IP address. Under a host name
  (`http://nas.lan:8080`) it also needs the token, because that is how a DNS-rebinding web page would arrive.
- **Changing without `PORTFOLIO_TOKEN`:** only requests from this machine, addressed to `localhost` or a loopback IP
  and not sent on behalf of another website, are accepted. Under Docker no request comes from the server's own
  machine, so set a token there.
- **Changing with `PORTFOLIO_TOKEN`:** every change must send `Authorization: Bearer <token>`. The dashboard asks for
  it once and keeps it in the browser.

Set a token before putting anything in front of the server: a reverse proxy, tunnel or port forward on the same
machine makes every request look local. The token guards changes, and reads only under a host name, so a proxy
must pass the original `Host` on (nginx: `proxy_set_header Host $host;`), or anyone who can reach it can read
your portfolio. Don't expose the port to the internet: reads by address are open, and the token travels in plain
text over HTTP.

## Configuration

Set in `.env` (see [`.env.example`](.env.example)) or the environment.

| Variable | Default | Description |
|---|---|---|
| `DATABASE_URL` | *(required)* | Postgres connection string. Docker Compose sets it for you |
| `BIND_ADDR` | `0.0.0.0:8080` | Address the server listens on |
| `SCRAPE_INTERVAL_SECS` | `300` | Seconds between scrapes, from 300 to 3600. The minimum keeps the load on the MSE site negligible |
| `SCRAPER_ENABLED` | `true` | Set to `false` to serve the API without scraping |
| `SCRAPE_SCHEDULE` | `market` | `market` scrapes from 09:00 to 18:00 Malawi time on trading days, plus one check at 18:00 on other weekdays. `always` scrapes every interval |
| `MARKET_HOLIDAYS` | *(none)* | Extra closures, comma-separated `YYYY-MM-DD[:Name]`. Use it for Eid al-Fitr, which is announced each year |
| `MARKET_TRADING_DAYS` | *(none)* | Comma-separated weekdays on which the MSE trades despite a built-in public holiday |
| `PORTFOLIO_TOKEN` | *(none)* | Secret, at least 16 characters, needed to change the watchlist or portfolio. Without it, changes are accepted only from this machine, and never under Docker. See [Watchlist and portfolio](#watchlist-and-portfolio) |
| `MSE_URL` | `https://mse.co.mw/market/mainboard` | Page to scrape |
| `STATIC_DIR` | `web/dist` | Built dashboard to serve at `/` |
| `RUST_LOG` | `market_miner=info,tower_http=info` | Log filter |
| `APP_PORT`, `DB_PORT` | `8080`, `5433` | Host ports used by Docker Compose |

## Development

### Server (Rust)

With Rust installed:

```sh
docker compose up -d db                 # Postgres on localhost:5433
cp .env.example .env
cargo run
cargo test                              # needs the database for the DB and API tests
```

Without Rust installed, run the same checks CI runs inside a container:

```sh
docker compose --profile dev run --rm test   # fmt, clippy and tests
```

### Dashboard

```sh
cd web
npm install
npm run dev        # http://localhost:5173, proxies /api to localhost:8080
npm test
```

### Tests

- **Parser**: runs against [`tests/fixtures/mainboard.html`](tests/fixtures/mainboard.html), which copies the
  real page's markup with made-up symbols and numbers. If MSE changes its layout, update the fixture's markup
  and the parser together, and keep the data fake.
- **Database and API**: use `#[sqlx::test]`, which creates a throwaway database for each test from `DATABASE_URL`.
- **Dashboard**: Vitest and Testing Library.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
