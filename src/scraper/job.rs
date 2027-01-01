use chrono::Utc;
use tokio::time::sleep;

use crate::calendar::malawi;
use crate::db;
use crate::scraper::MseClient;
use crate::scraper::schedule::{ScrapePlan, nap, next_scrape};
use crate::state::AppState;

pub async fn run(state: AppState, client: MseClient, plan: ScrapePlan) {
    let mut last = None;
    loop {
        let mut announced = false;
        loop {
            let now = Utc::now();
            let (at, wake) = next_scrape(&plan, &state.calendar, now, last);
            let Some(wait) = nap(at, now) else { break };
            if !announced && (at - now).to_std().is_ok_and(|w| w > plan.interval) {
                tracing::info!(next = %at.with_timezone(&malawi()), ?wake, "market closed; waiting");
            }
            announced = true;
            sleep(wait).await;
        }
        last = Some(Utc::now());
        scrape_once(&state, &client).await;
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
