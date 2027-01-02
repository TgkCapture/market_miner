use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use chrono::NaiveDate;

use crate::calendar::MarketCalendar;

pub const DEFAULT_MSE_URL: &str = "https://mse.co.mw/market/mainboard";

/// Keeps the load on the exchange's small website negligible.
pub const MIN_SCRAPE_INTERVAL_SECS: u64 = 300;
/// Longer gaps would push the after-close check well past the 18:00 deadline.
pub const MAX_SCRAPE_INTERVAL_SECS: u64 = 3600;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub bind_addr: SocketAddr,
    pub mse_url: String,
    pub scrape_interval: Duration,
    pub scraper_enabled: bool,
    pub static_dir: PathBuf,
    pub scrape_schedule: ScrapeSchedule,
    pub calendar: MarketCalendar,
    pub write_token: Option<WriteToken>,
}

pub const MIN_WRITE_TOKEN_CHARS: usize = 16;

/// Debug hides the secret, so printing a Config for diagnostics can't leak it.
#[derive(Clone, PartialEq, Eq)]
pub struct WriteToken(Arc<str>);

impl WriteToken {
    pub fn new(token: &str) -> Option<Self> {
        let token = token.trim();
        (token.chars().count() >= MIN_WRITE_TOKEN_CHARS).then(|| Self(token.into()))
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl std::fmt::Debug for WriteToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WriteToken(..)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrapeSchedule {
    Market,
    Always,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ConfigError {
    #[error("{0} must be set")]
    Missing(&'static str),
    #[error("{key} has an invalid value {value:?}: {reason}")]
    Invalid {
        key: &'static str,
        value: String,
        reason: &'static str,
    },
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
    }

    /// Takes any key/value source so tests don't touch the process environment.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;

        let bind_addr = parse_or(
            &get,
            "BIND_ADDR",
            "0.0.0.0:8080",
            |v| v.parse().ok(),
            "expected host:port",
        )?;
        let interval_secs: u64 = parse_or(
            &get,
            "SCRAPE_INTERVAL_SECS",
            "300",
            |v| {
                v.parse()
                    .ok()
                    .filter(|n| (MIN_SCRAPE_INTERVAL_SECS..=MAX_SCRAPE_INTERVAL_SECS).contains(n))
            },
            "expected a whole number of seconds from 300 to 3600",
        )?;
        let scraper_enabled = parse_or(
            &get,
            "SCRAPER_ENABLED",
            "true",
            parse_bool,
            "expected true or false",
        )?;

        let scrape_schedule = parse_or(
            &get,
            "SCRAPE_SCHEDULE",
            "market",
            |v| match v.to_ascii_lowercase().as_str() {
                "market" => Some(ScrapeSchedule::Market),
                "always" => Some(ScrapeSchedule::Always),
                _ => None,
            },
            "expected market or always",
        )?;
        let holidays = parse_or(
            &get,
            "MARKET_HOLIDAYS",
            "",
            parse_holidays,
            "expected comma-separated YYYY-MM-DD dates, each optionally followed by :Name",
        )?;
        let trading_days = parse_or(
            &get,
            "MARKET_TRADING_DAYS",
            "",
            |v| parse_holidays(v).map(|days| days.into_iter().map(|(d, _)| d).collect::<Vec<_>>()),
            "expected comma-separated YYYY-MM-DD dates",
        )?;
        let calendar =
            MarketCalendar::new(holidays, trading_days).map_err(|_| ConfigError::Invalid {
                key: "MARKET_TRADING_DAYS",
                value: get("MARKET_TRADING_DAYS").unwrap_or_default(),
                reason: "trading days must be weekdays and must not also be in MARKET_HOLIDAYS",
            })?;

        let write_token = get("PORTFOLIO_TOKEN")
            .map(|v| {
                WriteToken::new(&v).ok_or(ConfigError::Invalid {
                    key: "PORTFOLIO_TOKEN",
                    value: "(hidden)".into(),
                    reason: "expected at least 16 characters",
                })
            })
            .transpose()?;

        Ok(Self {
            database_url,
            bind_addr,
            mse_url: get("MSE_URL").unwrap_or_else(|| DEFAULT_MSE_URL.to_string()),
            scrape_interval: Duration::from_secs(interval_secs),
            scraper_enabled,
            static_dir: get("STATIC_DIR")
                .unwrap_or_else(|| "web/dist".to_string())
                .into(),
            scrape_schedule,
            calendar,
            write_token,
        })
    }
}

fn parse_or<T>(
    get: &impl Fn(&str) -> Option<String>,
    key: &'static str,
    default: &str,
    parse: impl Fn(&str) -> Option<T>,
    reason: &'static str,
) -> Result<T, ConfigError> {
    let value = get(key).unwrap_or_else(|| default.to_string());
    parse(value.trim()).ok_or(ConfigError::Invalid { key, value, reason })
}

fn parse_holidays(v: &str) -> Option<Vec<(NaiveDate, Option<String>)>> {
    v.split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(|item| {
            let (date, name) = match item.split_once(':') {
                Some((date, name)) => (date, Some(name.trim()).filter(|n| !n.is_empty())),
                None => (item, None),
            };
            Some((date.trim().parse().ok()?, name.map(str::to_string)))
        })
        .collect()
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn lookup(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    #[test]
    fn requires_database_url() {
        assert_eq!(
            Config::from_lookup(lookup(&[])).unwrap_err(),
            ConfigError::Missing("DATABASE_URL")
        );
    }

    #[test]
    fn applies_defaults() {
        let cfg = Config::from_lookup(lookup(&[("DATABASE_URL", "postgres://x")])).unwrap();
        assert_eq!(cfg.bind_addr, "0.0.0.0:8080".parse().unwrap());
        assert_eq!(cfg.mse_url, DEFAULT_MSE_URL);
        assert_eq!(cfg.scrape_interval, Duration::from_secs(300));
        assert!(cfg.scraper_enabled);
        assert_eq!(cfg.static_dir, PathBuf::from("web/dist"));
        assert_eq!(cfg.scrape_schedule, ScrapeSchedule::Market);
        assert_eq!(cfg.calendar, MarketCalendar::default());
        assert_eq!(cfg.write_token, None);
    }

    #[test]
    fn reads_overrides() {
        let cfg = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("BIND_ADDR", "127.0.0.1:9000"),
            ("SCRAPE_INTERVAL_SECS", "600"),
            ("SCRAPER_ENABLED", "off"),
        ]))
        .unwrap();
        assert_eq!(cfg.bind_addr.port(), 9000);
        assert_eq!(cfg.scrape_interval, Duration::from_secs(600));
        assert!(!cfg.scraper_enabled);
    }

