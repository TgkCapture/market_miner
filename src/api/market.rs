use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::db;
use crate::error::{ApiResult, AppError};
use crate::market::{MarketSnapshot, Movers};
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
