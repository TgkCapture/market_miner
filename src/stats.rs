use chrono::{Datelike, Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::market::round;

#[derive(Debug, Clone, PartialEq)]
pub struct DailyClose {
    pub date: NaiveDate,
    pub close: f64,
    pub volume: f64,
    pub turnover: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Period {
    #[serde(rename = "1w")]
    Week,
    #[serde(rename = "1m")]
    Month,
    #[serde(rename = "3m")]
    Quarter,
    #[serde(rename = "ytd")]
    YearToDate,
    #[serde(rename = "1y")]
    Year,
    #[serde(rename = "all")]
    All,
}

impl Period {
    pub const ALL: [Period; 6] = [
        Period::Week,
        Period::Month,
        Period::Quarter,
        Period::YearToDate,
        Period::Year,
        Period::All,
    ];

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|p| p.as_str().eq_ignore_ascii_case(s))
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Period::Week => "1w",
            Period::Month => "1m",
            Period::Quarter => "3m",
            Period::YearToDate => "ytd",
            Period::Year => "1y",
            Period::All => "all",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Performance {
    pub period: Period,
    pub from: NaiveDate,
    pub from_close: f64,
    pub change: f64,
    pub change_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PricePoint {
    pub date: NaiveDate,
    pub close: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SecurityStats {
    pub date: NaiveDate,
    pub close: f64,
    pub first_session: NaiveDate,
    pub sessions_recorded: usize,
    pub high_52w: PricePoint,
    pub low_52w: PricePoint,
    pub all_time_high: PricePoint,
    pub all_time_low: PricePoint,
    pub performance: Vec<Performance>,
    pub recent_sessions: usize,
    pub sessions_traded: usize,
    pub avg_volume: f64,
    pub avg_turnover: f64,
    pub last_traded: Option<NaiveDate>,
}

pub const RECENT_SESSIONS: usize = 20;

/// Measured from the last session on or before the period start, so there's no return until the
/// history reaches back that far. YTD starts from the previous year's final close.
pub fn performance(series: &[DailyClose], period: Period) -> Option<Performance> {
    let latest = series.last()?;
    let reference = match period {
        Period::All => series.first(),
        Period::YearToDate => {
            let jan_first = NaiveDate::from_ymd_opt(latest.date.year(), 1, 1)?;
            series.iter().rev().find(|d| d.date < jan_first)
        }
        _ => {
            let start = period_start(latest.date, period)?;
            series.iter().rev().find(|d| d.date <= start)
        }
    }?;
    if reference.date == latest.date {
        return None;
    }
    let change = round(latest.close - reference.close, 4);
    let change_pct = if reference.close == 0.0 {
        0.0
    } else {
        round(change / reference.close * 100.0, 4)
    };
    Some(Performance {
        period,
        from: reference.date,
        from_close: reference.close,
        change,
        change_pct,
    })
}

fn period_start(latest: NaiveDate, period: Period) -> Option<NaiveDate> {
    match period {
        Period::Week => latest.checked_sub_days(chrono::Days::new(7)),
        Period::Month => latest.checked_sub_months(Months::new(1)),
        Period::Quarter => latest.checked_sub_months(Months::new(3)),
        Period::Year => latest.checked_sub_months(Months::new(12)),
        Period::YearToDate | Period::All => None,
    }
}

pub fn security_stats(series: &[DailyClose]) -> Option<SecurityStats> {
    let latest = series.last()?;
    let year_ago = latest.date.checked_sub_months(Months::new(12))?;
    let last_year: Vec<&DailyClose> = series.iter().filter(|d| d.date > year_ago).collect();
    let recent = &series[series.len().saturating_sub(RECENT_SESSIONS)..];
    let count = recent.len() as f64;

    Some(SecurityStats {
        date: latest.date,
        close: latest.close,
        first_session: series[0].date,
        sessions_recorded: series.len(),
        high_52w: extreme(last_year.iter().copied(), |a, b| a > b)?,
        low_52w: extreme(last_year.iter().copied(), |a, b| a < b)?,
        all_time_high: extreme(series.iter(), |a, b| a > b)?,
        all_time_low: extreme(series.iter(), |a, b| a < b)?,
        performance: Period::ALL
            .into_iter()
            .filter_map(|p| performance(series, p))
            .collect(),
        recent_sessions: recent.len(),
        sessions_traded: recent.iter().filter(|d| d.volume > 0.0).count(),
        avg_volume: round(recent.iter().map(|d| d.volume).sum::<f64>() / count, 2),
        avg_turnover: round(recent.iter().map(|d| d.turnover).sum::<f64>() / count, 2),
        last_traded: series.iter().rev().find(|d| d.volume > 0.0).map(|d| d.date),
    })
}

fn extreme<'a>(
    days: impl Iterator<Item = &'a DailyClose>,
    better: impl Fn(f64, f64) -> bool,
) -> Option<PricePoint> {
    days.fold(None, |best: Option<&DailyClose>, d| match best {
        Some(b) if better(b.close, d.close) => Some(b),
        _ => Some(d),
    })
    .map(|d| PricePoint {
        date: d.date,
        close: d.close,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(date: &str, close: f64, volume: f64) -> DailyClose {
        DailyClose {
            date: date.parse().unwrap(),
            close,
            volume,
            turnover: close * volume,
        }
    }

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn series() -> Vec<DailyClose> {
        vec![
            day("2025-11-15", 80.0, 100.0),
            day("2025-12-31", 90.0, 0.0),
            day("2026-06-30", 120.0, 50.0),
            day("2026-10-20", 110.0, 0.0),
            day("2026-11-13", 95.0, 10.0),
            day("2026-11-20", 100.0, 0.0),
        ]
    }

    #[test]
    fn parses_periods() {
        assert_eq!(Period::parse("1M"), Some(Period::Month));
        assert_eq!(Period::parse("ytd"), Some(Period::YearToDate));
        assert_eq!(Period::parse("2w"), None);
        assert_eq!(
            serde_json::to_string(&Period::Quarter).unwrap(),
            "\"3m\"",
            "serialises the same token it parses"
        );
    }

    #[test]
    fn returns_use_last_close_on_or_before_period_start() {
        let s = series();
        let week = performance(&s, Period::Week).unwrap();
        assert_eq!(week.from, date("2026-11-13"));
        assert_eq!((week.change, week.change_pct), (5.0, 5.2632));

        let month = performance(&s, Period::Month).unwrap();
        assert_eq!(month.from, date("2026-10-20"));
        assert_eq!(month.change_pct, -9.0909);

        let all = performance(&s, Period::All).unwrap();
        assert_eq!((all.from, all.change_pct), (date("2025-11-15"), 25.0));
    }

    #[test]
    fn year_return_needs_a_full_year_of_history() {
        let year = performance(&series(), Period::Year).unwrap();
        assert_eq!((year.from, year.change_pct), (date("2025-11-15"), 25.0));
    }

    #[test]
    fn ytd_compares_with_previous_year_final_close() {
        let ytd = performance(&series(), Period::YearToDate).unwrap();
        assert_eq!(ytd.from, date("2025-12-31"));
        assert_eq!(ytd.change, 10.0);
    }

    #[test]
    fn returns_need_history_reaching_the_period_start() {
        assert_eq!(performance(&series()[1..], Period::Year), None);
        assert_eq!(performance(&series()[2..], Period::YearToDate), None);
        assert_eq!(performance(&series()[5..], Period::All), None);
        assert_eq!(performance(&[], Period::Week), None);
    }

    #[test]
    fn stats_cover_ranges_and_trading_activity() {
        let st = security_stats(&series()).unwrap();
        assert_eq!((st.date, st.close), (date("2026-11-20"), 100.0));
        assert_eq!(
            st.high_52w,
            PricePoint {
                date: date("2026-06-30"),
                close: 120.0
            }
        );
        assert_eq!(
            st.low_52w,
            PricePoint {
                date: date("2025-12-31"),
                close: 90.0
            }
        );
        assert_eq!(st.all_time_low.close, 80.0, "older than 52 weeks");
        assert_eq!(st.sessions_recorded, 6);
        assert_eq!((st.recent_sessions, st.sessions_traded), (6, 3));
        assert_eq!(st.avg_volume, 26.67);
        assert_eq!(st.last_traded, Some(date("2026-11-13")));
        assert_eq!(
            st.performance.iter().map(|p| p.period).collect::<Vec<_>>(),
            [
                Period::Week,
                Period::Month,
                Period::Quarter,
                Period::YearToDate,
                Period::Year,
                Period::All
            ]
        );
    }

    #[test]
    fn stats_of_empty_series_is_none() {
        assert_eq!(security_stats(&[]), None);
    }
}
