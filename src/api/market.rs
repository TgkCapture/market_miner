use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::calendar::{self, MarketCalendar, Phase, PhaseWindow, SessionStatus};
use crate::db;
use crate::error::{ApiResult, AppError};
use crate::market::{MarketSnapshot, MarketStatus, Movers};
use crate::state::{AppState, ScrapeStatus};
use crate::stats::{self, Performance, Period};

#[derive(Serialize)]
pub struct Health {
    status: &'static str,
    version: &'static str,
    as_of: Option<DateTime<Utc>>,
    scrape: ScrapeStatus,
}

pub async fn health(State(state): State<AppState>) -> Json<Health> {
    Json(Health {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
        as_of: state.snapshot().await.map(|s| s.as_of),
        scrape: state.scrape_status().await,
    })
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
pub struct MarketSummary {
    #[serde(flatten)]
    pub snapshot: MarketSnapshot,
    pub total_turnover: f64,
    pub total_volume: f64,
    pub advancers: usize,
    pub decliners: usize,
    pub unchanged: usize,
    pub untraded: usize,
}

impl MarketSummary {
    pub fn from_snapshot(snapshot: &MarketSnapshot) -> Self {
        let count = |f: fn(f64) -> bool| snapshot.quotes.iter().filter(|q| f(q.change)).count();
        Self {
            total_turnover: snapshot.total_turnover(),
            total_volume: snapshot.total_volume(),
            advancers: count(|c| c > 0.0),
            decliners: count(|c| c < 0.0),
            unchanged: count(|c| c == 0.0),
            untraded: snapshot.quotes.iter().filter(|q| q.volume == 0.0).count(),
            snapshot: snapshot.clone(),
        }
    }
}

pub(crate) async fn current(state: &AppState) -> ApiResult<Arc<MarketSnapshot>> {
    state.snapshot().await.ok_or_else(|| {
        AppError::Unavailable("no market data yet; the first scrape hasn't finished".into())
    })
}

pub async fn latest(State(state): State<AppState>) -> ApiResult<Json<MarketSummary>> {
    Ok(Json(MarketSummary::from_snapshot(&*current(&state).await?)))
}

#[derive(Deserialize)]
pub struct MoversQuery {
    limit: Option<usize>,
}

pub async fn movers(
    State(state): State<AppState>,
    Query(q): Query<MoversQuery>,
) -> ApiResult<Json<Movers>> {
    let limit = q.limit.unwrap_or(5).clamp(1, 50);
    Ok(Json(current(&state).await?.movers(limit)))
}

#[derive(Deserialize)]
pub struct PerformanceQuery {
    period: Option<String>,
}

#[derive(Serialize)]
pub struct Ranked {
    symbol: String,
    #[serde(flatten)]
    performance: Performance,
}

#[derive(Serialize)]
pub struct Rankings {
    period: Period,
    rankings: Vec<Ranked>,
    insufficient_history: Vec<String>,
    stale: Vec<String>,
}

pub async fn performance(
    State(state): State<AppState>,
    Query(q): Query<PerformanceQuery>,
) -> ApiResult<Json<Rankings>> {
    let period = match q.period.as_deref() {
        None => Period::Month,
        Some(p) => Period::parse(p).ok_or_else(|| {
            let allowed: Vec<_> = Period::ALL.iter().map(|p| p.as_str()).collect();
            AppError::BadRequest(format!(
                "unknown period {p:?}; use one of {}",
                allowed.join(", ")
            ))
        })?,
    };

    let all = db::daily_series(&state.pool, None).await?;
    let latest = all
        .iter()
        .filter_map(|(_, s)| s.last())
        .map(|d| d.date)
        .max();
    let mut rankings = Vec::new();
    let mut insufficient_history = Vec::new();
    let mut stale = Vec::new();
    for (symbol, series) in all {
        if series.last().map(|d| d.date) != latest {
            stale.push(symbol);
            continue;
        }
        match stats::performance(&series, period) {
            Some(performance) => rankings.push(Ranked {
                symbol,
                performance,
            }),
            None => insufficient_history.push(symbol),
        }
    }
    rankings.sort_by(|a, b| {
        b.performance
            .change_pct
            .total_cmp(&a.performance.change_pct)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });
    Ok(Json(Rankings {
        period,
        rankings,
        insufficient_history,
        stale,
    }))
}

#[derive(Serialize)]
pub struct Session {
    now: DateTime<Utc>,
    local_time: DateTime<FixedOffset>,
    #[serde(flatten)]
    status: SessionStatus,
    schedule: DaySchedule,
    exchange: ExchangeReport,
    data: DataFreshness,
}

#[derive(Serialize)]
pub struct DaySchedule {
    date: NaiveDate,
    phases: Vec<PhaseWindow>,
}

#[derive(Serialize)]
pub struct ExchangeReport {
    reported: Option<MarketStatus>,
    disagrees: bool,
}

#[derive(Serialize)]
pub struct DataFreshness {
    as_of: Option<DateTime<Utc>>,
    expected_session: NaiveDate,
    behind: bool,
    scrape_failing: bool,
}

const FRESH_REPORT: chrono::Duration = chrono::Duration::minutes(15);
const PHASE_SETTLE: chrono::Duration = chrono::Duration::minutes(5);

/// A report is judged against the phase when it was scraped, and only once that phase has
/// held for a few minutes: the page itself takes a moment to flip at 09:30 and 15:00.
fn exchange_report(
    cal: &MarketCalendar,
    reported: Option<MarketStatus>,
    scraped_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> ExchangeReport {
    let Some((reported, at)) = reported
        .zip(scraped_at)
        .filter(|(_, at)| now - *at <= FRESH_REPORT)
    else {
        return ExchangeReport {
            reported: None,
            disagrees: false,
        };
    };
    let phase = cal.status(at).phase;
    let settled = cal.status(at - PHASE_SETTLE).phase == phase;
    let trading = matches!(phase, Phase::PreOpen | Phase::Open | Phase::Closing);
    let disagrees = settled
        && match reported {
            MarketStatus::Open => !trading,
            MarketStatus::Closed => phase == Phase::Open,
            MarketStatus::Unknown => false,
        };
    ExchangeReport {
        reported: Some(reported),
        disagrees,
    }
}

pub async fn session(State(state): State<AppState>) -> Json<Session> {
    let now = Utc::now();
    let cal = &state.calendar;
    let status = cal.status(now);
    let snapshot = state.snapshot().await;
    let scrape = state.scrape_status().await;

    let schedule_date = match cal.schedule(status.local_date) {
        Some(windows) if now < windows[3].ends_at => status.local_date,
        _ => cal.next_trading_day(status.local_date),
    };
    let phases = cal
        .schedule(schedule_date)
        .map(Vec::from)
        .unwrap_or_default();

    let exchange = exchange_report(
        cal,
        snapshot.as_ref().map(|s| s.status),
        scrape.last_success,
        now,
    );

    let as_of = snapshot.as_ref().map(|s| s.as_of);
    let expected_session = cal.last_session_due(now);
    Json(Session {
        now,
        local_time: now.with_timezone(&calendar::malawi()),
        schedule: DaySchedule {
            date: schedule_date,
            phases,
        },
        exchange,
        data: DataFreshness {
            as_of,
            expected_session,
            behind: as_of.is_none_or(|t| calendar::local_date(t) < expected_session),
            scrape_failing: scrape.last_error.is_some(),
        },
        status,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn report(reported: MarketStatus, scraped: &str, now: &str) -> (Option<MarketStatus>, bool) {
        let r = exchange_report(
            &MarketCalendar::default(),
            Some(reported),
            Some(utc(scraped)),
            utc(now),
        );
        (r.reported, r.disagrees)
    }

    #[test]
    fn a_report_from_the_previous_phase_is_not_a_disagreement() {
        let closed = MarketStatus::Closed;
        let open = MarketStatus::Open;
        assert_eq!(
            report(closed, "2027-01-04T07:29:00Z", "2027-01-04T07:31:00Z"),
            (Some(closed), false)
        );
        assert_eq!(
            report(closed, "2027-01-04T07:32:00Z", "2027-01-04T07:33:00Z"),
            (Some(closed), false),
            "page still flipping"
        );
        assert_eq!(
            report(open, "2027-01-04T12:55:00Z", "2027-01-04T13:01:00Z"),
            (Some(open), false)
        );
    }

    #[test]
    fn a_settled_report_that_contradicts_the_calendar_disagrees() {
        assert_eq!(
            report(
                MarketStatus::Closed,
                "2027-01-04T08:00:00Z",
                "2027-01-04T08:01:00Z"
            ),
            (Some(MarketStatus::Closed), true)
        );
        assert_eq!(
            report(
                MarketStatus::Open,
                "2027-01-02T10:00:00Z",
                "2027-01-02T10:01:00Z"
            ),
            (Some(MarketStatus::Open), true),
            "open on a Saturday"
        );
        assert_eq!(
            report(
                MarketStatus::Open,
                "2027-01-04T08:00:00Z",
                "2027-01-04T08:20:00Z"
            ),
            (None, false),
            "too old"
        );
    }
}
