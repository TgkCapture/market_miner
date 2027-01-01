use std::time::Duration;

use chrono::{DateTime, Datelike, Days, Utc, Weekday};

use crate::calendar::{MarketCalendar, PRE_OPEN, STATS_DEADLINE, at_local, local_date};
use crate::config::ScrapeSchedule;

#[derive(Debug, Clone, Copy)]
pub struct ScrapePlan {
    pub schedule: ScrapeSchedule,
    pub interval: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wake {
    Startup,
    Interval,
    WindowStart,
    Deadline,
}

/// Long waits are taken in naps so a suspended host or a clock jump can't oversleep a session.
pub const MAX_NAP: Duration = Duration::from_secs(600);

/// On trading days: every interval from 09:00 to 18:00 Malawi time. On every weekday, holidays
/// included: one scrape at or after 18:00, so a holiday the calendar gets wrong never loses a
/// day's close. Two scrapes are never closer together than the interval.
pub fn next_scrape(
    plan: &ScrapePlan,
    calendar: &MarketCalendar,
    now: DateTime<Utc>,
    last: Option<DateTime<Utc>>,
) -> (DateTime<Utc>, Wake) {
    let Some(last) = last else {
        return (now, Wake::Startup);
    };
    let interval = chrono::Duration::from_std(plan.interval).expect("interval fits in chrono");
    let earliest = last.min(now) + interval;
    if plan.schedule == ScrapeSchedule::Always {
        return (earliest, Wake::Interval);
    }

    let mut date = local_date(earliest);
    loop {
        if !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
            let window_start = at_local(date, PRE_OPEN);
            let deadline = at_local(date, STATS_DEADLINE);
            if calendar.is_trading_day(date) && earliest < deadline {
                return if earliest < window_start {
                    (window_start, Wake::WindowStart)
                } else {
                    (earliest, Wake::Interval)
                };
            }
            if last < deadline {
                return (deadline.max(earliest), Wake::Deadline);
            }
        }
        date = date + Days::new(1);
    }
}

pub fn nap(until: DateTime<Utc>, now: DateTime<Utc>) -> Option<Duration> {
    let remaining = (until - now).to_std().ok().filter(|d| !d.is_zero())?;
    Some(remaining.min(MAX_NAP))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::malawi;
    use chrono::{NaiveDate, Timelike};

    fn utc(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn market() -> ScrapePlan {
        ScrapePlan {
            schedule: ScrapeSchedule::Market,
            interval: Duration::from_secs(300),
        }
    }

    fn next(now: &str, last: &str) -> (DateTime<Utc>, Wake) {
        next_scrape(
            &market(),
            &MarketCalendar::default(),
            utc(now),
            Some(utc(last)),
        )
    }

    #[test]
    fn scrapes_at_startup() {
        let now = utc("2027-01-02T10:00:00Z");
        assert_eq!(
            next_scrape(&market(), &MarketCalendar::default(), now, None),
            (now, Wake::Startup)
        );
    }

    #[test]
    fn follows_the_interval_during_the_session() {
        assert_eq!(
            next("2027-01-04T08:00:00Z", "2027-01-04T08:00:00Z"),
            (utc("2027-01-04T08:05:00Z"), Wake::Interval)
        );
    }

    #[test]
    fn waits_for_the_window_before_nine() {
        assert_eq!(
            next("2027-01-04T04:00:00Z", "2027-01-04T04:00:00Z"),
            (utc("2027-01-04T07:00:00Z"), Wake::WindowStart)
        );
    }

    #[test]
    fn checks_once_after_the_stats_deadline_then_sleeps() {
        assert_eq!(
            next("2027-01-04T15:57:00Z", "2027-01-04T15:57:00Z"),
            (utc("2027-01-04T16:02:00Z"), Wake::Deadline)
        );
        assert_eq!(
            next("2027-01-04T16:02:00Z", "2027-01-04T16:02:00Z"),
            (utc("2027-01-05T07:00:00Z"), Wake::WindowStart)
        );
    }

    #[test]
    fn skips_the_weekend() {
        assert_eq!(
            next("2027-01-08T16:00:00Z", "2027-01-08T16:00:00Z"),
            (utc("2027-01-11T07:00:00Z"), Wake::WindowStart)
        );
    }

    #[test]
    fn holiday_weekdays_get_only_the_deadline_check() {
        assert_eq!(
            next("2027-12-24T16:00:00Z", "2027-12-24T16:00:00Z"),
            (utc("2027-12-27T16:00:00Z"), Wake::Deadline)
        );
        assert_eq!(
            next("2027-12-27T16:00:00Z", "2027-12-27T16:00:00Z"),
            (utc("2027-12-28T16:00:00Z"), Wake::Deadline)
        );
        assert_eq!(
            next("2027-12-28T16:00:00Z", "2027-12-28T16:00:00Z"),
            (utc("2027-12-29T07:00:00Z"), Wake::WindowStart)
        );
    }

    #[test]
    fn always_ignores_the_calendar() {
        let plan = ScrapePlan {
            schedule: ScrapeSchedule::Always,
            ..market()
        };
        let sat = utc("2027-01-02T12:00:00Z");
        assert_eq!(
            next_scrape(&plan, &MarketCalendar::default(), sat, Some(sat)),
            (utc("2027-01-02T12:05:00Z"), Wake::Interval)
        );
    }

    #[test]
    fn a_clock_that_went_backwards_still_waits_an_interval() {
        assert_eq!(
            next("2027-01-04T08:00:00Z", "2027-01-04T09:00:00Z"),
            (utc("2027-01-04T08:05:00Z"), Wake::Interval)
        );
    }

    #[test]
    fn naps_are_capped() {
        let now = utc("2027-01-04T08:00:00Z");
        assert_eq!(nap(now, now), None);
        assert_eq!(nap(now - chrono::Duration::seconds(1), now), None);
        assert_eq!(
            nap(now + chrono::Duration::seconds(90), now),
            Some(Duration::from_secs(90))
        );
        assert_eq!(nap(now + chrono::Duration::hours(5), now), Some(MAX_NAP));
    }

    #[test]
    fn a_year_of_scraping_stays_polite_and_catches_every_close() {
        let calendar = MarketCalendar::default();
        let end = utc("2028-01-01T00:00:00Z");
        let mut now = utc("2027-01-01T00:00:00Z");
        let mut last = None;
        let mut runs = Vec::new();
        loop {
            let (at, _) = next_scrape(&market(), &calendar, now, last);
            if at >= end {
                break;
            }
            runs.push(at);
            now = at;
            last = Some(at);
        }

        for pair in runs.windows(2) {
            assert!(
                pair[1] - pair[0] >= chrono::Duration::seconds(300),
                "{pair:?}"
            );
        }
        let local = |t: &DateTime<Utc>| t.with_timezone(&malawi());
        let mut day = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
        while day.year() == 2027 {
            let today: Vec<_> = runs[1..]
                .iter()
                .filter(|t| local(t).date_naive() == day)
                .collect();
            let after_deadline = today.iter().filter(|t| local(t).hour() >= 18).count();
            match day.weekday() {
                Weekday::Sat | Weekday::Sun => assert!(today.is_empty(), "{day}"),
                _ if calendar.is_trading_day(day) => {
                    assert!(today.iter().all(|t| local(t).hour() >= 9), "{day}");
                    assert_eq!(after_deadline, 1, "{day}");
                }
                _ => assert_eq!(
                    today.len(),
                    1,
                    "{day}: holiday gets only the deadline check"
                ),
            }
            day = day + Days::new(1);
        }
    }
}
