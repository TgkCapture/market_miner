use std::net::SocketAddr;

use axum::body::Body;
use axum::extract::connect_info::MockConnectInfo;
use axum::http::{Request, StatusCode, header};
use chrono::{TimeZone, Utc};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;

use super::router;
use crate::db;
use crate::market::{MarketSnapshot, MarketStatus, Quote};
use crate::state::AppState;

fn snapshot() -> MarketSnapshot {
    MarketSnapshot {
        as_of: Utc.with_ymd_and_hms(2026, 11, 20, 13, 0, 0).unwrap(),
        status: MarketStatus::Closed,
        quotes: vec![
            Quote::new(
                "ALFA",
                Some("MWALFA000001".into()),
                100.0,
                101.5,
                12_000.0,
                1_218_000.0,
            ),
            Quote::new(
                "BETA",
                Some("MWBETA000002".into()),
                250.0,
                240.0,
                500_000.0,
                120_000_000.0,
            ),
            Quote::new("GAMA", None, 1000.0, 1000.0, 0.0, 0.0),
        ],
    }
}

fn offline_state() -> AppState {
    AppState::new(PgPool::connect_lazy("postgres://unused@localhost/unused").unwrap())
}

async fn get(state: &AppState, uri: &str) -> (StatusCode, Value) {
    let res = router(state.clone(), None)
        .oneshot(
            Request::get(uri)
                .header(header::HOST, "localhost:8080")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

const LOCAL: &str = "127.0.0.1:50000";
const LAN: &str = "192.168.1.20:50000";

/// Sends as a browser on `peer` would, with a Host header naming this server.
async fn send(
    state: &AppState,
    peer: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let app =
        router(state.clone(), None).layer(MockConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    let req = Request::builder().method(method).uri(uri).header(
        header::HOST,
        if peer == LOCAL {
            "localhost:8080"
        } else {
            "192.168.1.5:8080"
        },
    );
    let req = match body {
        Some(body) => req
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => req.body(Body::empty()),
    };
    let res = app.oneshot(req.unwrap()).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn every_write_needs_write_access() {
    let writes = [
        ("PUT", "/api/watchlist/ALFA"),
        ("DELETE", "/api/watchlist/ALFA"),
        ("POST", "/api/portfolio/trades"),
        ("DELETE", "/api/portfolio/trades/1"),
    ];
    for (method, uri) in writes {
        let broken_body = Some(serde_json::json!("not a trade"));
        let (status, body) = send(&offline_state(), LAN, method, uri, broken_body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri}");
        assert!(body["error"].as_str().unwrap().contains("PORTFOLIO_TOKEN"));
    }
}

#[tokio::test]
async fn every_private_read_refuses_a_rebinding_page() {
    for uri in ["/api/portfolio", "/api/portfolio/trades", "/api/watchlist"] {
        let req = Request::get(uri)
            .header(header::HOST, "evil.example")
            .body(Body::empty())
            .unwrap();
        let res = router(offline_state(), None).oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN, "{uri}");
    }
}

#[tokio::test]
async fn health_reports_ok_before_any_data() {
    let (status, body) = get(&offline_state(), "/api/health").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "ok");
    assert!(body["as_of"].is_null());
}

#[tokio::test]
async fn latest_is_unavailable_until_first_scrape() {
    let (status, body) = get(&offline_state(), "/api/market/latest").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body["error"].as_str().unwrap().contains("no market data"));
}

#[tokio::test]
async fn latest_returns_snapshot_with_totals() {
    let state = offline_state();
    state.publish(snapshot()).await;
    let (status, body) = get(&state, "/api/market/latest").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "closed");
    assert_eq!(body["as_of"], "2026-11-20T13:00:00Z");
    assert_eq!(body["quotes"].as_array().unwrap().len(), 3);
    assert_eq!(body["quotes"][0]["change"], 1.5);
    assert_eq!(body["advancers"], 1);
    assert_eq!(body["decliners"], 1);
    assert_eq!(body["unchanged"], 1);
    assert_eq!(body["untraded"], 1);
    assert_eq!(body["total_turnover"], 121_218_000.0);
}

