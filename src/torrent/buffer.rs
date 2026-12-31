//! Estimate the aggregate delivery rate only while requests are outstanding.
//! Playback pauses and idle time at the high-water mark aren't network stalls.
use std::time::{Duration, Instant};

const MIB: usize = 1024 * 1024;
pub(super) struct Options {
    pub ram: bool,
    pub compact: bool,
    pub disk: Option<std::path::PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            ram: true,
            compact: false,
            disk: None,
        }
    }
}

impl Options {
    pub fn slots(&self, piece: usize, direct: bool) -> usize {
        // One working piece is required to verify the file even with RAM
        // caching off. Do not fetch extra pieces on that setting.
        if !self.ram {
            return 1;
        }
        let bytes = if self.compact { 8 * MIB } else { super::MEMORY };
        (bytes / piece).clamp(1, if direct { usize::MAX } else { 128 })
    }
}

#[derive(Default)]
pub(super) struct Delivery {
    since: Option<Instant>,
    bytes: u64,
    rate: u64,
    // Verified bytes wanted ahead of the demuxer, based on the movie's
    // average bitrate. This is a floor, not a reservation or a speed limit.
    playback_floor: usize,
}

impl Delivery {
    pub fn reset_requests(&mut self) {
        self.since = None;
        self.bytes = 0;
    }
    pub fn request(&mut self) {
        self.since.get_or_insert_with(Instant::now);
    }
    pub fn received(&mut self, count: usize, idle: bool) {
        let Some(start) = self.since else { return };
        self.bytes += count as u64;
        let elapsed = start.elapsed();
        if !idle && elapsed < Duration::from_millis(180) {
            return;
        }
        if self.bytes != 0 {
            self.sample(self.bytes, elapsed);
        }
        self.since = (!idle).then(Instant::now);
        self.bytes = 0;
    }
    fn sample(&mut self, bytes: u64, elapsed: Duration) {
        let sample =
            (bytes as f64 / elapsed.as_secs_f64().max(0.001)).min(1024. * MIB as f64) as u64;
        // Step up quickly, back off more gradually on variable connections.
        self.rate = match self.rate {
            0 => sample,
            old if sample > old => (old + sample * 2) / 3,
            old => (old * 3 + sample) / 4,
        };
    }
    pub fn tune(&mut self, bytes: u64, duration_ms: u64, low_memory: bool) -> bool {
        if duration_ms == 0 {
            return false;
        }
        let (millis, cap) = if low_memory {
            (8_000, 8 * MIB)
        } else {
            (16_000, 16 * MIB)
        };
        let floor = bytes
            .saturating_mul(millis)
            .div_ceil(duration_ms)
            .min(cap as u64) as usize;
        if self.playback_floor == floor {
            return false;
        }
        self.playback_floor = floor;
        true
    }
    // Keep one slot for the index or a rewind only if there's still
    // room for the current piece and its successor. One slot means that
    // caching is disabled or a second verified piece would exceed the cap.
    pub fn window(&self, piece: usize, slots: usize) -> u32 {
        let ahead = if self.rate == 0 {
            4 * MIB
        } else {
            (self.rate as usize / 2).max(3 * MIB)
        };
        ahead
            .max(self.playback_floor)
            .div_ceil(piece)
            .max(2)
            .min(if slots > 2 { slots - 1 } else { slots }) as u32
    }

    // Reuse already verified bytes for short rewinds after learning the
    // bitrate. Never issue a backwards request or enlarge the RAM budget.
    pub fn rewind(&self, piece: usize, slots: usize) -> u32 {
        let spare = slots.saturating_sub(self.window(piece, slots) as usize);
        self.playback_floor
            .min(8 * MIB)
            .div_ceil(piece)
            .max(1)
            .min(spare) as u32
    }
    pub fn parallel(&self) -> usize {
        // Extra requests hide network round trips. Never cap transfer speed.
        match self.rate * 8 / 1_000_000 {
            0..=19 => 2,
            20..=69 => 3,
            70..=149 => 4,
            150..=249 => 5,
            _ => 6,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_winning_rescue_contributes_to_measured_goodput() {
        use super::super::{session::sample, tests::local_session};
        let shared = local_session(sample(4));
        assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
        let old = Instant::now() - Duration::from_secs(2);
        shared.cache.lock().unwrap().started.insert(0, old);
        assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
        shared.complete(0, Some(vec![12; 16384]));
        shared.complete(0, None);
        let cache = shared.cache.lock().unwrap();
        assert!(cache.delivery.rate > 0);
        assert!(cache.delivery.since.is_none());
        assert_eq!(cache.received, 1);
    }

    #[test]
    fn media_time_survives_a_slow_delivery_sample_and_respects_the_piece_budget() {
        let mut d = Delivery::default();
        assert!(!d.tune(4_000_000_000, 0, false));
        assert!(d.tune(512 * MIB as u64, 1_024_000, false));
        assert!(!d.tune(512 * MIB as u64, 1_024_000, false));
        d.sample(8_192, Duration::from_secs(5));
        assert_eq!(d.window(MIB, 24), 8);
        assert_eq!(d.window(8 * MIB, 3), 2);
        assert!(d.tune(512 * MIB as u64, 1_024_000, true));
        assert_eq!(d.window(MIB, 24), 4);
        assert!(d.tune(u64::MAX, 1, true));
        assert_eq!(d.window(MIB, 24), 8);
        assert_eq!(d.window(16 * 1024, 128), 127);
    }

    #[test]
    fn adapts_to_delivery_without_reserving_the_entire_movie() {
        let mut delivery = Delivery::default();
        delivery.sample(500_000, Duration::from_secs(1));
        assert_eq!((delivery.window(MIB, 24), delivery.parallel()), (3, 2));
        for _ in 0..6 {
            delivery.sample(37_500_000, Duration::from_secs(1));
        }
        assert_eq!((delivery.window(MIB, 24), delivery.parallel()), (18, 6));
        delivery.sample(900 * MIB as u64, Duration::from_secs(1));
        assert_eq!(delivery.window(MIB, 24), 23);
        assert_eq!(delivery.window(16 * MIB, 1), 1);
        assert_eq!(delivery.window(16 * 1024, 128), 127);
        for _ in 0..30 {
            delivery.sample(300_000, Duration::from_secs(1));
        }
        assert_eq!((delivery.window(MIB, 24), delivery.parallel()), (3, 2));
    }
}
