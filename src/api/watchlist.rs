use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::Serialize;

use super::auth::{PrivateReader, Writer};
use crate::db;
use crate::error::{ApiResult, AppError};
use crate::market::Quote;
use crate::state::AppState;

#[derive(Serialize)]
pub struct WatchItem {
    symbol: String,
    added_at: DateTime<Utc>,
    quote: Option<Quote>,
}

pub async fn list(
    _: PrivateReader,
    State(state): State<AppState>,
) -> ApiResult<Json<Vec<WatchItem>>> {
    let watched = db::watchlist(&state.pool).await?;
    let snapshot = state.snapshot().await;
    let quote = |symbol: &str| {
        snapshot
            .as_ref()
            .and_then(|s| s.quotes.iter().find(|q| q.symbol == symbol).cloned())
    };
    Ok(Json(
        watched
            .into_iter()
            .map(|(symbol, added_at)| WatchItem {
                quote: quote(&symbol),
                symbol,
                added_at,
            })
            .collect(),
    ))
}

pub async fn watch(
    _: Writer,
    State(state): State<AppState>,
    Path(symbol): Path<String>,
) -> ApiResult<StatusCode> {
    if db::watch(&state.pool, &symbol).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound(format!("unknown symbol {symbol:?}")))
    }
}

pub async fn unwatch(
    _: Writer,
    State(state): State<AppState>,
    Path(symbol): Path<String>,
) -> ApiResult<StatusCode> {
    db::unwatch(&state.pool, &symbol).await?;
    Ok(StatusCode::NO_CONTENT)
}