#[tokio::test]
async fn movers_respects_limit() {
    let state = offline_state();
    state.publish(snapshot()).await;
    let (status, body) = get(&state, "/api/market/movers?limit=1").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["gainers"][0]["symbol"], "ALFA");
    assert_eq!(body["losers"][0]["symbol"], "BETA");
    assert_eq!(body["most_traded"][0]["symbol"], "BETA");
    assert_eq!(body["most_traded"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn unknown_api_path_is_json_404() {
    let (status, body) = get(&offline_state(), "/api/nope").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["error"], "no such endpoint");
}

#[tokio::test]
async fn stream_sends_current_snapshot_first() {
    let state = offline_state();
    state.publish(snapshot()).await;
    let res = router(state, None)
        .oneshot(Request::get("/api/stream").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert_eq!(res.headers()[header::CONTENT_TYPE], "text/event-stream");

    let mut body = res.into_body();
    let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    assert!(text.starts_with("event: market\ndata: {"), "{text}");
    assert!(text.contains("\"symbol\":\"ALFA\""));
}

#[tokio::test]
async fn serves_dashboard_with_spa_fallback() {
    let dir = std::env::temp_dir().join(format!("mm-static-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("index.html"), "<h1>dashboard</h1>").unwrap();

    for uri in ["/", "/stock/BETA"] {
        let res = router(offline_state(), Some(&dir))
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK, "{uri}");
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        assert_eq!(&bytes[..], b"<h1>dashboard</h1>");
    }
    std::fs::remove_dir_all(dir).ok();
}

#[sqlx::test]
async fn securities_and_history(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    state.publish(snapshot()).await;

    let (status, body) = get(&state, "/api/securities").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 3);

    let (status, body) = get(&state, "/api/securities/alfa").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["symbol"], "ALFA");
    assert_eq!(body["isin"], "MWALFA000001");
    assert_eq!(body["quote"]["close"], 101.5);

    let (status, body) = get(&state, "/api/securities/BETA/history").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["symbol"], "BETA");
    assert_eq!(body["points"][0]["close"], 240.0);

    let (status, _) = get(&state, "/api/securities/NOPE/history").await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = get(
        &state,
        "/api/securities/BETA/history?from=2026-11-21T00:00:00Z&to=2026-11-20T00:00:00Z",
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn performance_rejects_unknown_period() {
    let (status, body) = get(&offline_state(), "/api/market/performance?period=2w").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("1m"), "{body}");
}

fn session(day: u32, alfa: f64, beta: f64) -> MarketSnapshot {
    MarketSnapshot {
        as_of: Utc.with_ymd_and_hms(2026, 11, day, 13, 0, 0).unwrap(),
        status: MarketStatus::Closed,
        quotes: vec![
            Quote::new("ALFA", None, alfa, alfa, 10.0, alfa * 10.0),
            Quote::new("BETA", None, beta, beta, 0.0, 0.0),
        ],
    }
}

#[sqlx::test]
async fn performance_ranks_by_return(pool: PgPool) {
    let state = AppState::new(pool.clone());
    for (day, alfa, beta) in [(12, 100.0, 50.0), (13, 101.0, 55.0), (20, 110.0, 44.0)] {
        db::save_snapshot(&pool, &session(day, alfa, beta))
            .await
            .unwrap();
    }

    let (status, body) = get(&state, "/api/market/performance?period=1W").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["period"], "1w");
    assert_eq!(body["rankings"][0]["symbol"], "ALFA");
    assert_eq!(body["rankings"][0]["from"], "2026-11-13");
    assert_eq!(body["rankings"][1]["change_pct"], -20.0);

    let (_, body) = get(&state, "/api/market/performance?period=1y").await;
    assert!(body["rankings"].as_array().unwrap().is_empty());
    assert_eq!(
        body["insufficient_history"],
        serde_json::json!(["ALFA", "BETA"])
    );
}

#[sqlx::test]
async fn performance_sets_aside_securities_missing_from_latest_session(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &session(12, 100.0, 50.0))
        .await
        .unwrap();
    let mut latest = session(20, 110.0, 44.0);
    latest.quotes.retain(|q| q.symbol == "ALFA");
    db::save_snapshot(&pool, &latest).await.unwrap();

    let (_, body) = get(&state, "/api/market/performance?period=1w").await;
    assert_eq!(body["rankings"].as_array().unwrap().len(), 1);
    assert_eq!(body["stale"], serde_json::json!(["BETA"]));
}

#[sqlx::test]
async fn stats_for_a_security(pool: PgPool) {
    let state = AppState::new(pool.clone());
    for (day, alfa, beta) in [(12, 100.0, 50.0), (13, 120.0, 55.0), (20, 110.0, 44.0)] {
        db::save_snapshot(&pool, &session(day, alfa, beta))
            .await
            .unwrap();
    }

    let (status, body) = get(&state, "/api/securities/alfa/stats").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["symbol"], "ALFA");
    assert_eq!(body["close"], 110.0);
    assert_eq!(body["high_52w"]["close"], 120.0);
    assert_eq!(body["sessions_recorded"], 3);
    assert_eq!(body["sessions_traded"], 3);
    assert_eq!(body["performance"][0]["period"], "1w");

    let (_, beta) = get(&state, "/api/securities/BETA/stats").await;
    assert_eq!(beta["sessions_traded"], 0);
    assert!(beta["last_traded"].is_null());

    let (status, _) = get(&state, "/api/securities/NOPE/stats").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

