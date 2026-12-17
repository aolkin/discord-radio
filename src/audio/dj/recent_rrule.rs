use chrono::{
    DateTime, Datelike, Days, Months, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Timelike, Utc,
};
use rrule::{Frequency, RRule, RRuleSet, Tz};

// The rrule crate iterates from DTSTART, so a rule started years ago would
// walk every period since. Each rule is searched from a start rebased close
// to `from` instead. RDATEs are searched from the original start.
pub fn next_from(rule_set: &RRuleSet, from: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let dt_start = *rule_set.get_dt_start();
    let exdates = rule_set.get_exdate().clone();
    let rdates = (!rule_set.get_rdate().is_empty()).then(|| {
        RRuleSet::new(dt_start)
            .set_rdates(rule_set.get_rdate().clone())
            .set_exdates(exdates.clone())
    });
    rule_set
        .get_rrule()
        .iter()
        .map(|rule| {
            RRuleSet::new(rebased_start(rule, dt_start, from))
                .rrule(rule.clone())
                .set_exdates(exdates.clone())
        })
        .chain(rdates)
        .filter_map(|rule_set| {
            (&rule_set.limit())
                .into_iter()
                .map(|time| time.with_timezone(&Utc))
                .find(|time| *time >= from)
        })
        .min()
}

// Backs `from` off before counting periods so that a UTC offset change near
// `from` cannot put the rebased start after an occurrence that is still ahead.
const DST_MARGIN: TimeDelta = TimeDelta::hours(3);

// Returns a start for `rule` at the beginning of a period shortly before `from`.
// Skipping a multiple of INTERVAL periods keeps the rule's INTERVAL phase.
// COUNT counts from the original start, so those rules keep it. The period one
// INTERVAL earlier is the fallback when the local start time does not exist
// (a DST gap).
fn rebased_start(rule: &RRule, dt_start: DateTime<Tz>, from: DateTime<Utc>) -> DateTime<Tz> {
    if rule.get_count().is_some() {
        return dt_start;
    }
    let timezone = dt_start.timezone();
    let start = dt_start.naive_local();
    let interval = i64::from(rule.get_interval().max(1));
    let elapsed = period_index(
        rule,
        from.with_timezone(&timezone).naive_local() - DST_MARGIN,
    ) - period_index(rule, start);
    let skipped = elapsed.div_euclid(interval) * interval;
    [skipped, skipped - interval]
        .into_iter()
        .filter(|periods| *periods > 0)
        .find_map(|periods| {
            timezone
                .from_local_datetime(&period_start(rule, start, periods)?)
                .earliest()
        })
        .unwrap_or(dt_start)
}

fn week_start(rule: &RRule, date: NaiveDate) -> NaiveDate {
    date - Days::new(date.weekday().days_since(rule.get_week_start()).into())
}

// Numbers the rule's periods (years, months, weeks, days, hours, ...) so the
// difference of two indexes is the number of periods between them.
fn period_index(rule: &RRule, time: NaiveDateTime) -> i64 {
    let seconds = time.and_utc().timestamp();
    match rule.get_freq() {
        Frequency::Yearly => time.year().into(),
        Frequency::Monthly => i64::from(time.year()) * 12 + i64::from(time.month0()),
        Frequency::Weekly => {
            i64::from(week_start(rule, time.date()).num_days_from_ce()).div_euclid(7)
        }
        Frequency::Daily => time.date().num_days_from_ce().into(),
        Frequency::Hourly => seconds.div_euclid(3600),
        Frequency::Minutely => seconds.div_euclid(60),
        Frequency::Secondly => seconds,
    }
}

