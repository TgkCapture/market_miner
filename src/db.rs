use chrono::{DateTime, NaiveDate, Utc};
use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::market::{MarketSnapshot, MarketStatus, Quote};
use crate::portfolio::{NewTrade, Side, Trade};
use crate::stats::DailyClose;

pub async fn connect(database_url: &str) -> sqlx::Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(10)
        .connect(database_url)
        .await
}

pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!("./migrations").run(pool).await
}

/// Idempotent: quotes already stored for a security and `as_of` are skipped. Returns the number inserted.
pub async fn save_snapshot(pool: &PgPool, snapshot: &MarketSnapshot) -> sqlx::Result<u64> {
    let mut tx = pool.begin().await?;
    let mut inserted = 0;
    for quote in &snapshot.quotes {
        let security_id: i64 = sqlx::query_scalar(
            "INSERT INTO securities (symbol, isin) VALUES ($1, $2)
             ON CONFLICT (symbol) DO UPDATE SET isin = COALESCE(EXCLUDED.isin, securities.isin)
             RETURNING id",
        )
        .bind(&quote.symbol)
        .bind(&quote.isin)
        .fetch_one(&mut *tx)
        .await?;

        inserted += sqlx::query(
            "INSERT INTO quotes (security_id, as_of, open_price, close_price, volume, turnover)
             VALUES ($1, $2, $3, $4, $5, $6)
             ON CONFLICT (security_id, as_of) DO NOTHING",
        )
        .bind(security_id)
        .bind(snapshot.as_of)
        .bind(quote.open)
        .bind(quote.close)
        .bind(quote.volume)
        .bind(quote.turnover)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    }
    tx.commit().await?;
    Ok(inserted)
}

#[derive(sqlx::FromRow)]
struct QuoteRow {
    symbol: String,
    isin: Option<String>,
    as_of: DateTime<Utc>,
    open_price: f64,
    close_price: f64,
    volume: f64,
    turnover: f64,
}

impl QuoteRow {
    fn into_quote(self) -> Quote {
        Quote::new(
            self.symbol,
            self.isin,
            self.open_price,
            self.close_price,
            self.volume,
            self.turnover,
        )
    }
}

/// Each security's latest quote, so the API has data at startup before the first scrape finishes.
pub async fn latest_snapshot(pool: &PgPool) -> sqlx::Result<Option<MarketSnapshot>> {
    let rows: Vec<QuoteRow> = sqlx::query_as(
        "SELECT DISTINCT ON (s.id) s.symbol, s.isin, q.as_of, q.open_price, q.close_price, q.volume, q.turnover
         FROM securities s JOIN quotes q ON q.security_id = s.id
         ORDER BY s.id, q.as_of DESC",
    )
    .fetch_all(pool)
    .await?;

    let Some(as_of) = rows.iter().map(|r| r.as_of).max() else {
        return Ok(None);
    };
    let mut quotes: Vec<Quote> = rows.into_iter().map(QuoteRow::into_quote).collect();
    quotes.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    Ok(Some(MarketSnapshot {
        as_of,
        status: MarketStatus::Unknown,
        quotes,
    }))
}

#[derive(Debug, Clone, PartialEq, Serialize, sqlx::FromRow)]
pub struct Security {
    pub symbol: String,
    pub isin: Option<String>,
    pub first_seen: Option<DateTime<Utc>>,
    pub last_seen: Option<DateTime<Utc>>,
    pub data_points: i64,
}

pub async fn list_securities(pool: &PgPool) -> sqlx::Result<Vec<Security>> {
    sqlx::query_as(
        "SELECT s.symbol, s.isin, MIN(q.as_of) AS first_seen, MAX(q.as_of) AS last_seen,
                COUNT(q.id) AS data_points
         FROM securities s LEFT JOIN quotes q ON q.security_id = s.id
         GROUP BY s.id ORDER BY s.symbol",
    )
    .fetch_all(pool)
    .await
}

