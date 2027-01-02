mod auth;
mod market;
mod portfolio;
mod securities;
mod stream;
mod watchlist;

use std::path::Path;

use axum::Router;
use axum::routing::{delete, get, put};
use tower_http::compression::CompressionLayer;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::trace::TraceLayer;

use crate::error::AppError;
use crate::state::AppState;

pub fn router(state: AppState, static_dir: Option<&Path>) -> Router {
    let api = Router::new()
        .route("/health", get(market::health))
        .route("/market/latest", get(market::latest))
        .route("/market/movers", get(market::movers))
        .route("/market/performance", get(market::performance))
        .route("/market/session", get(market::session))
        .route("/portfolio", get(portfolio::summary))
        .route(
            "/portfolio/trades",
            get(portfolio::trades).post(portfolio::add_trade),
        )
        .route("/portfolio/trades/{id}", delete(portfolio::delete_trade))
        .route("/securities", get(securities::list))
        .route("/securities/{symbol}", get(securities::detail))
        .route("/securities/{symbol}/history", get(securities::history))
        .route("/securities/{symbol}/stats", get(securities::stats))
        .route("/stream", get(stream::stream))
        .route("/watchlist", get(watchlist::list))
        .route(
            "/watchlist/{symbol}",
            put(watchlist::watch).delete(watchlist::unwatch),
        )
        .fallback(|| async { AppError::NotFound("no such endpoint".into()) })
        .with_state(state);

    let mut app = Router::new().nest("/api", api);

    if let Some(dir) = static_dir.filter(|d| d.join("index.html").is_file()) {
        // Unknown paths fall back to index.html so client-side routes like /stock/BETA work on reload.
        let spa = ServeDir::new(dir).fallback(ServeFile::new(dir.join("index.html")));
        app = app.fallback_service(spa);
    } else {
        tracing::warn!("dashboard not built; serving the API only");
    }

    // The default compression predicate skips text/event-stream, so SSE isn't buffered.
    app.layer(CompressionLayer::new())
        .layer(TraceLayer::new_for_http())
}

#[cfg(test)]
mod tests;