fn closed_today() -> AppState {
    let today = crate::calendar::local_date(Utc::now());
    let closed = [(today, Some("Test closure".to_string()))];
    offline_state().with_calendar(crate::calendar::MarketCalendar::new(closed, []).unwrap())
}

fn instant(v: &Value) -> chrono::DateTime<Utc> {
    v.as_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn session_on_a_closed_day() {
    let (status, body) = get(&closed_today(), "/api/market/session").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["trading_day"], false);
    assert_eq!(body["phase"], "closed");
    assert_eq!(body["closure"]["kind"], "configured");
    assert_eq!(body["closure"]["name"], "Test closure");
    assert!(body["local_time"].as_str().unwrap().ends_with("+02:00"));

    let now = instant(&body["now"]);
    assert!(instant(&body["next_open"]) > now);
    assert!(instant(&body["refresh_at"]) <= instant(&body["phase_ends_at"]));
    assert!(body["schedule"]["date"].as_str().unwrap() > body["local_date"].as_str().unwrap());
    assert_eq!(body["schedule"]["phases"].as_array().unwrap().len(), 4);
    assert_eq!(body["schedule"]["phases"][1]["phase"], "open");
}

#[tokio::test]
async fn session_reports_stale_and_failing_data() {
    let state = closed_today();
    let (_, body) = get(&state, "/api/market/session").await;
    assert!(body["data"]["as_of"].is_null());
    assert_eq!(body["data"]["behind"], true);

    state.publish(snapshot()).await;
    state.record_scrape(Err("timeout".into())).await;
    let (_, body) = get(&state, "/api/market/session").await;
    assert_eq!(body["data"]["as_of"], "2026-11-20T13:00:00Z");
    assert_eq!(body["data"]["behind"], true);
    assert_eq!(body["data"]["scrape_failing"], true);
}

#[tokio::test]
async fn session_flags_when_the_exchange_disagrees() {
    let state = closed_today();
    let mut open = snapshot();
    open.status = MarketStatus::Open;
    state.publish(open).await;

    let (_, body) = get(&state, "/api/market/session").await;
    assert!(
        body["exchange"]["reported"].is_null(),
        "no recent scrape yet"
    );
    assert_eq!(body["exchange"]["disagrees"], false);

    state.record_scrape(Ok(())).await;
    let (_, body) = get(&state, "/api/market/session").await;
    assert_eq!(body["exchange"]["reported"], "open");
    assert_eq!(body["exchange"]["disagrees"], true);
}