pub async fn find_security(pool: &PgPool, symbol: &str) -> sqlx::Result<Option<Security>> {
    sqlx::query_as(
        "SELECT s.symbol, s.isin, MIN(q.as_of) AS first_seen, MAX(q.as_of) AS last_seen,
                COUNT(q.id) AS data_points
         FROM securities s LEFT JOIN quotes q ON q.security_id = s.id
         WHERE s.symbol = UPPER($1)
         GROUP BY s.id",
    )
    .bind(symbol)
    .fetch_optional(pool)
    .await
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryPoint {
    pub as_of: DateTime<Utc>,
    pub open: f64,
    pub close: f64,
    pub change: f64,
    pub change_pct: f64,
    pub volume: f64,
    pub turnover: f64,
}

/// The newest `limit` points in the range, returned oldest first.
pub async fn history(
    pool: &PgPool,
    symbol: &str,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    limit: i64,
) -> sqlx::Result<Vec<HistoryPoint>> {
    let rows: Vec<QuoteRow> = sqlx::query_as(
        "SELECT * FROM (
             SELECT s.symbol, s.isin, q.as_of, q.open_price, q.close_price, q.volume, q.turnover
             FROM quotes q JOIN securities s ON s.id = q.security_id
             WHERE s.symbol = UPPER($1)
               AND ($2::timestamptz IS NULL OR q.as_of >= $2)
               AND ($3::timestamptz IS NULL OR q.as_of <= $3)
             ORDER BY q.as_of DESC
             LIMIT $4
         ) recent ORDER BY as_of ASC",
    )
    .bind(symbol)
    .bind(from)
    .bind(to)
    .bind(limit)
    .fetch_all(pool)
    .await?;

    Ok(rows
        .into_iter()
        .map(|row| {
            let as_of = row.as_of;
            let q = row.into_quote();
            HistoryPoint {
                as_of,
                open: q.open,
                close: q.close,
                change: q.change,
                change_pct: q.change_pct,
                volume: q.volume,
                turnover: q.turnover,
            }
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct DailyRow {
    symbol: String,
    day: NaiveDate,
    close_price: f64,
    volume: f64,
    turnover: f64,
}

/// A session is a Malawi calendar day (UTC+2, no DST); its last snapshot is the day's close.
pub async fn daily_series(
    pool: &PgPool,
    symbol: Option<&str>,
) -> sqlx::Result<Vec<(String, Vec<DailyClose>)>> {
    let rows: Vec<DailyRow> = sqlx::query_as(
        "SELECT symbol, day, close_price, volume, turnover FROM (
             SELECT DISTINCT ON (q.security_id, (q.as_of AT TIME ZONE 'UTC' + INTERVAL '2 hours')::date)
                    s.symbol, (q.as_of AT TIME ZONE 'UTC' + INTERVAL '2 hours')::date AS day,
                    q.close_price, q.volume, q.turnover
             FROM quotes q JOIN securities s ON s.id = q.security_id
             WHERE ($1::text IS NULL OR s.symbol = UPPER($1))
             ORDER BY q.security_id, (q.as_of AT TIME ZONE 'UTC' + INTERVAL '2 hours')::date, q.as_of DESC
         ) daily ORDER BY symbol, day",
    )
    .bind(symbol)
    .fetch_all(pool)
    .await?;

    let mut grouped: Vec<(String, Vec<DailyClose>)> = Vec::new();
    for row in rows {
        let day = DailyClose {
            date: row.day,
            close: row.close_price,
            volume: row.volume,
            turnover: row.turnover,
        };
        match grouped.last_mut() {
            Some((symbol, days)) if *symbol == row.symbol => days.push(day),
            _ => grouped.push((row.symbol, vec![day])),
        }
    }
    Ok(grouped)
}

#[derive(sqlx::FromRow)]
struct TradeRow {
    id: i64,
    symbol: String,
    side: String,
    trade_date: NaiveDate,
    quantity: i64,
    price: f64,
    fees: f64,
    note: Option<String>,
    created_at: DateTime<Utc>,
}

impl TryFrom<TradeRow> for Trade {
    type Error = sqlx::Error;

    fn try_from(row: TradeRow) -> sqlx::Result<Trade> {
        let side = match row.side.as_str() {
            "buy" => Side::Buy,
            "sell" => Side::Sell,
            other => {
                return Err(sqlx::Error::Decode(
                    format!("unknown trade side {other:?}").into(),
                ));
            }
        };
        Ok(Trade {
            id: row.id,
            symbol: row.symbol,
            side,
            trade_date: row.trade_date,
            quantity: row.quantity,
            price: row.price,
            fees: row.fees,
            note: row.note,
            created_at: row.created_at,
        })
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Buy => "buy",
        Side::Sell => "sell",
    }
}

const TRADE_SELECT: &str = "SELECT t.id, s.symbol, t.side, t.trade_date, t.quantity,
        t.price::float8 AS price, t.fees::float8 AS fees, t.note, t.created_at
     FROM trades t JOIN securities s ON s.id = t.security_id";

fn into_trades(rows: Vec<TradeRow>) -> sqlx::Result<Vec<Trade>> {
    rows.into_iter().map(Trade::try_from).collect()
}

/// Newest first.
pub async fn list_trades(pool: &PgPool, symbol: Option<&str>) -> sqlx::Result<Vec<Trade>> {
    let rows = sqlx::query_as(&format!(
        "{TRADE_SELECT} WHERE $1::text IS NULL OR s.symbol = UPPER($1)
         ORDER BY t.trade_date DESC, t.id DESC"
    ))
    .bind(symbol)
    .fetch_all(pool)
    .await?;
    into_trades(rows)
}

/// Each symbol's trades in the order they apply: by trade date, then as entered.
pub async fn ledger(pool: &PgPool) -> sqlx::Result<Vec<Trade>> {
    let rows = sqlx::query_as(&format!(
        "{TRADE_SELECT} ORDER BY s.symbol, t.trade_date, t.id"
    ))
    .fetch_all(pool)
    .await?;
    into_trades(rows)
}

async fn security_ledger(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    security_id: i64,
) -> sqlx::Result<Vec<Trade>> {
    let rows = sqlx::query_as(&format!(
        "{TRADE_SELECT} WHERE t.security_id = $1 ORDER BY t.trade_date, t.id"
    ))
    .bind(security_id)
    .fetch_all(&mut **tx)
    .await?;
    into_trades(rows)
}

/// Writers take turns, so two changes can't each pass `check` against a ledger missing the other.
async fn lock_trades(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> sqlx::Result<()> {
    sqlx::query("LOCK TABLE trades IN SHARE ROW EXCLUSIVE MODE")
        .execute(&mut **tx)
        .await
        .map(drop)
}

/// Commits only if `check` accepts the security's ledger with the trade in it. `Ok(None)` means
/// the symbol is unknown.
pub async fn add_trade<E: From<sqlx::Error>>(
    pool: &PgPool,
    trade: &NewTrade,
    check: impl FnOnce(&[Trade]) -> Result<(), E>,
) -> Result<Option<Trade>, E> {
    let mut tx = pool.begin().await?;
    lock_trades(&mut tx).await?;
    let inserted: Option<(i64, i64)> = sqlx::query_as(
        "INSERT INTO trades (security_id, side, trade_date, quantity, price, fees, note)
         SELECT s.id, $2, $3, $4, $5, $6, $7 FROM securities s WHERE s.symbol = UPPER($1)
         RETURNING id, security_id",
    )
    .bind(&trade.symbol)
    .bind(side_name(trade.side))
    .bind(trade.trade_date)
    .bind(trade.quantity)
    .bind(trade.price)
    .bind(trade.fees)
    .bind(&trade.note)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, security_id)) = inserted else {
        return Ok(None);
    };
    let ledger = security_ledger(&mut tx, security_id).await?;
    check(&ledger)?;
    let stored = ledger
        .into_iter()
        .find(|t| t.id == id)
        .ok_or(sqlx::Error::RowNotFound)?;
    tx.commit().await?;
    Ok(Some(stored))
}

/// Commits only if `check` accepts the security's ledger without the trade. `Ok(false)` means
/// there was no such trade.
pub async fn delete_trade<E: From<sqlx::Error>>(
    pool: &PgPool,
    id: i64,
    check: impl FnOnce(&[Trade]) -> Result<(), E>,
) -> Result<bool, E> {
    let mut tx = pool.begin().await?;
    lock_trades(&mut tx).await?;
    let security_id: Option<i64> =
        sqlx::query_scalar("DELETE FROM trades WHERE id = $1 RETURNING security_id")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(security_id) = security_id else {
        return Ok(false);
    };
    check(&security_ledger(&mut tx, security_id).await?)?;
    tx.commit().await?;
    Ok(true)
}

/// For held securities missing from the live snapshot, e.g. suspended ones.
pub async fn latest_quotes(
    pool: &PgPool,
    symbols: &[String],
) -> sqlx::Result<Vec<(DateTime<Utc>, Quote)>> {
    let rows: Vec<QuoteRow> = sqlx::query_as(
        "SELECT DISTINCT ON (s.id) s.symbol, s.isin, q.as_of, q.open_price, q.close_price, q.volume, q.turnover
         FROM securities s JOIN quotes q ON q.security_id = s.id
         WHERE s.symbol = ANY($1)
         ORDER BY s.id, q.as_of DESC",
    )
    .bind(symbols)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.as_of, r.into_quote()))
        .collect())
}

