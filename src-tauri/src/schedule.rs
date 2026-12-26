//! When a library title is expected to get its next chapter (Mihon's "smart update" / fetch
//! interval), worked out from its chapters' release days. Ported from the old Kotlin app's
//! ReleaseSchedule.kt, with its every-N-days pattern only (no weekday / monthly / batch detection).
//!
//! Used by the Upcoming screen, a title's "next update" button, and the update rule that skips
//! titles not due for a chapter yet. A per-title interval the user sets (`fetchIntervalBySeries`)
//! replaces the estimate. Nothing is stored: it's worked out again from the chapters each time.
use chrono::{Duration, NaiveDate, TimeZone};

pub const MAX_INTERVAL: i64 = 28;
const DEFAULT_INTERVAL: i64 = 7;
const HIATUS_CYCLES: i64 = 4;
const MIN_RELEASES: usize = 3;
const FEW_CHAPTERS: usize = 8;
const FEW_CHAPTERS_RELEASES: usize = 3;
const RECENT_RELEASES: usize = 10;
const PHASE_RELEASES: usize = 5;

#[derive(Debug, Clone, PartialEq)]
pub struct Schedule {
    /// Days between releases.
    pub interval: i64,
    /// The most recent release day, which the next ones are counted from.
    pub last_release: Option<NaiveDate>,
    /// A day releases fall on (every `interval` days from it, both ways).
    on_schedule: NaiveDate,
    /// Days past the expected day a release can still come, from how late recent ones were.
    lateness: i64,
    /// Checks spread out once releases stop coming (not for an interval the user set).
    backs_off: bool,
    /// Lengths in days of earlier breaks, which a break like a season's end may last again.
    past_breaks: Vec<i64>,
    /// The user set the interval.
    pub custom: bool,
}

fn days_until(from: NaiveDate, to: NaiveDate) -> i64 {
    (to - from).num_days()
}

fn plus(d: NaiveDate, days: i64) -> NaiveDate {
    d + Duration::days(days)
}

impl Schedule {
    /// Every `interval` days the user chose, counted from the last release (or today).
    pub fn fixed(interval: i64, last_release: Option<NaiveDate>, today: NaiveDate) -> Self {
        let interval = interval.clamp(1, MAX_INTERVAL);
        let anchor = last_release.unwrap_or(today);
        Schedule { interval, last_release: Some(anchor), on_schedule: anchor, lateness: 0, backs_off: false, past_breaks: vec![], custom: true }
    }

    /// Estimates the schedule from chapters' (upload, fetch) dates in ms (0 = unknown): their
    /// recent release days by upload date, or else by the day an update found them.
    pub fn estimate(dates: &[(i64, i64)], today: NaiveDate, day_of: impl Fn(i64) -> NaiveDate) -> Self {
        let recent = if dates.len() <= FEW_CHAPTERS { FEW_CHAPTERS_RELEASES } else { RECENT_RELEASES };
        // Sources that date chapters ahead of their release would pull the schedule into the future.
        let latest_plausible = plus(today, 1);
        let release_days = |ms: &mut dyn Iterator<Item = i64>| -> Vec<NaiveDate> {
            let mut days: Vec<NaiveDate> = ms.filter(|&t| t > 0).map(&day_of).filter(|d| *d <= latest_plausible).collect();
            days.sort_unstable_by(|a, b| b.cmp(a));
            days.dedup();
            days
        };
        let uploads = release_days(&mut dates.iter().map(|d| d.0));
        let fetches = release_days(&mut dates.iter().map(|d| d.1));
        let history = if uploads.len() >= MIN_RELEASES {
            uploads
        } else if fetches.len() >= MIN_RELEASES {
            fetches
        } else {
            let last = uploads.first().or(fetches.first()).copied();
            return Schedule {
                interval: DEFAULT_INTERVAL,
                last_release: last,
                on_schedule: last.unwrap_or(today),
                lateness: 0,
                backs_off: true,
                past_breaks: vec![],
                custom: false,
            };
        };
        let days = &history[..history.len().min(recent)];
        let mut gaps: Vec<i64> = days.windows(2).map(|w| days_until(w[1], w[0])).collect();
        gaps.sort_unstable();
        let median = gaps[(gaps.len() - 1) / 2];
        let interval = median.clamp(1, MAX_INTERVAL);
        Schedule {
            interval,
            last_release: Some(days[0]),
            on_schedule: median_phase(&days[..days.len().min(PHASE_RELEASES)], interval),
            lateness: (gaps[gaps.len() - 1] - interval).clamp(0, interval / 2),
            backs_off: true,
            past_breaks: history.windows(2).map(|w| days_until(w[1], w[0])).filter(|&g| g > interval * HIATUS_CYCLES).collect(),
            custom: false,
        }
    }

    /// The first expected release day after `d`.
    fn next_after(&self, d: NaiveDate) -> NaiveDate {
        plus(d, self.interval - days_until(self.on_schedule, d).rem_euclid(self.interval))
    }

    /// The last expected release day before `d`.
    fn previous_before(&self, d: NaiveDate) -> NaiveDate {
        plus(d, -((days_until(self.on_schedule, d) - 1).rem_euclid(self.interval) + 1))
    }

    /// The expected release day closest to `d`, which a release on `d` stands in for. Halfway
    /// counts as late, so the next check comes sooner.
    fn nearest(&self, d: NaiveDate) -> NaiveDate {
        let before = self.previous_before(plus(d, 1));
        let after = self.next_after(plus(d, -1));
        if days_until(before, d) <= days_until(d, after) { before } else { after }
    }