#[sqlx::test]
async fn watchlist_round_trip(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    state.publish(snapshot()).await;

    let (status, _) = send(&state, LOCAL, "PUT", "/api/watchlist/NOPE", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    for _ in 0..2 {
        let (status, _) = send(&state, LOCAL, "PUT", "/api/watchlist/beta", None).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
    }

    let (status, body) = send(&state, LAN, "GET", "/api/watchlist", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.as_array().unwrap().len(), 1);
    assert_eq!(body[0]["symbol"], "BETA");
    assert_eq!(body[0]["quote"]["close"], 240.0);

    let (status, _) = send(&state, LOCAL, "DELETE", "/api/watchlist/BETA", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (_, body) = get(&state, "/api/watchlist").await;
    assert_eq!(body, serde_json::json!([]));
}

fn buy(date: &str, quantity: i64, price: f64) -> Value {
    serde_json::json!({
        "symbol": "alfa", "side": "buy", "trade_date": date,
        "quantity": quantity, "price": price, "fees": 10.0,
    })
}

fn sell(date: &str, quantity: i64, price: f64) -> Value {
    serde_json::json!({
        "symbol": "ALFA", "side": "sell", "trade_date": date,
        "quantity": quantity, "price": price,
    })
}

#[sqlx::test]
async fn trades_build_a_valued_portfolio(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    state.publish(snapshot()).await;

    let (status, trade) = send(
        &state,
        LOCAL,
        "POST",
        "/api/portfolio/trades",
        Some(buy("2026-11-10", 100, 90.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(trade["symbol"], "ALFA");
    assert_eq!(trade["price"], 90.0);
    let (status, _) = send(
        &state,
        LOCAL,
        "POST",
        "/api/portfolio/trades",
        Some(sell("2026-11-12", 40, 95.0)),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, body) = send(&state, LAN, "GET", "/api/portfolio", None).await;
    assert_eq!(status, StatusCode::OK);
    let alfa = &body["holdings"][0];
    assert_eq!(alfa["quantity"], 60);
    assert_eq!(alfa["avg_cost"], 90.1);
    assert_eq!(alfa["price"], 101.5);
    assert_eq!(alfa["market_value"], 6090.0);
    assert_eq!(alfa["day_change"], 90.0);
    assert_eq!(alfa["realised"], 40.0 * 95.0 - 40.0 * 90.1);
    assert_eq!(body["as_of"], "2026-11-20T13:00:00Z");

    let (_, trades) = get(&state, "/api/portfolio/trades?symbol=alfa").await;
    assert_eq!(trades.as_array().unwrap().len(), 2);
    assert_eq!(trades[0]["side"], "sell");
}

#[sqlx::test]
async fn a_trade_can_never_oversell(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let post = |body| send(&state, LOCAL, "POST", "/api/portfolio/trades", Some(body));

    let (_, first) = post(buy("2026-11-10", 100, 90.0)).await;
    let (status, body) = post(sell("2026-11-12", 101, 95.0)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body["error"].as_str().unwrap().contains("held"));

    let (status, _) = post(sell("2026-11-09", 10, 95.0)).await;
    assert_eq!(status, StatusCode::CONFLICT, "back-dated before the buy");

    let (status, _) = post(sell("2026-11-12", 100, 95.0)).await;
    assert_eq!(status, StatusCode::CREATED);
    let uri = format!("/api/portfolio/trades/{}", first["id"]);
    let (status, _) = send(&state, LOCAL, "DELETE", &uri, None).await;
    assert_eq!(status, StatusCode::CONFLICT, "the sell depends on the buy");
    let (_, trades) = get(&state, "/api/portfolio/trades").await;
    assert_eq!(trades.as_array().unwrap().len(), 2);

    let (status, _) = send(
        &state,
        LOCAL,
        "DELETE",
        "/api/portfolio/trades/999999",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = send(&state, LOCAL, "DELETE", "/api/portfolio/trades/abc", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].is_string());
}

#[sqlx::test]
async fn bad_trades_are_rejected_as_json(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let mut fractional = buy("2026-11-10", 1, 90.0);
    fractional["quantity"] = serde_json::json!(1.5);
    let mut unknown = buy("2026-11-10", 1, 90.0);
    unknown["symbol"] = serde_json::json!("NOPE");
    for body in [
        buy("2999-01-01", 1, 90.0),
        fractional,
        unknown,
        serde_json::json!({}),
    ] {
        let (status, res) = send(
            &state,
            LOCAL,
            "POST",
            "/api/portfolio/trades",
            Some(body.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(res["error"].is_string(), "{body}");
    }
}

#[sqlx::test]
async fn a_token_lets_other_machines_write(pool: PgPool) {
    let state = AppState::new(pool.clone())
        .with_write_token(crate::config::WriteToken::new("correct-horse-battery"));
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let app =
        router(state.clone(), None).layer(MockConnectInfo(LAN.parse::<SocketAddr>().unwrap()));
    let req = Request::put("/api/watchlist/ALFA")
        .header(header::AUTHORIZATION, "Bearer correct-horse-battery")
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    let (status, _) = send(&state, LOCAL, "PUT", "/api/watchlist/BETA", None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn holdings_missing_from_the_snapshot_use_their_last_close(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let mut latest = snapshot();
    latest.as_of += chrono::Duration::days(1);
    latest.quotes.retain(|q| q.symbol != "ALFA");
    state.publish(latest).await;

    send(
        &state,
        LOCAL,
        "POST",
        "/api/portfolio/trades",
        Some(buy("2026-11-10", 10, 90.0)),
    )
    .await;
    let (_, body) = get(&state, "/api/portfolio").await;
    let alfa = &body["holdings"][0];
    assert_eq!(alfa["price"], 101.5);
    assert_eq!(alfa["price_as_of"], "2026-11-20T13:00:00Z");
    assert!(alfa["day_change"].is_null());
}

#[sqlx::test]
async fn a_stale_quote_loaded_at_startup_has_no_day_change(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let mut next = snapshot();
    next.as_of += chrono::Duration::days(1);
    next.quotes.retain(|q| q.symbol != "ALFA");
    db::save_snapshot(&pool, &next).await.unwrap();
    state
        .publish(db::latest_snapshot(&pool).await.unwrap().unwrap())
        .await;

    send(
        &state,
        LOCAL,
        "POST",
        "/api/portfolio/trades",
        Some(buy("2026-11-10", 10, 90.0)),
    )
    .await;
    let (_, body) = get(&state, "/api/portfolio").await;
    let alfa = &body["holdings"][0];
    assert_eq!(alfa["price_as_of"], "2026-11-20T13:00:00Z");
    assert!(alfa["day_change"].is_null());
}

#[sqlx::test]
async fn a_price_too_small_to_store_is_rejected(pool: PgPool) {
    let state = AppState::new(pool.clone());
    db::save_snapshot(&pool, &snapshot()).await.unwrap();
    let (status, body) = send(
        &state,
        LOCAL,
        "POST",
        "/api/portfolio/trades",
        Some(buy("2026-11-10", 10, 0.00004)),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("0.0001"));
}
