use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Datelike, Days, FixedOffset, NaiveDate, TimeZone, Utc, Weekday};
use serde::Serialize;

/// Malawi has no daylight saving time, so a fixed offset is exact all year.
pub const MALAWI_OFFSET_SECS: i32 = 2 * 3600;

pub const PRE_OPEN: u32 = 9 * 60;
const OPEN: u32 = 9 * 60 + 30;
const CLOSING: u32 = 14 * 60 + 30;
const POST_CLOSE: u32 = 15 * 60;
const SESSION_END: u32 = 17 * 60;
/// The official close is stamped 17:00; by 18:00 it should be on the page.
pub const STATS_DEADLINE: u32 = 18 * 60;

pub fn malawi() -> FixedOffset {
    FixedOffset::east_opt(MALAWI_OFFSET_SECS).expect("offset is in range")
}

pub fn local_date(t: DateTime<Utc>) -> NaiveDate {
    t.with_timezone(&malawi()).date_naive()
}

pub fn at_local(date: NaiveDate, minute_of_day: u32) -> DateTime<Utc> {
    let naive = date
        .and_hms_opt(minute_of_day / 60, minute_of_day % 60, 0)
        .expect("minute of day is below 24 hours");
    malawi()
        .from_local_datetime(&naive)
        .single()
        .expect("fixed offsets have no gaps")
        .with_timezone(&Utc)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    PreOpen,
    Open,
    Closing,
    PostClose,
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Closure {
    Weekend,
    PublicHoliday { name: String },
    Configured { name: Option<String> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhaseWindow {
    pub phase: Phase,
    pub starts_at: DateTime<Utc>,
    pub ends_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionStatus {
    pub phase: Phase,
    pub local_date: NaiveDate,
    pub trading_day: bool,
    pub closure: Option<Closure>,
    pub phase_ends_at: DateTime<Utc>,
    pub next_open: DateTime<Utc>,
    pub refresh_at: DateTime<Utc>,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CalendarError {
    #[error("{0} is a weekend, so it can't be a trading day")]
    WeekendTradingDay(NaiveDate),
    #[error("{0} is listed both as a holiday and as a trading day")]
    Conflict(NaiveDate),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MarketCalendar {
    closed: BTreeMap<NaiveDate, Option<String>>,
    open: BTreeSet<NaiveDate>,
}

impl MarketCalendar {
    pub fn new(
        closed: impl IntoIterator<Item = (NaiveDate, Option<String>)>,
        open: impl IntoIterator<Item = NaiveDate>,
    ) -> Result<Self, CalendarError> {
        let closed: BTreeMap<_, _> = closed.into_iter().collect();
        let open: BTreeSet<_> = open.into_iter().collect();
        if let Some(d) = open.iter().find(|d| is_weekend(**d)) {
            return Err(CalendarError::WeekendTradingDay(*d));
        }
        if let Some(d) = open.iter().find(|d| closed.contains_key(d)) {
            return Err(CalendarError::Conflict(*d));
        }
        Ok(Self { closed, open })
    }

    pub fn closure(&self, date: NaiveDate) -> Option<Closure> {
        if let Some(name) = self.closed.get(&date) {
            return Some(Closure::Configured { name: name.clone() });
        }
        if self.open.contains(&date) {
            return None;
        }
        if let Some((_, name)) = public_holidays(date.year())
            .into_iter()
            .find(|(d, _)| *d == date)
        {
            return Some(Closure::PublicHoliday { name });
        }
        is_weekend(date).then_some(Closure::Weekend)
    }

    pub fn is_trading_day(&self, date: NaiveDate) -> bool {
        self.closure(date).is_none()
    }

    pub fn next_trading_day(&self, after: NaiveDate) -> NaiveDate {
        let mut d = after;
        loop {
            d = d + Days::new(1);
            if self.is_trading_day(d) {
                return d;
            }
        }
    }

    pub fn schedule(&self, date: NaiveDate) -> Option<[PhaseWindow; 4]> {
        if !self.is_trading_day(date) {
            return None;
        }
        let window = |phase, start, end| PhaseWindow {
            phase,
            starts_at: at_local(date, start),
            ends_at: at_local(date, end),
        };
        Some([
            window(Phase::PreOpen, PRE_OPEN, OPEN),
            window(Phase::Open, OPEN, CLOSING),
            window(Phase::Closing, CLOSING, POST_CLOSE),
            window(Phase::PostClose, POST_CLOSE, SESSION_END),
        ])
    }

    pub fn status(&self, now: DateTime<Utc>) -> SessionStatus {
        let date = local_date(now);
        let closure = self.closure(date);
        let next_day_pre_open = || at_local(self.next_trading_day(date), PRE_OPEN);

        let (phase, phase_ends_at) = match self.schedule(date) {
            None => (Phase::Closed, next_day_pre_open()),
            Some(windows) => {
                if now < windows[0].starts_at {
                    (Phase::Closed, windows[0].starts_at)
                } else if let Some(w) = windows.iter().find(|w| now < w.ends_at) {
                    (w.phase, w.ends_at)
                } else {
                    (Phase::Closed, next_day_pre_open())
                }
            }
        };

        let today_open = at_local(date, OPEN);
        let next_open = if closure.is_none() && now < today_open {
            today_open
        } else {
            at_local(self.next_trading_day(date), OPEN)
        };
        let midnight = at_local(date + Days::new(1), 0);
        let deadline = at_local(date, STATS_DEADLINE);
        let stats_due = if closure.is_none() && now < deadline {
            deadline
        } else {
            midnight
        };

        SessionStatus {
            phase,
            local_date: date,
            trading_day: closure.is_none(),
            closure,
            phase_ends_at,
            next_open,
            refresh_at: phase_ends_at.min(midnight).min(stats_due),
        }
    }

    pub fn last_session_due(&self, now: DateTime<Utc>) -> NaiveDate {
        let mut d = local_date(now);
        loop {
            if self.is_trading_day(d) && at_local(d, STATS_DEADLINE) <= now {
                return d;
            }
            d = d - Days::new(1);
        }
    }
}

fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

/// Anonymous Gregorian algorithm (Meeus/Jones/Butcher).
pub fn easter_sunday(year: i32) -> NaiveDate {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    NaiveDate::from_ymd_opt(year, month as u32, day as u32).expect("Easter is a valid date")
}

const FIXED_HOLIDAYS: [(u32, u32, &str); 9] = [
    (1, 1, "New Year's Day"),
    (1, 15, "John Chilembwe Day"),
    (3, 3, "Martyrs' Day"),
    (5, 1, "Labour Day"),
    (5, 14, "Kamuzu Day"),
    (7, 6, "Independence Day"),
    (10, 15, "Mother's Day"),
    (12, 25, "Christmas Day"),
    (12, 26, "Boxing Day"),
];

/// A holiday on a weekend is observed on the next weekday that isn't already a holiday.
/// Easter Saturday is left out: it is always a Saturday, and a substitute for it would
/// wrongly close the Tuesday after Easter.
fn public_holidays(year: i32) -> Vec<(NaiveDate, String)> {
    let easter = easter_sunday(year);
    let mut holidays: Vec<(NaiveDate, String)> = FIXED_HOLIDAYS
        .iter()
        .filter_map(|(m, d, name)| Some((NaiveDate::from_ymd_opt(year, *m, *d)?, name.to_string())))
        .chain([
            (easter - Days::new(2), "Good Friday".to_string()),
            (easter + Days::new(1), "Easter Monday".to_string()),
        ])
        .collect();
    holidays.sort();

    let mut taken: BTreeSet<NaiveDate> = holidays
        .iter()
        .map(|(d, _)| *d)
        .filter(|d| !is_weekend(*d))
        .collect();
    let mut observed = Vec::new();
    for (date, name) in holidays.iter().filter(|(d, _)| is_weekend(*d)) {
        let mut sub = *date;
        while is_weekend(sub) || taken.contains(&sub) {
            sub = sub + Days::new(1);
        }
        taken.insert(sub);
        observed.push((sub, format!("{name} (observed)")));
    }
    holidays.extend(observed);
    holidays
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn builtin() -> MarketCalendar {
        MarketCalendar::default()
    }

    fn holiday_name(cal: &MarketCalendar, date: &str) -> Option<String> {
        match cal.closure(d(date)) {
            Some(Closure::PublicHoliday { name }) => Some(name),
            _ => None,
        }
    }

    #[test]
    fn computes_easter() {
        for (year, date) in [
            (2008, "2008-03-23"),
            (2024, "2024-03-31"),
            (2025, "2025-04-20"),
            (2026, "2026-04-05"),
            (2027, "2027-03-28"),
            (2028, "2028-04-16"),
            (2038, "2038-04-25"),
            (2285, "2285-03-22"),
        ] {
            assert_eq!(easter_sunday(year), d(date), "{year}");
        }
    }

    #[test]
    fn closes_for_easter_but_not_the_tuesday_after() {
        let cal = builtin();
        assert_eq!(
            holiday_name(&cal, "2027-03-26").as_deref(),
            Some("Good Friday")
        );
        assert_eq!(
            holiday_name(&cal, "2027-03-29").as_deref(),
            Some("Easter Monday")
        );
        assert_eq!(cal.closure(d("2027-03-27")), Some(Closure::Weekend));
        assert!(cal.is_trading_day(d("2027-03-30")));
    }

    #[test]
    fn weekend_holidays_move_to_the_next_free_weekday() {
        let cal = builtin();
        for (date, name) in [
            ("2027-05-03", "Labour Day (observed)"),
            ("2027-12-27", "Christmas Day (observed)"),
            ("2027-12-28", "Boxing Day (observed)"),
            ("2022-12-26", "Boxing Day"),
            ("2022-12-27", "Christmas Day (observed)"),
            ("2028-01-03", "New Year's Day (observed)"),
            ("2028-01-17", "John Chilembwe Day (observed)"),
            ("2025-07-07", "Independence Day (observed)"),
        ] {
            assert_eq!(holiday_name(&cal, date).as_deref(), Some(name), "{date}");
        }
        assert!(cal.is_trading_day(d("2027-12-29")));
    }

    #[test]
    fn every_year_gets_a_weekday_for_each_holiday() {
        for year in 2000..=2100 {
            let holidays = public_holidays(year);
            let weekdays: Vec<_> = holidays.iter().filter(|(d, _)| !is_weekend(*d)).collect();
            let unique: BTreeSet<_> = weekdays.iter().map(|(d, _)| *d).collect();
            assert_eq!(unique.len(), weekdays.len(), "{year}: duplicate dates");
            assert_eq!(weekdays.len(), 11, "{year}: one weekday per holiday");
            assert!(holidays.iter().all(|(d, _)| d.year() == year), "{year}");
        }
    }

    #[test]
    fn configured_dates_override_the_built_in_rules() {
        let cal = MarketCalendar::new(
            [
                (d("2027-03-10"), Some("Eid al-Fitr".into())),
                (d("2027-01-02"), None),
            ],
            [d("2027-10-15")],
        )
        .unwrap();
        assert_eq!(
            cal.closure(d("2027-03-10")),
            Some(Closure::Configured {
                name: Some("Eid al-Fitr".into())
            })
        );
        assert_eq!(
            cal.closure(d("2027-01-02")),
            Some(Closure::Configured { name: None })
        );
        assert!(cal.is_trading_day(d("2027-10-15")), "Mother's Day reopened");

        assert_eq!(
            MarketCalendar::new([], [d("2027-01-02")]),
            Err(CalendarError::WeekendTradingDay(d("2027-01-02")))
        );
        assert_eq!(
            MarketCalendar::new([(d("2027-01-04"), None)], [d("2027-01-04")]),
            Err(CalendarError::Conflict(d("2027-01-04")))
        );
    }

    #[test]
    fn phases_follow_the_mse_schedule() {
        let cal = builtin();
        for (now, phase, ends) in [
            (
                "2027-01-04T06:59:59Z",
                Phase::Closed,
                "2027-01-04T07:00:00Z",
            ),
            (
                "2027-01-04T07:00:00Z",
                Phase::PreOpen,
                "2027-01-04T07:30:00Z",
            ),
            (
                "2027-01-04T07:29:59Z",
                Phase::PreOpen,
                "2027-01-04T07:30:00Z",
            ),
            ("2027-01-04T07:30:00Z", Phase::Open, "2027-01-04T12:30:00Z"),
            ("2027-01-04T12:29:59Z", Phase::Open, "2027-01-04T12:30:00Z"),
            (
                "2027-01-04T12:30:00Z",
                Phase::Closing,
                "2027-01-04T13:00:00Z",
            ),
            (
                "2027-01-04T13:00:00Z",
                Phase::PostClose,
                "2027-01-04T15:00:00Z",
            ),
            (
                "2027-01-04T14:59:59Z",
                Phase::PostClose,
                "2027-01-04T15:00:00Z",
            ),
            (
                "2027-01-04T15:00:00Z",
                Phase::Closed,
                "2027-01-05T07:00:00Z",
            ),
        ] {
            let st = cal.status(utc(now));
            assert_eq!((st.phase, st.phase_ends_at), (phase, utc(ends)), "{now}");
        }
    }

    #[test]
    fn offset_is_the_same_all_year() {
        assert_eq!(at_local(d("2027-01-04"), OPEN), utc("2027-01-04T07:30:00Z"));
        assert_eq!(at_local(d("2027-07-05"), OPEN), utc("2027-07-05T07:30:00Z"));
    }

    #[test]
    fn status_uses_the_malawi_date() {
        let st = builtin().status(utc("2027-01-03T22:30:00Z"));
        assert_eq!(st.local_date, d("2027-01-04"));
        assert!(st.trading_day);
        assert_eq!(st.phase, Phase::Closed);
        assert_eq!(st.phase_ends_at, utc("2027-01-04T07:00:00Z"));
    }

    #[test]
    fn status_over_christmas_skips_to_the_next_session() {
        let st = builtin().status(utc("2027-12-24T15:00:00Z"));
        assert_eq!(st.next_open, utc("2027-12-29T07:30:00Z"));
        assert_eq!(
            st.refresh_at,
            utc("2027-12-24T16:00:00Z"),
            "refreshes when the close is due"
        );

        let holiday = builtin().status(utc("2027-12-27T10:00:00Z"));
        assert!(!holiday.trading_day);
        assert_eq!(
            holiday.closure,
            Some(Closure::PublicHoliday {
                name: "Christmas Day (observed)".into()
            })
        );
    }

    #[test]
    fn refreshes_when_the_days_close_becomes_due() {
        assert_eq!(
            builtin().status(utc("2027-01-04T15:05:00Z")).refresh_at,
            utc("2027-01-04T16:00:00Z")
        );
        assert_eq!(
            builtin().status(utc("2027-01-04T16:05:00Z")).refresh_at,
            utc("2027-01-04T22:00:00Z")
        );
    }

    #[test]
    fn last_session_due_waits_for_the_stats_deadline() {
        let cal = builtin();
        assert_eq!(
            cal.last_session_due(utc("2027-01-04T15:59:00Z")),
            d("2026-12-31")
        );
        assert_eq!(
            cal.last_session_due(utc("2027-01-04T16:00:00Z")),
            d("2027-01-04")
        );
    }
}
