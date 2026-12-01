//! Today's outgoing messages against the daily cap, by Second Life time
//! (America/Los_Angeles) date, as Ibasho counts them. Kept in the bridge's
//! state file so a restart does not reset the count.

use chrono::{TimeZone, Utc};
use serde::{Deserialize, Serialize};

/// The Second Life time date of a Unix time, `YYYY-MM-DD`.
pub fn slt_day(unix_secs: i64) -> String {
    let utc = Utc.timestamp_opt(unix_secs, 0).single().unwrap_or_default();
    utc.with_timezone(&chrono_tz::America::Los_Angeles).format("%Y-%m-%d").to_string()
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageCounter {
    pub date: String,
    pub count: u32,
}

impl MessageCounter {
    fn roll(&mut self, now: i64) {
        let today = slt_day(now);
        if self.date != today {
            self.date = today;
            self.count = 0;
        }
    }

    /// Today's count, after a new day reset it.
    pub fn today(&mut self, now: i64) -> u32 {
        self.roll(now);
        self.count
    }

    /// Whether one more message fits under `max` (0 = no limit).
    pub fn allows(&mut self, now: i64, max: u32) -> bool {
        self.roll(now);
        max == 0 || self.count < max
    }

    pub fn record(&mut self, now: i64) {
        self.roll(now);
        self.count = self.count.saturating_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 2026-12-01 07:59 UTC is 23:59 PST on 30 November; 2026-07-12 06:59
    // UTC is 23:59 PDT on 11 July.
    #[test]
    fn slt_day_is_pacific_time() {
        assert_eq!(slt_day(1_796_111_940), "2026-11-30");
        assert_eq!(slt_day(1_796_112_000), "2026-12-01");
        // in daylight time the day starts at 07:00 UTC
        assert_eq!(slt_day(1_783_839_540), "2026-07-11");
        assert_eq!(slt_day(1_783_839_600), "2026-07-12");
    }

    #[test]
    fn the_count_resets_on_a_new_slt_day_and_stops_at_the_cap() {
        let mut c = MessageCounter::default();
        let t = 1_796_111_000;
        for _ in 0..3 {
            assert!(c.allows(t, 3));
            c.record(t);
        }
        assert!(!c.allows(t, 3));
        assert!(c.allows(t, 0), "0 is no limit");
        // past midnight Pacific
        assert_eq!(c.today(t + 3600), 0);
        assert!(c.allows(t + 3600, 3));
    }
}