    #[test]
    fn reads_schedule_and_calendar() {
        let cfg = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("SCRAPE_SCHEDULE", "Always"),
            ("MARKET_HOLIDAYS", "2027-03-10:Eid al-Fitr, 2027-11-02"),
            ("MARKET_TRADING_DAYS", "2027-10-15"),
        ]))
        .unwrap();
        assert_eq!(cfg.scrape_schedule, ScrapeSchedule::Always);
        let date = |s: &str| s.parse::<NaiveDate>().unwrap();
        assert_eq!(
            cfg.calendar,
            MarketCalendar::new(
                [
                    (date("2027-03-10"), Some("Eid al-Fitr".into())),
                    (date("2027-11-02"), None)
                ],
                [date("2027-10-15")],
            )
            .unwrap()
        );
    }

    #[test]
    fn rejects_bad_values() {
        for (key, value) in [
            ("BIND_ADDR", "nope"),
            ("SCRAPE_INTERVAL_SECS", "299"),
            ("SCRAPE_INTERVAL_SECS", "3601"),
            ("SCRAPE_INTERVAL_SECS", "abc"),
            ("SCRAPER_ENABLED", "maybe"),
            ("SCRAPE_SCHEDULE", "sometimes"),
            ("MARKET_HOLIDAYS", "2027-13-01"),
            ("MARKET_TRADING_DAYS", "2027-01-02"),
        ] {
            let err =
                Config::from_lookup(lookup(&[("DATABASE_URL", "postgres://x"), (key, value)]))
                    .unwrap_err();
            assert!(
                matches!(err, ConfigError::Invalid { key: k, .. } if k == key),
                "{key}={value}"
            );
        }

        let overlap = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("MARKET_HOLIDAYS", "2027-01-04"),
            ("MARKET_TRADING_DAYS", "2027-01-04"),
        ]));
        assert!(matches!(
            overlap,
            Err(ConfigError::Invalid {
                key: "MARKET_TRADING_DAYS",
                ..
            })
        ));
    }

    #[test]
    fn reads_the_write_token_without_revealing_it() {
        let secret = "correct-horse-battery";
        let cfg = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("PORTFOLIO_TOKEN", &format!(" {secret} ")),
        ]))
        .unwrap();
        assert_eq!(
            cfg.write_token.as_ref().unwrap().as_bytes(),
            secret.as_bytes()
        );
        assert!(!format!("{cfg:?}").contains(secret));
    }

    #[test]
    fn rejects_a_short_write_token_without_revealing_it() {
        let err = Config::from_lookup(lookup(&[
            ("DATABASE_URL", "postgres://x"),
            ("PORTFOLIO_TOKEN", "fifteen-chars!!"),
        ]))
        .unwrap_err();
        assert!(matches!(
            err,
            ConfigError::Invalid {
                key: "PORTFOLIO_TOKEN",
                ..
            }
        ));
        assert!(!err.to_string().contains("fifteen"));
    }
}
