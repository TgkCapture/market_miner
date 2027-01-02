use std::collections::{BTreeMap, HashMap};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::calendar::local_date;
use crate::market::round;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trade {
    pub id: i64,
    pub symbol: String,
    pub side: Side,
    pub trade_date: NaiveDate,
    pub quantity: i64,
    pub price: f64,
    pub fees: f64,
    pub note: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Position {
    pub quantity: i64,
    pub cost: f64,
    pub realised: f64,
    pub fees: f64,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("selling {sold} {symbol} on {date} would exceed the {held} held then")]
pub struct Oversold {
    pub symbol: String,
    pub date: NaiveDate,
    pub held: i64,
    pub sold: i64,
}

/// Average cost: buy fees go into the cost, sell fees come out of the proceeds. Trades must be
/// one symbol's, in ledger order.
pub fn position<'a>(trades: impl IntoIterator<Item = &'a Trade>) -> Result<Position, Oversold> {
    let mut p = Position::default();
    for t in trades {
        let amount = t.quantity as f64 * t.price;
        match t.side {
            Side::Buy => {
                p.quantity += t.quantity;
                p.cost += amount + t.fees;
            }
            Side::Sell => {
                if t.quantity > p.quantity {
                    return Err(Oversold {
                        symbol: t.symbol.clone(),
                        date: t.trade_date,
                        held: p.quantity,
                        sold: t.quantity,
                    });
                }
                let removed = p.cost * t.quantity as f64 / p.quantity as f64;
                p.realised += amount - t.fees - removed;
                p.quantity -= t.quantity;
                // Zero exactly, so float residue can't leak into the next position's average.
                p.cost = if p.quantity == 0 {
                    0.0
                } else {
                    p.cost - removed
                };
            }
        }
        p.fees += t.fees;
    }
    Ok(p)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    pub close: f64,
    /// None when the price isn't from the latest session, so it says nothing about today.
    pub change: Option<f64>,
    pub as_of: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Holding {
    pub symbol: String,
    pub quantity: i64,
    pub avg_cost: f64,
    pub cost: f64,
    pub price: Option<f64>,
    pub price_as_of: Option<DateTime<Utc>>,
    pub market_value: Option<f64>,
    pub unrealised: Option<f64>,
    pub unrealised_pct: Option<f64>,
    pub day_change: Option<f64>,
    pub weight_pct: Option<f64>,
    pub realised: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClosedPosition {
    pub symbol: String,
    pub realised: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    pub cost: f64,
    pub market_value: f64,
    pub unrealised: f64,
    pub unrealised_pct: Option<f64>,
    pub realised: f64,
    pub day_change: f64,
    pub day_change_pct: Option<f64>,
    pub fees: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Portfolio {
    pub as_of: Option<DateTime<Utc>>,
    pub holdings: Vec<Holding>,
    pub closed: Vec<ClosedPosition>,
    pub totals: Totals,
}

fn pct(part: f64, whole: f64) -> Option<f64> {
    (whole > 0.0).then(|| round(part / whole * 100.0, 2))
}

struct SessionChange {
    change: f64,
    base: f64,
}

/// The holding's gain during the price's session: what it was worth at the close, plus what was
/// sold that day, less what it was worth at the open and what was bought that day. Trades dated
/// after the session don't count, because the price says nothing about them yet.
fn session_change(trades: &[&Trade], quantity: i64, price: &Price) -> Option<SessionChange> {
    let change = price.change?;
    let session = local_date(price.as_of);
    let open = price.close - change;
    let mut at_close = quantity;
    let mut bought = 0.0;
    let mut sold = 0.0;
    let mut at_open_delta = 0;
    for t in trades.iter().filter(|t| t.trade_date >= session) {
        let signed = if t.side == Side::Buy {
            t.quantity
        } else {
            -t.quantity
        };
        if t.trade_date > session {
            at_close -= signed;
            continue;
        }
        at_open_delta += signed;
        let amount = t.quantity as f64 * t.price;
        match t.side {
            Side::Buy => bought += amount,
            Side::Sell => sold += amount,
        }
    }
    let at_open = (at_close - at_open_delta) as f64;
    Some(SessionChange {
        change: at_close as f64 * price.close + sold - at_open * open - bought,
        base: at_open * open + bought,
    })
}

/// Trades of any symbols, each symbol's in ledger order.
pub fn value(trades: &[Trade], prices: &HashMap<String, Price>) -> Result<Portfolio, Oversold> {
    let mut by_symbol: BTreeMap<&str, Vec<&Trade>> = BTreeMap::new();
    for t in trades {
        by_symbol.entry(&t.symbol).or_default().push(t);
    }

    let mut holdings = Vec::new();
    let mut closed = Vec::new();
    let mut totals = Totals::default();
    let mut priced_cost = 0.0;
    let mut day_base = 0.0;
    for (symbol, trades) in by_symbol {
        let p = position(trades.iter().copied())?;
        totals.realised += p.realised;
        totals.fees += p.fees;
        let price = prices.get(symbol);
        let session = price.and_then(|pr| session_change(&trades, p.quantity, pr));
        if let Some(s) = &session {
            totals.day_change += s.change;
            day_base += s.base;
        }
        if p.quantity == 0 {
            closed.push(ClosedPosition {
                symbol: symbol.to_string(),
                realised: round(p.realised, 2),
            });
            continue;
        }
        totals.cost += p.cost;
        let market_value = price.map(|pr| p.quantity as f64 * pr.close);
        if let Some(mv) = market_value {
            totals.market_value += mv;
            totals.unrealised += mv - p.cost;
            priced_cost += p.cost;
        }
        holdings.push(Holding {
            symbol: symbol.to_string(),
            quantity: p.quantity,
            avg_cost: round(p.cost / p.quantity as f64, 4),
            cost: round(p.cost, 2),
            price: price.map(|pr| pr.close),
            price_as_of: price.map(|pr| pr.as_of),
            market_value: market_value.map(|mv| round(mv, 2)),
            unrealised: market_value.map(|mv| round(mv - p.cost, 2)),
            unrealised_pct: market_value.and_then(|mv| pct(mv - p.cost, p.cost)),
            day_change: session.map(|s| round(s.change, 2)),
            weight_pct: None,
            realised: round(p.realised, 2),
        });
    }

    for h in &mut holdings {
        h.weight_pct = h.market_value.and_then(|mv| pct(mv, totals.market_value));
    }
    holdings.sort_by(|a, b| {
        let mv = |h: &Holding| h.market_value.unwrap_or(f64::NEG_INFINITY);
        mv(b)
            .total_cmp(&mv(a))
            .then_with(|| a.symbol.cmp(&b.symbol))
    });

    totals.unrealised_pct = pct(totals.unrealised, priced_cost);
    totals.day_change_pct = pct(totals.day_change, day_base);
    totals.cost = round(totals.cost, 2);
    totals.market_value = round(totals.market_value, 2);
    totals.unrealised = round(totals.unrealised, 2);
    totals.realised = round(totals.realised, 2);
    totals.day_change = round(totals.day_change, 2);
    totals.fees = round(totals.fees, 2);

    Ok(Portfolio {
        as_of: holdings.iter().filter_map(|h| h.price_as_of).max(),
        holdings,
        closed,
        totals,
    })
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewTrade {
    pub symbol: String,
    pub side: Side,
    pub trade_date: NaiveDate,
    pub quantity: i64,
    pub price: f64,
    #[serde(default)]
    pub fees: f64,
    #[serde(default)]
    pub note: Option<String>,
}

pub const MAX_NOTE_CHARS: usize = 500;

pub fn validate(mut trade: NewTrade, today: NaiveDate) -> Result<NewTrade, String> {
    trade.symbol = trade.symbol.trim().to_uppercase();
    if trade.symbol.is_empty() {
        return Err("symbol is required".into());
    }
    if !(1..=100_000_000_000).contains(&trade.quantity) {
        return Err("quantity must be a whole number of shares above zero".into());
    }
    // The ledger stores prices to 4 decimal places, so a smaller price would be saved as zero.
    if !(trade.price.is_finite() && trade.price >= 0.0001 && trade.price < 1e9) {
        return Err("price must be from 0.0001 to below 1,000,000,000".into());
    }
    if !(trade.fees.is_finite() && trade.fees >= 0.0 && trade.fees < 1e12) {
        return Err("fees must be from 0 to below 1,000,000,000,000".into());
    }
    if trade.trade_date > today {
        return Err(format!("trade date {} is in the future", trade.trade_date));
    }
    trade.note = trade
        .note
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    if trade
        .note
        .as_ref()
        .is_some_and(|n| n.chars().count() > MAX_NOTE_CHARS)
    {
        return Err(format!("note is longer than {MAX_NOTE_CHARS} characters"));
    }
    Ok(trade)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 11, d).unwrap()
    }

    fn trade(
        id: i64,
        symbol: &str,
        side: Side,
        d: u32,
        quantity: i64,
        price: f64,
        fees: f64,
    ) -> Trade {
        Trade {
            id,
            symbol: symbol.into(),
            side,
            trade_date: date(d),
            quantity,
            price,
            fees,
            note: None,
            created_at: Utc::now(),
        }
    }

    fn buy(id: i64, d: u32, quantity: i64, price: f64, fees: f64) -> Trade {
        trade(id, "ALFA", Side::Buy, d, quantity, price, fees)
    }

    fn sell(id: i64, d: u32, quantity: i64, price: f64, fees: f64) -> Trade {
        trade(id, "ALFA", Side::Sell, d, quantity, price, fees)
    }

    fn price(close: f64, change: Option<f64>) -> Price {
        Price {
            close,
            change,
            as_of: "2026-11-20T13:00:00Z".parse().unwrap(),
        }
    }

    #[test]
    fn buy_fees_go_into_the_cost() {
        let p = position(&[buy(1, 2, 100, 10.0, 15.0)]).unwrap();
        assert_eq!((p.quantity, p.cost, p.fees), (100, 1015.0, 15.0));
    }

    #[test]
    fn buys_average_out() {
        let p = position(&[buy(1, 2, 100, 10.0, 0.0), buy(2, 3, 100, 20.0, 0.0)]).unwrap();
        assert_eq!((p.quantity, p.cost), (200, 3000.0));
    }

    #[test]
    fn a_sell_realises_against_the_average_and_keeps_it() {
        let p = position(&[
            buy(1, 2, 100, 10.0, 0.0),
            buy(2, 3, 100, 20.0, 0.0),
            sell(3, 4, 50, 30.0, 10.0),
        ])
        .unwrap();
        assert_eq!(p.quantity, 150);
        assert_eq!(p.cost, 2250.0);
        assert_eq!(p.realised, 50.0 * 30.0 - 10.0 - 750.0);
    }

    #[test]
    fn selling_out_resets_the_average() {
        let p = position(&[
            buy(1, 2, 3, 10.0, 0.1),
            sell(2, 3, 3, 11.0, 0.0),
            buy(3, 4, 10, 50.0, 0.0),
        ])
        .unwrap();
        assert_eq!((p.quantity, p.cost), (10, 500.0));
    }

    #[test]
    fn overselling_is_rejected() {
        let err = position(&[buy(1, 2, 10, 10.0, 0.0), sell(2, 3, 11, 10.0, 0.0)]).unwrap_err();
        assert_eq!(
            err,
            Oversold {
                symbol: "ALFA".into(),
                date: date(3),
                held: 10,
                sold: 11
            }
        );
    }

    #[test]
    fn a_back_dated_sell_is_checked_at_its_date() {
        let ledger = [sell(2, 1, 5, 10.0, 0.0), buy(1, 2, 10, 10.0, 0.0)];
        assert_eq!(position(&ledger).unwrap_err().held, 0);
    }

    #[test]
    fn values_holdings_at_the_latest_price() {
        let trades = [
            buy(1, 2, 100, 10.0, 0.0),
            trade(2, "BETA", Side::Buy, 2, 10, 100.0, 0.0),
        ];
        let prices = HashMap::from([
            ("ALFA".to_string(), price(12.0, Some(1.0))),
            ("BETA".to_string(), price(80.0, Some(-5.0))),
        ]);
        let p = value(&trades, &prices).unwrap();

        let alfa = &p.holdings[0];
        assert_eq!(alfa.symbol, "ALFA");
        assert_eq!(alfa.market_value, Some(1200.0));
        assert_eq!(alfa.unrealised, Some(200.0));
        assert_eq!(alfa.unrealised_pct, Some(20.0));
        assert_eq!(alfa.day_change, Some(100.0));
        assert_eq!(alfa.weight_pct, Some(60.0));
        assert_eq!(p.holdings[1].weight_pct, Some(40.0));

        assert_eq!(p.totals.market_value, 2000.0);
        assert_eq!(p.totals.unrealised, 0.0);
        assert_eq!(p.totals.day_change, 50.0);
        assert_eq!(p.totals.day_change_pct, Some(2.56));
    }

    #[test]
    fn an_unpriced_holding_is_left_out_of_the_totals() {
        let trades = [
            buy(1, 2, 100, 10.0, 0.0),
            trade(2, "BETA", Side::Buy, 2, 10, 100.0, 0.0),
        ];
        let prices = HashMap::from([("ALFA".to_string(), price(12.0, None))]);
        let p = value(&trades, &prices).unwrap();

        let beta = p.holdings.iter().find(|h| h.symbol == "BETA").unwrap();
        assert_eq!((beta.market_value, beta.weight_pct), (None, None));
        assert_eq!(p.holdings[0].day_change, None);
        assert_eq!(p.totals.cost, 2000.0);
        assert_eq!(p.totals.market_value, 1200.0);
        assert_eq!(p.totals.unrealised_pct, Some(20.0));
        assert_eq!(p.totals.day_change_pct, None);
    }

    #[test]
    fn closed_positions_keep_their_realised_gain() {
        let trades = [buy(1, 2, 10, 10.0, 0.0), sell(2, 3, 10, 15.0, 0.0)];
        let p = value(&trades, &HashMap::new()).unwrap();
        assert!(p.holdings.is_empty());
        assert_eq!(
            p.closed,
            [ClosedPosition {
                symbol: "ALFA".into(),
                realised: 50.0
            }]
        );
        assert_eq!(p.totals.realised, 50.0);
    }

    fn session_price() -> Price {
        price(101.5, Some(1.5))
    }

    fn day_change(trades: &[Trade]) -> Option<f64> {
        let prices = HashMap::from([("ALFA".to_string(), session_price())]);
        let p = value(trades, &prices).unwrap();
        p.holdings
            .first()
            .and_then(|h| h.day_change)
            .or(Some(p.totals.day_change))
    }

    #[test]
    fn shares_held_through_the_session_move_with_it() {
        assert_eq!(day_change(&[buy(1, 2, 100, 90.0, 0.0)]), Some(150.0));
    }

    #[test]
    fn shares_bought_in_the_session_count_from_their_price() {
        assert_eq!(day_change(&[buy(1, 20, 100, 110.0, 0.0)]), Some(-850.0));
    }

    #[test]
    fn shares_sold_in_the_session_count_to_their_price() {
        let trades = [buy(1, 2, 100, 90.0, 0.0), sell(2, 20, 40, 105.0, 0.0)];
        assert_eq!(day_change(&trades), Some(60.0 * 1.5 + 40.0 * 5.0));
        let sold_out = [buy(1, 2, 100, 90.0, 0.0), sell(2, 20, 100, 105.0, 0.0)];
        assert_eq!(day_change(&sold_out), Some(500.0));
    }

    #[test]
    fn trades_after_the_session_are_left_out() {
        let trades = [buy(1, 2, 100, 90.0, 0.0), buy(2, 21, 50, 120.0, 0.0)];
        assert_eq!(day_change(&trades), Some(150.0));
    }

    fn new_trade() -> NewTrade {
        NewTrade {
            symbol: " alfa ".into(),
            side: Side::Buy,
            trade_date: date(20),
            quantity: 100,
            price: 10.0,
            fees: 0.0,
            note: Some("  ".into()),
        }
    }

    #[test]
    fn validation_tidies_the_input() {
        let t = validate(new_trade(), date(20)).unwrap();
        assert_eq!((t.symbol.as_str(), t.note), ("ALFA", None));
    }

    #[test]
    fn validation_rejects_bad_trades() {
        let cases: [fn(&mut NewTrade); 8] = [
            |t| t.trade_date = date(21),
            |t| t.quantity = 0,
            |t| t.price = 0.0,
            |t| t.price = f64::NAN,
            |t| t.price = 0.00004,
            |t| t.price = 1e9,
            |t| t.fees = -1.0,
            |t| t.note = Some("x".repeat(MAX_NOTE_CHARS + 1)),
        ];
        for change in cases {
            let mut t = new_trade();
            change(&mut t);
            assert!(validate(t.clone(), date(20)).is_err(), "{t:?}");
        }
    }

    #[test]
    fn fractional_shares_are_rejected_when_parsing() {
        let body =
            r#"{"symbol":"ALFA","side":"buy","trade_date":"2026-11-20","quantity":1.5,"price":10}"#;
        assert!(serde_json::from_str::<NewTrade>(body).is_err());
    }
}
