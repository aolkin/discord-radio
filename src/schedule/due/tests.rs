use super::*;
use chrono::TimeZone;

fn minutely() -> HashMap<GuildId, Arc<Schedule>> {
    let schedule = serde_json::from_value(serde_json::json!({
        "name": "minutely",
        "triggers": [{
            "rrule": "DTSTART:20250101T000000Z\nRRULE:FREQ=MINUTELY",
            "command": {"dj": {"type": "set_config", "config": "default"}},
        }],
    }))
    .unwrap();
    HashMap::from([(GuildId::new(1), Arc::new(schedule))])
}

fn at(minute: u32, second: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2025, 1, 1, 0, minute, second).unwrap()
}

#[test]
fn returns_triggers_in_the_window_in_order() {
    let schedules = minutely();
    let times: Vec<_> = due(&schedules, at(0, 30), at(3, 30))
        .iter()
        .map(|due| due.time)
        .collect();
    assert_eq!(times, [at(1, 0), at(2, 0), at(3, 0)]);
}

#[test]
fn skips_triggers_older_than_the_lateness_limit() {
    let schedules = minutely();
    let first = due(&schedules, at(0, 30), at(20, 0)).remove(0);
    assert_eq!(first.time, at(16, 0));
}
