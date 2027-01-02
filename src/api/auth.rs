use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::{AUTHORIZATION, HOST};
use axum::http::request::Parts;
use subtle::ConstantTimeEq;

use crate::error::AppError;
use crate::state::AppState;

/// Taken by every handler that changes the watchlist or portfolio. With a token configured, the
/// request must carry it. Without one, only this machine may write: the Host check stops a web
/// page from writing through the browser by pointing its own domain at 127.0.0.1.
pub struct Writer;

impl FromRequestParts<AppState> for Writer {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        if let Some(token) = &state.write_token {
            let given = parts
                .headers
                .get(AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(bearer);
            return match given {
                Some(given) if bool::from(given.as_bytes().ct_eq(token.as_bytes())) => Ok(Writer),
                _ => Err(AppError::Unauthorized(
                    "a valid PORTFOLIO_TOKEN is needed to make changes".into(),
                )),
            };
        }

        let peer = ConnectInfo::<SocketAddr>::from_request_parts(parts, state)
            .await
            .ok()
            .map(|ConnectInfo(addr)| addr.ip().to_canonical());
        let host = parts.headers.get(HOST).and_then(|h| h.to_str().ok());
        if peer.is_some_and(|ip| ip.is_loopback()) && host.is_some_and(is_loopback_host) {
            Ok(Writer)
        } else {
            Err(AppError::Forbidden(
                "changes from other machines need PORTFOLIO_TOKEN set on the server".into(),
            ))
        }
    }
}

fn bearer(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn is_loopback_host(host: &str) -> bool {
    let name = match host.strip_prefix('[') {
        Some(rest) => rest.split_once(']').map_or(rest, |(name, _)| name),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    };
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WriteToken;
    use axum::Router;
    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::{Request, StatusCode, header};
    use axum::routing::post;
    use sqlx::PgPool;
    use tower::ServiceExt;

    const TOKEN: &str = "correct-horse-battery";

    fn state(token: Option<&str>) -> AppState {
        AppState::new(PgPool::connect_lazy("postgres://unused@localhost/unused").unwrap())
            .with_write_token(token.and_then(WriteToken::new))
    }

    async fn write(
        state: AppState,
        peer: Option<&str>,
        host: &str,
        auth: Option<&str>,
    ) -> (StatusCode, bool) {
        let mut app = Router::new()
            .route("/", post(|_: Writer| async { "ok" }))
            .with_state(state);
        if let Some(peer) = peer {
            app = app.layer(MockConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        }
        let mut req = Request::post("/").header(header::HOST, host);
        if let Some(auth) = auth {
            req = req.header(header::AUTHORIZATION, auth);
        }
        let res = app.oneshot(req.body(Body::empty()).unwrap()).await.unwrap();
        let challenged = res.headers().contains_key(header::WWW_AUTHENTICATE);
        (res.status(), challenged)
    }

    #[tokio::test]
    async fn without_a_token_only_this_machine_may_write() {
        let local = [
            ("127.0.0.1:5000", "localhost:8080"),
            ("[::1]:5000", "[::1]:8080"),
            ("[::ffff:127.0.0.1]:5000", "127.0.0.1"),
        ];
        for (peer, host) in local {
            let (status, _) = write(state(None), Some(peer), host, None).await;
            assert_eq!(status, StatusCode::OK, "{peer} {host}");
        }

        let refused = [
            (Some("192.168.1.20:5000"), "192.168.1.5:8080"),
            (Some("127.0.0.1:5000"), "evil.example"),
            (Some("127.0.0.1:5000"), "localhost.evil.example:8080"),
            (None, "localhost:8080"),
        ];
        for (peer, host) in refused {
            let (status, _) = write(state(None), peer, host, None).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{peer:?} {host}");
        }
    }

    #[tokio::test]
    async fn with_a_token_every_writer_needs_it() {
        let lan = Some("192.168.1.20:5000");
        let ok = write(
            state(Some(TOKEN)),
            lan,
            "nas:8080",
            Some(&format!("bearer {TOKEN}")),
        )
        .await;
        assert_eq!(ok, (StatusCode::OK, false));

        for auth in [None, Some("Bearer wrong-token-of-length"), Some(TOKEN)] {
            let res = write(
                state(Some(TOKEN)),
                Some("127.0.0.1:5000"),
                "localhost",
                auth,
            )
            .await;
            assert_eq!(res, (StatusCode::UNAUTHORIZED, true), "{auth:?}");
        }
    }
}
