use chrono::{DateTime, Utc};
use tokio::time::{Instant, sleep};

use crate::calendar::{MarketCalendar, malawi};
use crate::db;
use crate::scraper::MseClient;
use crate::scraper::schedule::{ScrapePlan, nap, next_scrape};
use crate::state::AppState;

pub async fn run(state: AppState, client: MseClient, plan: ScrapePlan) {
    let mut last = None;
    loop {
        wait_until_due(&plan, &state.calendar, last, Utc::now).await;
        last = Some(Instant::now());
        scrape_once(&state, &client).await;
    }
}

/// The interval is timed on the monotonic clock: the wall clock is only for the calendar, so a
/// clock stepped back can't stretch the wait and one stepped forward can't cut it short.
async fn wait_until_due(
    plan: &ScrapePlan,
    calendar: &MarketCalendar,
    last: Option<Instant>,
    wall_clock: impl Fn() -> DateTime<Utc>,
) {
    let mut announced = false;
    loop {
        let now = wall_clock();
        let last = last.map(|at| {
            now - chrono::Duration::from_std(at.elapsed()).expect("elapsed time fits in chrono")
        });
        let (at, wake) = next_scrape(plan, calendar, now, last);
        let Some(wait) = nap(at, now) else { return };
        if !announced && (at - now).to_std().is_ok_and(|w| w > plan.interval) {
            tracing::info!(next = %at.with_timezone(&malawi()), ?wake, "market closed; waiting");
        }
        announced = true;
        sleep(wait).await;
    }
}

pub async fn scrape_once(state: &AppState, client: &MseClient) {
    let result = async {
        let snapshot = client.fetch_snapshot().await.map_err(|e| e.to_string())?;
        if snapshot.as_of > Utc::now() + chrono::Duration::minutes(5) {
            tracing::warn!(as_of = %snapshot.as_of, "the exchange's time is ahead of this host's clock");
        }
        let inserted = db::save_snapshot(&state.pool, &snapshot)
            .await
            .map_err(|e| format!("saving snapshot: {e}"))?;
        tracing::info!(
            as_of = %snapshot.as_of,
            securities = snapshot.quotes.len(),
            new_quotes = inserted,
            "scraped mainboard"
        );
        state.publish(snapshot).await;
        Ok::<(), String>(())
    }
    .await;

    if let Err(e) = &result {
        tracing::error!(error = %e, "scrape failed");
    }
    state.record_scrape(result).await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ScrapeSchedule;
    use std::time::Duration;

    const INTERVAL: Duration = Duration::from_secs(300);

    async fn wait_with_clock_jump(jump: chrono::Duration) -> Duration {
        let plan = ScrapePlan {
            schedule: ScrapeSchedule::Market,
            interval: INTERVAL,
        };
        let scraped_at: DateTime<Utc> = "2027-01-04T08:00:00Z".parse().unwrap();
        let start = Instant::now();
        let wall_clock =
            move || scraped_at + jump + chrono::Duration::from_std(start.elapsed()).unwrap();
        wait_until_due(&plan, &MarketCalendar::default(), Some(start), wall_clock).await;
        start.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn a_clock_stepped_back_does_not_stretch_the_wait() {
        assert_eq!(
            wait_with_clock_jump(-chrono::Duration::hours(1)).await,
            INTERVAL
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_clock_stepped_forward_does_not_cut_the_wait_short() {
        assert_eq!(
            wait_with_clock_jump(chrono::Duration::hours(1)).await,
            INTERVAL
        );
    }
}
