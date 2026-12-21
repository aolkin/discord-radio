use crate::schedule::recent_rrule;
use axum::Json as AxumJson;
use chrono::{DateTime, Utc};
use rrule::RRuleSet;

pub async fn next_runs(
    AxumJson(rules): AxumJson<Vec<String>>,
) -> AxumJson<Vec<Option<DateTime<Utc>>>> {
    let now = Utc::now();
    AxumJson(
        rules
            .iter()
            .map(|rule| {
                rule.parse::<RRuleSet>()
                    .ok()
                    .and_then(|rule_set| recent_rrule::next_from(&rule_set, now))
            })
            .collect(),
    )
}