    /// The next day to check for a release, as of `today` (today counts, so a due release keeps
    /// being checked for). Without any release to go by, that's today.
    pub fn next_check(&self, today: NaiveDate) -> NaiveDate {
        let Some(anchor) = self.last_release else { return today };
        let since = days_until(anchor, today);
        let on_break = self.backs_off && since > self.interval * HIATUS_CYCLES;
        // Around when earlier breaks ended, this one likely ends too: the schedule holds again.
        if on_break && !self.past_breaks.iter().any(|&b| (b - self.interval..=b + self.interval).contains(&since)) {
            // Past a few missed releases the schedule no longer holds: checks spread out.
            let backed = self.back_off(since);
            let next = plus(anchor, (since + backed - 1).div_euclid(backed) * backed);
            let break_end = self.past_breaks.iter().map(|&b| plus(anchor, b - self.interval)).filter(|d| *d > today).min();
            return break_end.map_or(next, |e| e.min(next));
        }
        let due = self.next_after(self.nearest(anchor));
        if today >= due && today <= plus(due, self.lateness) {
            return today;
        }
        let next = if due >= today { due } else { self.next_after(plus(today, -1)) };
        next.min(plus(today, MAX_INTERVAL))
    }

    fn back_off(&self, since: i64) -> i64 {
        let mut b = self.interval;
        while b < MAX_INTERVAL && since > b * HIATUS_CYCLES {
            b *= 2;
        }
        b.min(MAX_INTERVAL)
    }
}

/// The release in `days` (newest first) that the others land closest to in step with `interval`,
/// so one early or late release doesn't shift the schedule. Ties go to the newest.
fn median_phase(days: &[NaiveDate], interval: i64) -> NaiveDate {
    let offset = |from: NaiveDate, to: NaiveDate| {
        let m = days_until(from, to).rem_euclid(interval);
        m.min(interval - m)
    };
    let mut phase = days[0];
    let mut best = i64::MAX;
    for &c in days {
        let total: i64 = days.iter().map(|&d| offset(c, d)).sum();
        if total < best {
            best = total;
            phase = c;
        }
    }
    let on_phase = days.iter().filter(|&&d| offset(phase, d) == 0).count();
    if on_phase * 5 >= days.len() * 3 { phase } else { days[0] }
}

/// The phone's local day of a time in ms.
pub fn local_day(ms: i64) -> NaiveDate {
    chrono::Local.timestamp_millis_opt(ms).single().map(|t| t.date_naive()).unwrap_or_else(|| chrono::Utc::now().date_naive())
}

pub fn local_today() -> NaiveDate {
    chrono::Local::now().date_naive()
}

/// Local midnight of a day, in ms.
pub fn day_start_ms(d: NaiveDate) -> i64 {
    let midnight = d.and_hms_opt(0, 0, 0).expect("midnight");
    chrono::Local.from_local_datetime(&midnight).earliest().map(|t| t.timestamp_millis()).unwrap_or_else(|| midnight.and_utc().timestamp_millis())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }
    /// Chapters released on these days (as upload dates; days encoded as ms via a fake clock).
    fn sched(days: &[&str], today: &str) -> Schedule {
        let epoch = d("2000-01-01");
        let dates: Vec<(i64, i64)> = days.iter().map(|s| (days_until(epoch, d(s)) * 86_400_000 + 1, 0)).collect();
        Schedule::estimate(&dates, d(today), |ms| plus(epoch, ms / 86_400_000))
    }

    #[test]
    fn weekly_releases_are_due_on_the_next_week_day() {
        let s = sched(&["2026-11-03", "2026-11-10", "2026-11-17", "2026-11-24", "2026-12-01"], "2026-12-04");
        assert_eq!(s.interval, 7);
        assert_eq!(s.next_check(d("2026-12-04")), d("2026-12-08"));
        assert_eq!(s.next_check(d("2026-12-08")), d("2026-12-08"), "the due day counts");
    }

    #[test]
    fn one_late_release_keeps_the_schedule() {
        // Every 7 days, but the last came 2 days late.
        let s = sched(&["2026-11-03", "2026-11-10", "2026-11-17", "2026-11-24", "2026-12-03"], "2026-12-04");
        assert_eq!(s.next_check(d("2026-12-04")), d("2026-12-08"));
    }

    #[test]
    fn a_long_break_spreads_checks_out() {
        let s = sched(&["2026-08-04", "2026-08-11", "2026-08-18", "2026-08-25"], "2026-12-04");
        let next = s.next_check(d("2026-12-04"));
        assert!(next > d("2026-12-04") && next <= d("2026-12-04") + Duration::days(MAX_INTERVAL), "{next}");
    }

    #[test]
    fn too_little_history_means_check_now_and_weekly_default() {
        let s = sched(&["2026-12-01"], "2026-12-04");
        assert_eq!(s.interval, DEFAULT_INTERVAL);
        assert_eq!(s.next_check(d("2026-12-04")), d("2026-12-08"));
        let none = sched(&[], "2026-12-04");
        assert_eq!(none.next_check(d("2026-12-04")), d("2026-12-04"), "nothing to go by: always due");
    }

    #[test]
    fn future_dates_are_ignored_and_fixed_intervals_count_from_the_last_release() {
        let s = sched(&["2026-11-20", "2026-11-22", "2026-11-24", "2027-03-01"], "2026-11-25");
        assert_eq!(s.interval, 2);
        assert_eq!(s.last_release, Some(d("2026-11-24")));
        let f = Schedule::fixed(3, Some(d("2026-12-01")), d("2026-12-04"));
        assert!(f.custom);
        assert_eq!(f.next_check(d("2026-12-04")), d("2026-12-04"));
        assert_eq!(f.next_check(d("2026-12-05")), d("2026-12-07"));
    }
}
