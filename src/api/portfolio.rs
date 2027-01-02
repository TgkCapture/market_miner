use std::collections::HashMap;

use axum::Json;
use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::Utc;
use serde::Deserialize;

use super::auth::{PrivateReader, Writer};
use crate::calendar::local_date;
use crate::db;
use crate::error::{ApiResult, AppError};
use crate::portfolio::{self, NewTrade, Oversold, Portfolio, Price, Trade};
use crate::state::AppState;

pub async fn summary(
    _: PrivateReader,
    State(state): State<AppState>,
) -> ApiResult<Json<Portfolio>> {
    let ledger = db::ledger(&state.pool).await?;
    let mut symbols: Vec<String> = ledger.iter().map(|t| t.symbol.clone()).collect();
    symbols.dedup();
    // Each quote's own time, not the snapshot's: the snapshot loaded at startup carries every
    // security's last quote, however old, and only the latest session's says anything about today.
    let session = state.snapshot().await.map(|s| s.as_of);
    let prices: HashMap<String, Price> = db::latest_quotes(&state.pool, &symbols)
        .await?
        .into_iter()
        .map(|(as_of, q)| {
            let price = Price {
                close: q.close,
                change: (Some(as_of) == session).then_some(q.change),
                as_of,
            };
            (q.symbol, price)
        })
        .collect();
    Ok(Json(portfolio::value(&ledger, &prices).map_err(conflict)?))
}

fn conflict(e: Oversold) -> AppError {
    AppError::Conflict(e.to_string())
}

fn check(ledger: &[Trade]) -> ApiResult<()> {
    portfolio::position(ledger).map(drop).map_err(conflict)
}

#[derive(Deserialize)]
pub struct TradesQuery {
    symbol: Option<String>,
}

pub async fn trades(
    _: PrivateReader,
    State(state): State<AppState>,
    Query(q): Query<TradesQuery>,
) -> ApiResult<Json<Vec<Trade>>> {
    Ok(Json(
        db::list_trades(&state.pool, q.symbol.as_deref()).await?,
    ))
}

pub async fn add_trade(
    _: Writer,
    State(state): State<AppState>,
    payload: Result<Json<NewTrade>, JsonRejection>,
) -> ApiResult<(StatusCode, Json<Trade>)> {
    let Json(trade) = payload?;
    let trade = portfolio::validate(trade, local_date(Utc::now())).map_err(AppError::BadRequest)?;
    let stored = db::add_trade(&state.pool, &trade, check)
        .await?
        .ok_or_else(|| AppError::BadRequest(format!("unknown symbol {:?}", trade.symbol)))?;
    Ok((StatusCode::CREATED, Json(stored)))
}

pub async fn delete_trade(
    _: Writer,
    State(state): State<AppState>,
    id: Result<Path<i64>, PathRejection>,
) -> ApiResult<StatusCode> {
    let Path(id) = id?;
    if db::delete_trade(&state.pool, id, check).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound(format!("no trade {id}")))
    }
}
