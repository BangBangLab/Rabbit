//! Estimate user-visible throughput from the progress counter. Sampling on
//! the UI thread keeps timers and locks out of the network read loops.
use std::time::Instant;

#[derive(Default)]
pub(in crate::app::updates) struct Speed {
    last: Option<(Instant, u64)>,
    bytes_per_sec: f64,
}

impl Speed {
    pub(in crate::app::updates) fn observe(&mut self, bytes: u64, now: Instant) {
        let (time, previous) = *self.last.get_or_insert((now, bytes));
        let elapsed = now.duration_since(time).as_secs_f64();
        if bytes == 0 || bytes < previous {
            *self = Self::default();
        } else if elapsed >= 1.0 {
            let rate = (bytes - previous) as f64 / elapsed;
            self.bytes_per_sec = if self.bytes_per_sec == 0.0 || rate == 0.0 {
                rate
            } else {
                0.6 * rate + 0.4 * self.bytes_per_sec
            };
            self.last = Some((now, bytes));
        }
    }

    pub(in crate::app::updates) fn label(&self) -> Option<String> {
        let kib = self.bytes_per_sec / 1024.0;
        if kib >= 1024.0 {
            Some(format!("{:.1} MiB/s", kib / 1024.0))
        } else if kib > 0.0 {
            Some(format!("{:.0} KiB/s", kib.max(1.0)))
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    #[test]
    fn reports_aggregate_speed_and_resets_after_fallback_or_stall() {
        let mut speed = Speed::default();
        let now = Instant::now();
        let later = |s| now + Duration::from_secs(s);
        speed.observe(0, now);
        speed.observe(8192, now);
        assert!(speed.label().is_none());
        speed.observe(8192 + 64 * 1024, later(1));
        assert_eq!(speed.label().as_deref(), Some("64 KiB/s"));
        speed.observe(1, later(2));
        assert!(speed.label().is_none());
        speed.observe(1024, later(3));
        speed.observe(1024 + 3 * 1024 * 1024, later(5));
        assert_eq!(speed.label().as_deref(), Some("1.5 MiB/s"));
        speed.observe(1024 + 3 * 1024 * 1024, later(7));
        assert!(speed.label().is_none());
    }
}