pub async fn watchlist(pool: &PgPool) -> sqlx::Result<Vec<(String, DateTime<Utc>)>> {
    sqlx::query_as(
        "SELECT s.symbol, w.added_at FROM watchlist w JOIN securities s ON s.id = w.security_id
         ORDER BY s.symbol",
    )
    .fetch_all(pool)
    .await
}

/// Returns false when the symbol is unknown. Watching twice is harmless.
pub async fn watch(pool: &PgPool, symbol: &str) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "WITH s AS (SELECT id FROM securities WHERE symbol = UPPER($1)),
              added AS (INSERT INTO watchlist (security_id) SELECT id FROM s ON CONFLICT DO NOTHING)
         SELECT EXISTS (SELECT 1 FROM s)",
    )
    .bind(symbol)
    .fetch_one(pool)
    .await
}

pub async fn unwatch(pool: &PgPool, symbol: &str) -> sqlx::Result<()> {
    sqlx::query(
        "DELETE FROM watchlist w USING securities s
         WHERE w.security_id = s.id AND s.symbol = UPPER($1)",
    )
    .bind(symbol)
    .execute(pool)
    .await
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn snapshot(day: u32, quotes: Vec<Quote>) -> MarketSnapshot {
        MarketSnapshot {
            as_of: Utc.with_ymd_and_hms(2026, 11, day, 13, 0, 0).unwrap(),
            status: MarketStatus::Closed,
            quotes,
        }
    }

    fn quote(symbol: &str, open: f64, close: f64) -> Quote {
        Quote::new(
            symbol,
            Some(format!("MW{symbol}")),
            open,
            close,
            100.0,
            1000.0,
        )
    }

    #[sqlx::test]
    async fn saving_twice_does_not_duplicate(pool: PgPool) {
        let snap = snapshot(
            20,
            vec![quote("AIRTEL", 100.0, 101.0), quote("TNM", 20.0, 19.5)],
        );
        assert_eq!(save_snapshot(&pool, &snap).await.unwrap(), 2);
        assert_eq!(save_snapshot(&pool, &snap).await.unwrap(), 0);

        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM quotes")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    #[sqlx::test]
    async fn latest_snapshot_uses_newest_quote_per_security(pool: PgPool) {
        assert_eq!(latest_snapshot(&pool).await.unwrap(), None);

        save_snapshot(
            &pool,
            &snapshot(
                19,
                vec![quote("AIRTEL", 99.0, 100.0), quote("TNM", 20.0, 20.0)],
            ),
        )
        .await
        .unwrap();
        save_snapshot(&pool, &snapshot(20, vec![quote("AIRTEL", 100.0, 101.0)]))
            .await
            .unwrap();

        let latest = latest_snapshot(&pool).await.unwrap().unwrap();
        assert_eq!(latest.as_of, snapshot(20, vec![]).as_of);
        let airtel = latest.quotes.iter().find(|q| q.symbol == "AIRTEL").unwrap();
        assert_eq!(airtel.close, 101.0);
        assert!(
            latest.quotes.iter().any(|q| q.symbol == "TNM"),
            "securities that didn't trade keep their last quote"
        );
    }

    #[sqlx::test]
    async fn history_is_filtered_limited_and_ascending(pool: PgPool) {
        for day in 16..=20 {
            save_snapshot(
                &pool,
                &snapshot(day, vec![quote("NBM", 100.0, 100.0 + day as f64)]),
            )
            .await
            .unwrap();
        }

        let all = history(&pool, "nbm", None, None, 100).await.unwrap();
        assert_eq!(
            all.iter().map(|p| p.close).collect::<Vec<_>>(),
            [116.0, 117.0, 118.0, 119.0, 120.0]
        );

        let last_two = history(&pool, "NBM", None, None, 2).await.unwrap();
        assert_eq!(
            last_two.iter().map(|p| p.close).collect::<Vec<_>>(),
            [119.0, 120.0]
        );

        let from = snapshot(18, vec![]).as_of;
        let ranged = history(&pool, "NBM", Some(from), None, 100).await.unwrap();
        assert_eq!(ranged.len(), 3);

        assert!(
            history(&pool, "NOPE", None, None, 100)
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[sqlx::test]
    async fn lists_and_finds_securities(pool: PgPool) {
        save_snapshot(
            &pool,
            &snapshot(19, vec![quote("TNM", 1.0, 1.0), quote("AIRTEL", 1.0, 1.0)]),
        )
        .await
        .unwrap();
        save_snapshot(&pool, &snapshot(20, vec![quote("TNM", 1.0, 1.0)]))
            .await
            .unwrap();

        let list = list_securities(&pool).await.unwrap();
        assert_eq!(
            list.iter().map(|s| s.symbol.as_str()).collect::<Vec<_>>(),
            ["AIRTEL", "TNM"]
        );
        assert_eq!(list[1].data_points, 2);

        let tnm = find_security(&pool, "tnm").await.unwrap().unwrap();
        assert_eq!(tnm.isin.as_deref(), Some("MWTNM"));
        assert!(find_security(&pool, "NOPE").await.unwrap().is_none());
    }

    #[sqlx::test]
    async fn daily_series_keeps_last_snapshot_of_each_malawi_day(pool: PgPool) {
        let at = |d, h, m, close| MarketSnapshot {
            as_of: Utc.with_ymd_and_hms(2026, 11, d, h, m, 0).unwrap(),
            status: MarketStatus::Closed,
            quotes: vec![quote("NBM", 100.0, close), quote("TNM", 20.0, close / 5.0)],
        };
        for snap in [
            at(19, 8, 0, 101.0),
            at(19, 13, 0, 102.0),
            at(19, 22, 30, 103.0),
        ] {
            save_snapshot(&pool, &snap).await.unwrap();
        }

        let all = daily_series(&pool, None).await.unwrap();
        assert_eq!(
            all.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
            ["NBM", "TNM"]
        );
        let nbm = &all[0].1;
        assert_eq!(
            nbm.iter()
                .map(|d| (d.date.to_string(), d.close))
                .collect::<Vec<_>>(),
            [("2026-11-19".into(), 102.0), ("2026-11-20".into(), 103.0)],
            "22:30 UTC is already the next day in Malawi"
        );

        let one = daily_series(&pool, Some("tnm")).await.unwrap();
        assert_eq!(one.len(), 1);
        assert_eq!(one[0].0, "TNM");
        assert!(daily_series(&pool, Some("NOPE")).await.unwrap().is_empty());
    }

    fn new_trade(side: Side, day: u32, quantity: i64, price: f64) -> NewTrade {
        NewTrade {
            symbol: "ALFA".into(),
            side,
            trade_date: NaiveDate::from_ymd_opt(2026, 11, day).unwrap(),
            quantity,
            price,
            fees: 0.0,
            note: None,
        }
    }

    fn accept(_: &[Trade]) -> Result<(), sqlx::Error> {
        Ok(())
    }

    async fn trade_count(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM trades")
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[sqlx::test]
    async fn trades_read_back_exactly_in_ledger_order(pool: PgPool) {
        save_snapshot(&pool, &snapshot(20, vec![quote("ALFA", 100.0, 101.0)]))
            .await
            .unwrap();
        let later = add_trade(&pool, &new_trade(Side::Buy, 12, 10, 123.45), accept)
            .await
            .unwrap()
            .unwrap();
        let earlier = add_trade(&pool, &new_trade(Side::Buy, 11, 10, 1.23456), accept)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(later.price, 123.45);
        assert_eq!(earlier.price, 1.2346);

        let ids: Vec<i64> = ledger(&pool).await.unwrap().iter().map(|t| t.id).collect();
        assert_eq!(ids, [earlier.id, later.id]);
        let newest: Vec<i64> = list_trades(&pool, Some("alfa"))
            .await
            .unwrap()
            .iter()
            .map(|t| t.id)
            .collect();
        assert_eq!(newest, [later.id, earlier.id]);
    }

    #[sqlx::test]
    async fn a_rejected_change_is_rolled_back(pool: PgPool) {
        save_snapshot(&pool, &snapshot(20, vec![quote("ALFA", 100.0, 101.0)]))
            .await
            .unwrap();
        let reject = |_: &[Trade]| Err(sqlx::Error::RowNotFound);
        assert!(
            add_trade(&pool, &new_trade(Side::Buy, 12, 10, 1.0), reject)
                .await
                .is_err()
        );
        assert_eq!(trade_count(&pool).await, 0);

        let kept = add_trade(&pool, &new_trade(Side::Buy, 12, 10, 1.0), accept)
            .await
            .unwrap()
            .unwrap();
        assert!(delete_trade(&pool, kept.id, reject).await.is_err());
        assert_eq!(trade_count(&pool).await, 1);
        assert!(!delete_trade(&pool, kept.id + 1, accept).await.unwrap());
        assert!(delete_trade(&pool, kept.id, accept).await.unwrap());
        assert_eq!(trade_count(&pool).await, 0);
    }

    #[sqlx::test]
    async fn trades_need_a_known_symbol(pool: PgPool) {
        let added = add_trade(&pool, &new_trade(Side::Buy, 12, 10, 1.0), accept).await;
        assert!(added.unwrap().is_none());
    }

    #[sqlx::test]
    async fn watchlist_adds_and_removes(pool: PgPool) {
        save_snapshot(&pool, &snapshot(20, vec![quote("ALFA", 100.0, 101.0)]))
            .await
            .unwrap();
        assert!(!watch(&pool, "NOPE").await.unwrap());
        assert!(watch(&pool, "alfa").await.unwrap());
        assert!(watch(&pool, "ALFA").await.unwrap());
        let watched: Vec<String> = watchlist(&pool)
            .await
            .unwrap()
            .into_iter()
            .map(|(s, _)| s)
            .collect();
        assert_eq!(watched, ["ALFA"]);
        unwatch(&pool, "alfa").await.unwrap();
        assert!(watchlist(&pool).await.unwrap().is_empty());
    }

    #[sqlx::test]
    async fn latest_quotes_of_chosen_symbols(pool: PgPool) {
        for day in [19, 20] {
            save_snapshot(
                &pool,
                &snapshot(
                    day,
                    vec![
                        quote("ALFA", 100.0, f64::from(day)),
                        quote("BETA", 1.0, 2.0),
                    ],
                ),
            )
            .await
            .unwrap();
        }
        let quotes = latest_quotes(&pool, &["ALFA".into()]).await.unwrap();
        assert_eq!(quotes.len(), 1);
        assert_eq!(quotes[0].1.close, 20.0);
    }
}
