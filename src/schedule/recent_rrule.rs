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
mod tests;
