use std::net::{IpAddr, SocketAddr};

use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::header::{AUTHORIZATION, HOST, ORIGIN};
use axum::http::request::Parts;
use subtle::ConstantTimeEq;

use crate::config::WriteToken;
use crate::error::AppError;
use crate::state::AppState;

/// Taken by every handler that changes the watchlist or portfolio. With a token configured, the
/// request must carry it. Without one, only this machine may write, and not on behalf of another
/// site: the Host check stops a page that points its own domain at 127.0.0.1, and the Origin check
/// one that goes through a local proxy such as the Vite dev server, which rewrites Host.
pub struct Writer;

impl FromRequestParts<AppState> for Writer {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        if let Some(token) = &state.write_token {
            return if carries(parts, token) {
                Ok(Writer)
            } else {
                Err(AppError::Unauthorized(
                    "a valid PORTFOLIO_TOKEN is needed to make changes".into(),
                ))
            };
        }

        let peer = ConnectInfo::<SocketAddr>::from_request_parts(parts, state)
            .await
            .ok()
            .map(|ConnectInfo(addr)| addr.ip().to_canonical());
        let local_host = header(parts, HOST).is_some_and(|h| is_loopback(host_name(h)));
        if peer.is_some_and(|ip| ip.is_loopback()) && local_host && !from_another_site(parts) {
            Ok(Writer)
        } else {
            Err(AppError::Forbidden(
                "changes from other machines need PORTFOLIO_TOKEN set on the server".into(),
            ))
        }
    }
}

/// Taken by handlers that read the watchlist or portfolio. Reads are open to anyone who can reach
/// the server by address. A DNS-rebinding page always arrives with its own domain name as Host, so
/// a named host also needs the token.
pub struct PrivateReader;

impl FromRequestParts<AppState> for PrivateReader {
    type Rejection = AppError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, AppError> {
        let by_address = header(parts, HOST).is_some_and(|h| is_address(host_name(h)));
        match &state.write_token {
            _ if by_address => Ok(PrivateReader),
            Some(token) if carries(parts, token) => Ok(PrivateReader),
            Some(_) => Err(AppError::Unauthorized(
                "a valid PORTFOLIO_TOKEN is needed to read this under a host name".into(),
            )),
            None => Err(AppError::Forbidden(
                "open the dashboard at localhost or an IP address, or set PORTFOLIO_TOKEN".into(),
            )),
        }
    }
}

fn header(parts: &Parts, name: axum::http::HeaderName) -> Option<&str> {
    parts.headers.get(name).and_then(|v| v.to_str().ok())
}

fn carries(parts: &Parts, token: &WriteToken) -> bool {
    header(parts, AUTHORIZATION)
        .and_then(bearer)
        .is_some_and(|given| bool::from(given.as_bytes().ct_eq(token.as_bytes())))
}

fn from_another_site(parts: &Parts) -> bool {
    if header(parts, "sec-fetch-site".parse().unwrap()) == Some("cross-site") {
        return true;
    }
    header(parts, ORIGIN).is_some_and(|origin| {
        !origin
            .split_once("://")
            .is_some_and(|(_, host)| is_loopback(host_name(host)))
    })
}

fn bearer(header: &str) -> Option<&str> {
    let (scheme, token) = header.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then(|| token.trim())
}

fn host_name(host: &str) -> &str {
    match host.strip_prefix('[') {
        Some(rest) => rest.split_once(']').map_or(rest, |(name, _)| name),
        None => host.rsplit_once(':').map_or(host, |(name, _)| name),
    }
}

fn is_loopback(name: &str) -> bool {
    name.eq_ignore_ascii_case("localhost")
        || name.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

fn is_address(name: &str) -> bool {
    name.eq_ignore_ascii_case("localhost") || name.parse::<IpAddr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WriteToken;
    use axum::Router;
    use axum::body::Body;
    use axum::extract::connect_info::MockConnectInfo;
    use axum::http::{Request, StatusCode, header};
    use axum::routing::{get, post};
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
        request(state, peer, WRITE, &[(header::HOST, host)], auth).await
    }

    const WRITE: &str = "/";
    const READ: &str = "/private";

    async fn request(
        state: AppState,
        peer: Option<&str>,
        path: &str,
        headers: &[(header::HeaderName, &str)],
        auth: Option<&str>,
    ) -> (StatusCode, bool) {
        let mut app = Router::new()
            .route("/", post(|_: Writer| async { "ok" }))
            .route("/private", get(|_: PrivateReader| async { "ok" }))
            .with_state(state);
        if let Some(peer) = peer {
            app = app.layer(MockConnectInfo(peer.parse::<SocketAddr>().unwrap()));
        }
        let method = if path == READ { "GET" } else { "POST" };
        let mut req = Request::builder().method(method).uri(path);
        for (name, value) in headers {
            req = req.header(name, *value);
        }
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

    const LOOPBACK: Option<&str> = Some("127.0.0.1:5000");

    #[tokio::test]
    async fn without_a_token_no_other_site_may_write() {
        let host = (header::HOST, "localhost:8080");
        let refused = [
            (header::ORIGIN, "https://evil.example"),
            (header::ORIGIN, "null"),
            ("sec-fetch-site".parse().unwrap(), "cross-site"),
        ];
        for other in refused {
            let (status, _) = request(
                state(None),
                LOOPBACK,
                WRITE,
                &[host.clone(), other.clone()],
                None,
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{other:?}");
        }
        let dashboard = [host, (header::ORIGIN, "http://localhost:5173")];
        let (status, _) = request(state(None), LOOPBACK, WRITE, &dashboard, None).await;
        assert_eq!(status, StatusCode::OK);
    }

    async fn read(token: Option<&str>, host: &str, auth: Option<&str>) -> StatusCode {
        let lan = Some("192.168.1.20:5000");
        request(state(token), lan, READ, &[(header::HOST, host)], auth)
            .await
            .0
    }

    #[tokio::test]
    async fn private_reads_by_address_are_open() {
        for host in ["localhost:8080", "192.168.1.5:8080", "[fd00::5]:8080"] {
            assert_eq!(read(None, host, None).await, StatusCode::OK, "{host}");
            assert_eq!(
                read(Some(TOKEN), host, None).await,
                StatusCode::OK,
                "{host}"
            );
        }
    }

    #[tokio::test]
    async fn private_reads_under_a_host_name_need_the_token() {
        assert_eq!(
            read(None, "evil.example", None).await,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            read(Some(TOKEN), "nas.lan:8080", None).await,
            StatusCode::UNAUTHORIZED
        );
        let auth = format!("Bearer {TOKEN}");
        assert_eq!(
            read(Some(TOKEN), "nas.lan:8080", Some(&auth)).await,
            StatusCode::OK
        );
    }
}