// Midnight, or the top of the hour or minute, that begins the period `periods`
// after the one containing `start`.
fn period_start(rule: &RRule, start: NaiveDateTime, periods: i64) -> Option<NaiveDateTime> {
    let midnight = |date: NaiveDate| date.and_hms_opt(0, 0, 0);
    match rule.get_freq() {
        Frequency::Yearly => midnight(NaiveDate::from_ymd_opt(
            start.year().checked_add(periods.try_into().ok()?)?,
            1,
            1,
        )?),
        Frequency::Monthly => midnight(
            start
                .date()
                .with_day(1)?
                .checked_add_months(Months::new(periods.try_into().ok()?))?,
        ),
        Frequency::Weekly => midnight(
            week_start(rule, start.date())
                .checked_add_days(Days::new(periods.checked_mul(7)?.try_into().ok()?))?,
        ),
        Frequency::Daily => midnight(
            start
                .date()
                .checked_add_days(Days::new(periods.try_into().ok()?))?,
        ),
        Frequency::Hourly => start
            .with_minute(0)?
            .with_second(0)?
            .checked_add_signed(TimeDelta::try_hours(periods)?),
        Frequency::Minutely => start
            .with_second(0)?
            .checked_add_signed(TimeDelta::try_minutes(periods)?),
        Frequency::Secondly => start.checked_add_signed(TimeDelta::try_seconds(periods)?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn parse(text: &str) -> RRuleSet {
        RRuleSet::from_str(text).unwrap()
    }

    fn full_iteration(rule_set: &RRuleSet, from: DateTime<Utc>) -> Option<DateTime<Utc>> {
        (&rule_set.clone().limit())
            .into_iter()
            .map(|time| time.with_timezone(&Utc))
            .find(|time| *time >= from)
    }

    #[test]
    fn matches_iterating_from_dtstart() {
        let rules = [
            "DTSTART;TZID=America/New_York:20230101T093000\nRRULE:FREQ=DAILY;INTERVAL=3",
            "DTSTART;TZID=America/New_York:20230102T020000\nRRULE:FREQ=DAILY",
            "DTSTART;TZID=Europe/Berlin:20230105T180000\nRRULE:FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=MO,WE,FR",
            "DTSTART;TZID=Australia/Sydney:20230131T080000\nRRULE:FREQ=MONTHLY;BYMONTHDAY=31",
            "DTSTART;TZID=America/Chicago:20230127T230000\nRRULE:FREQ=MONTHLY;INTERVAL=5;BYDAY=-1FR",
            "DTSTART;TZID=Asia/Tokyo:20200229T120000\nRRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29",
            "DTSTART:20250801T000000Z\nRRULE:FREQ=HOURLY;INTERVAL=5",
            "DTSTART;TZID=America/New_York:20230101T093000\nRRULE:FREQ=DAILY;INTERVAL=2\nRRULE:FREQ=WEEKLY;BYDAY=SA\nEXDATE;TZID=America/New_York:20250308T093000\nRDATE;TZID=America/New_York:20250310T031500",
        ];
        let froms = [
            utc(2025, 1, 1, 0, 0),
            utc(2025, 3, 9, 6, 59),
            utc(2025, 3, 9, 7, 0),
            utc(2025, 11, 2, 5, 30),
            utc(2025, 11, 2, 6, 30),
            utc(2026, 3, 8, 8, 0),
            utc(2026, 12, 17, 6, 11),
        ];
        for text in rules {
            let rule_set = parse(text);
            for from in froms {
                assert_eq!(
                    next_from(&rule_set, from),
                    full_iteration(&rule_set, from),
                    "{text} from {from}"
                );
            }
        }
    }

    #[test]
    fn keeps_interval_phase_far_from_dtstart() {
        let rule_set = parse("DTSTART:20000101T060000Z\nRRULE:FREQ=DAILY;INTERVAL=7");
        let from = utc(2026, 12, 17, 0, 0);
        let next = next_from(&rule_set, from).unwrap();
        assert_eq!(next, utc(2026, 12, 19, 6, 0));
        assert_eq!(
            (next - utc(2000, 1, 1, 6, 0)).num_days() % 7,
            0,
            "occurrence must fall on a multiple of INTERVAL days from DTSTART"
        );
        assert_eq!(next_from(&rule_set, from), full_iteration(&rule_set, from));
    }

    #[test]
    fn count_rules_keep_the_original_start() {
        let rule_set = parse("DTSTART:20250101T090000Z\nRRULE:FREQ=DAILY;COUNT=10");
        assert_eq!(
            next_from(&rule_set, utc(2025, 1, 5, 12, 0)),
            Some(utc(2025, 1, 6, 9, 0))
        );
        assert_eq!(
            next_from(&rule_set, utc(2025, 1, 10, 9, 0)),
            Some(utc(2025, 1, 10, 9, 0))
        );
        assert_eq!(next_from(&rule_set, utc(2025, 1, 10, 9, 1)), None);
        assert_eq!(next_from(&rule_set, utc(2026, 12, 17, 0, 0)), None);
    }

    #[test]
    fn falls_back_when_the_period_start_does_not_exist() {
        // Havana skips 00:00-01:00 on 2025-03-09, so that day has no midnight to start from.
        for interval in [1, 2] {
            let rule_set = parse(&format!(
                "DTSTART;TZID=America/Havana:20240101T003000\nRRULE:FREQ=DAILY;INTERVAL={interval}"
            ));
            for from in [
                utc(2025, 3, 9, 4, 0),
                utc(2025, 3, 9, 6, 0),
                utc(2025, 3, 9, 7, 30),
                utc(2025, 3, 9, 8, 0),
                utc(2025, 3, 10, 6, 0),
                utc(2025, 3, 11, 6, 0),
            ] {
                assert_eq!(
                    next_from(&rule_set, from),
                    full_iteration(&rule_set, from),
                    "INTERVAL={interval} from {from}"
                );
            }
        }
    }

    #[test]
    fn rebases_to_the_previous_period_when_the_period_start_does_not_exist() {
        let rule_set = parse("DTSTART;TZID=America/Havana:20240101T003000\nRRULE:FREQ=DAILY");
        let dt_start = *rule_set.get_dt_start();
        let rebased = rebased_start(&rule_set.get_rrule()[0], dt_start, utc(2025, 3, 9, 7, 30));
        assert_eq!(rebased.with_timezone(&Utc), utc(2025, 3, 8, 5, 0));
    }
}
