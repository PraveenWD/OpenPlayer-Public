//! Prioritize decoder reads, then keep a bounded sequential window warm.
//! Soft deadlines allow one idle peer to help. A slow but valid piece is
//! never rejected just because it missed a playback deadline.
use super::{Cache, MAX_PEERS, Shared, bad};
use std::{
    io,
    time::{Duration, Instant},
};

const FOREGROUND: Duration = Duration::from_millis(750);
const STALLED_READ: Duration = Duration::from_millis(320);
const NEXT_PIECE: Duration = Duration::from_millis(1500);

impl Cache {
    pub(super) fn cached(&self, index: u32) -> bool {
        self.pieces.iter().any(|(i, _)| *i == index)
            || self.disk.as_ref().is_some_and(|disk| disk.contains(index))
    }

    fn discard(&mut self, slot: usize) -> bool {
        let Some((index, data)) = self.pieces.remove(slot) else {
            return false;
        };
        if let Some(disk) = &self.disk {
            disk.store(index, data);
        }
        true
    }

    fn demanded(&self, index: u32) -> bool {
        index == self.target || self.waiting.contains_key(&index)
    }

    fn occupied(&self) -> usize {
        self.busy.len()
            + self.racing.len()
            + self.pieces.len()
            + usize::from(self.partial.is_some() && !self.busy.contains(&self.target))
    }

    fn evict(&mut self, through: u32, urgent: bool, last: u32) -> bool {
        // Drop the oldest piece outside the read window first. If a seek
        // or rescue cannot fit, trade one far-ahead piece for that request.
        let outside = |i: u32| !self.demanded(i) && !(self.target..=through).contains(&i);
        let victim = self
            .pieces
            .iter()
            .rposition(|(i, _)| *i != last && outside(*i))
            .or_else(|| self.pieces.iter().position(|(i, _)| outside(*i)))
            .or_else(|| {
                if !urgent {
                    return None;
                }
                self.pieces
                    .iter()
                    .enumerate()
                    .filter(|(_, (i, _))| !self.demanded(*i))
                    .max_by_key(|(_, (i, _))| *i)
                    .map(|(slot, _)| slot)
            });
        victim.is_some_and(|slot| self.discard(slot))
    }
}

impl Shared {
    pub(super) fn promote(&self, cache: &mut Cache, index: u32, bytes: Vec<u8>) {
        if cache.target == index
            && !cache.pieces.iter().any(|(n, _)| *n == index)
            && (cache.occupied() < self.slots || cache.evict(self.through(cache), true, self.last))
        {
            cache.pieces.push_front((index, bytes));
        }
    }

    // Many containers place a seek index at the end. Probe that piece just
    // after the first two, only when it fits beside the sequential window.
    fn startup_index(&self, cache: &Cache, through: u32) -> Option<u32> {
        (self.meta.direct.is_none()
            && self.slots >= 4
            && self.meta.size <= 4 * 1024 * 1024
            && cache.target == (self.movie.offset / self.meta.size as u64) as u32
            && self.last > through)
            .then_some(self.last)
    }

    fn wanted(&self, cache: &Cache, index: u32) -> bool {
        let through = self.through(cache);
        cache.demanded(index)
            || (cache.target..=through).contains(&index)
            || self.startup_index(cache, through) == Some(index)
    }

    pub(super) fn can_fetch(&self, index: u32) -> bool {
        self.cache.lock().is_ok_and(|cache| {
            !cache.ended
                && self.wanted(&cache, index)
                && !cache.cached(index)
                && !cache.busy.contains(&index)
        })
    }

    pub(super) fn needed(&self, index: u32) -> bool {
        self.cache
            .lock()
            .is_ok_and(|cache| !cache.ended && self.wanted(&cache, index))
    }

    // Retire duplicate winners' other copies immediately. A seek to an
    // uncached byte needs peers for the new window even if one slow peer
    // has already claimed its first piece. Outstanding decoder reads stay
    // wanted until their callers actually finish.
    pub(super) fn superseded(&self, cache: &Cache, index: u32) -> bool {
        cache.ended
            || cache.cached(index)
            || (!self.wanted(cache, index)
                && (self.meta.direct.is_some() || !cache.cached(cache.target)))
    }

    pub(super) async fn obsolete(&self, index: u32) {
        loop {
            let changed = self.work.notified();
            let stale = self
                .cache
                .lock()
                .map_or(true, |cache| self.superseded(&cache, index));
            if stale {
                return;
            }
            changed.await;
        }
    }

    // Wake an idle peer even if nothing else arrives before the deadline.
    pub(super) fn rescue(
        &self,
        cache: &Cache,
        has: impl Fn(u32) -> bool,
    ) -> Option<(u32, Duration)> {
        if cache.ended
            || (!cache.busy.contains(&cache.target)
                && !cache.cached(cache.target)
                && has(cache.target))
            || !cache.racing.is_empty()
            || cache.busy.len() >= MAX_PEERS
            || (cache.occupied() >= self.slots
                && !cache.pieces.iter().any(|(i, _)| !cache.demanded(*i)))
        {
            return None;
        }
        cache
            .started
            .iter()
            .filter_map(|(&i, start)| {
                let deadline = if i == cache.target
                    && cache.waiting.contains_key(&i)
                    && !cache
                        .last_block
                        .is_some_and(|(n, t)| n == i && t.elapsed() < STALLED_READ)
                {
                    STALLED_READ
                } else if cache.demanded(i) {
                    FOREGROUND
                } else if i == cache.target.saturating_add(1) {
                    NEXT_PIECE
                } else {
                    return None;
                };
                (has(i) && !cache.cached(i)).then(|| (i, deadline.saturating_sub(start.elapsed())))
            })
            .min_by_key(|(i, wait)| (*wait, *i != cache.target, !cache.demanded(*i)))
    }

    pub(super) fn reserve(&self, has: impl Fn(u32) -> bool, peer: bool) -> io::Result<Option<u32>> {
        let mut cache = self.cache.lock().map_err(|_| bad())?;
        if cache.ended {
            return Err(bad());
        }
        let transfers = cache.busy.len() + cache.racing.len();
        if (peer && transfers >= MAX_PEERS)
            || (self.meta.direct.is_some() && transfers >= cache.delivery.parallel())
        {
            return Ok(None);
        }
        let through = self.through(&cache);
        if peer
            && let Some((index, Duration::ZERO)) = self.rescue(&cache, &has)
            && (cache.occupied() < self.slots || cache.evict(through, true, self.last))
        {
            cache.racing.insert(index);
            return Ok(Some(index));
        }
        let mut missed = false;
        let target = cache.target;
        let ahead = target..=through;
        let candidate = std::iter::once(target)
            .chain(cache.waiting.keys().copied().filter(|i| *i != target))
            .chain(ahead.clone().nth(1))
            .chain(self.startup_index(&cache, through))
            .chain(ahead.skip(2))
            .find(|&i| {
                if cache.deferred.contains(&i) || cache.busy.contains(&i) || cache.cached(i) {
                    return false;
                }
                if !has(i) {
                    missed = true;
                    return false;
                }
                true
            });
        let Some(i) = candidate else {
            if !peer && missed && cache.busy.is_empty() {
                return Err(bad());
            }
            return Ok(None);
        };
        // Leave one transfer slot for a seek or a late foreground piece.
        let urgent = cache.demanded(i);
        let limit = self.slots.min(MAX_PEERS);
        // A two-piece budget still needs a free rescue slot on a cold
        // read. Once the target is verified, use that slot to read ahead.
        if peer
            && !urgent
            && transfers >= limit - 1
            && (limit >= 3 || (limit == 2 && !cache.cached(target)))
        {
            return Ok(None);
        }
        let resume = i == cache.target && cache.partial.is_some();
        if !resume && cache.occupied() >= self.slots && !cache.evict(through, urgent, self.last) {
            return Ok(None);
        }
        cache.busy.insert(i);
        if peer {
            cache.started.insert(i, Instant::now());
        }
        cache.delivery.request();
        Ok(Some(i))
    }

    pub(super) fn complete(&self, index: u32, data: Option<Vec<u8>>) {
        if let Ok(mut cache) = self.cache.lock() {
            let race = cache.racing.remove(&index);
            if race && data.is_none() {
                // The original transfer is still live. Allow another rescue
                // after a fresh deadline instead of retrying in a tight loop.
                cache.started.insert(index, Instant::now());
            } else {
                cache.started.remove(&index);
            }
            // Count the verified winner once. A cancelled duplicate can
            // finish later with no data and must not erase that sample.
            let accepted = data.is_some() && !cache.ended && !cache.cached(index);
            if (race && accepted) || (!race && cache.busy.remove(&index)) {
                let idle = cache.busy.is_empty();
                let bytes = data.as_ref().filter(|_| accepted).map_or(0, Vec::len);
                cache.delivery.received(bytes, idle);
            }
            if let Some(data) = data
                && accepted
            {
                if index == cache.target {
                    cache.partial = None;
                }
                cache.received = cache.received.saturating_add(1);
                cache.pieces.push_front((index, data));
                // Avoid re-fetching the index after a short demuxer probe.
                // Retain a bounded rewind window and tolerate small rate changes
                // instead of discarding completed read-ahead on every sample.
                if self.meta.direct.is_none() && cache.target != self.last {
                    let through = self.through(&cache);
                    let keep = cache.delivery.window(self.meta.size, self.slots) as usize + 1;
                    if cache.pieces.len() > keep {
                        let behind = cache
                            .target
                            .saturating_sub(cache.delivery.rewind(self.meta.size, self.slots));
                        let ahead = through.saturating_add(2);
                        for slot in (0..cache.pieces.len()).rev() {
                            let i = cache.pieces[slot].0;
                            if i != self.last
                                && !(behind..=ahead).contains(&i)
                                && !cache.waiting.contains_key(&i)
                            {
                                cache.discard(slot);
                            }
                        }
                    }
                }
            }
        }
        self.ready.notify_all();
        self.work.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::{Reader, session::sample, tests::local_session};
    use std::{sync::Arc, thread};

    #[test]
    fn compact_two_piece_buffer_still_reads_ahead_when_playing() {
        let mut session = local_session(sample(20));
        session.meta.size = 4 * 1024 * 1024;
        session.meta.buffering.compact = true;
        session.slots = session.meta.buffering.slots(session.meta.size, false);
        assert_eq!(session.slots, 2);
        for i in 0..10 {
            session.cache.lock().unwrap().target = i;
            if i == 0 {
                assert_eq!(session.reserve(|_| true, true).unwrap(), Some(i));
                assert_eq!(session.reserve(|_| true, true).unwrap(), None);
                session.complete(i, Some(vec![i as u8]));
            }
            assert_eq!(session.reserve(|_| true, true).unwrap(), Some(i + 1));
            session.complete(i + 1, Some(vec![i as u8 + 1]));
            let c = session.cache.lock().unwrap();
            assert_eq!(c.occupied(), 2);
            assert!(c.cached(i) && c.cached(i + 1));
        }
    }

    #[test]
    fn tuned_cache_rewinds_ten_seconds_without_an_extra_request() {
        let mut session = local_session(sample(100));
        session.meta.size = 1024 * 1024;
        session.movie.bytes = (session.meta.size * 100) as u64;
        session.slots = 24;
        let reader = Reader(Arc::new(session));
        reader.tune_playback(200_000, false);
        for i in 0..40 {
            reader.0.cache.lock().unwrap().target = i;
            reader.0.complete(i, Some(vec![i as u8]));
            let c = reader.0.cache.lock().unwrap();
            assert!((i.saturating_sub(5)..=i).all(|n| c.cached(n)), "gap at {i}");
        }
        let size = reader.0.meta.size as u64;
        reader.seek_hint(34 * size);
        {
            let cache = reader.0.cache.lock().unwrap();
            assert!((34..=39).all(|i| cache.cached(i)));
            assert!(cache.occupied() <= reader.0.slots);
        }
        let mut byte = [0];
        assert_eq!(reader.read_at(34 * size, &mut byte).unwrap(), 1);
        assert_eq!(byte[0], 34);
        assert_eq!(reader.0.reserve(|_| true, true).unwrap(), Some(40));
    }

    #[test]
    fn startup_looks_for_video_index_then_sequentially_reads_selected_file() {
        let mut session = local_session(sample(100));
        session.movie.offset = (session.meta.size * 2) as u64;
        session.movie.bytes = (session.meta.size * 80) as u64;
        session.last = 81;
        session.slots = 8;
        session.cache.lock().unwrap().target = 2;
        for i in [2, 3, 81, 4, 5, 6, 7, 8] {
            assert_eq!(session.claim(|_| true).unwrap(), Some(i));
            session.complete(i, Some(vec![i as u8]));
        }
        assert_eq!(session.claim(|_| true).unwrap(), None);
        let cache = session.cache.lock().unwrap();
        assert!(cache.occupied() <= session.slots);
        assert!(cache.pieces.iter().all(|(i, _)| (2..=81).contains(i)));
    }

    #[test]
    fn full_window_can_rescue_and_recover_from_a_failed_duplicate() {
        let session = local_session(sample(4));
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(0));
        for i in 1..4 {
            session.complete(i, Some(vec![0]));
        }
        let late = Instant::now() - Duration::from_secs(2);
        session.cache.lock().unwrap().started.insert(0, late);
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(0));
        {
            let cache = session.cache.lock().unwrap();
            assert_eq!(cache.occupied(), session.slots);
            assert_eq!(cache.racing.len(), 1);
        }
        session.complete(0, None);
        {
            let mut cache = session.cache.lock().unwrap();
            assert!(cache.busy.contains(&0) && cache.racing.is_empty());
            assert!(session.rescue(&cache, |_| true).unwrap().1 > Duration::ZERO);
            cache.started.insert(0, late);
        }
        assert_eq!(session.reserve(|i| i == 0, true).unwrap(), Some(0));
        session.complete(0, Some(vec![42]));
        session.complete(0, None);
        let cache = session.cache.lock().unwrap();
        assert!(cache.cached(0) && cache.busy.is_empty() && cache.racing.is_empty());
        assert!(cache.started.is_empty());
    }

    #[test]
    fn priority_changes_on_seek_and_a_spare_slot_stays_available() {
        let mut session = local_session(sample(80));
        session.slots = 8;
        for _ in 0..7 {
            assert!(session.reserve(|_| true, true).unwrap().is_some());
        }
        assert!(session.reserve(|_| true, true).unwrap().is_none());
        {
            let mut cache = session.cache.lock().unwrap();
            cache
                .started
                .insert(0, Instant::now() - Duration::from_secs(2));
            cache.target = 40;
            assert!(session.rescue(&cache, |_| true).is_none());
        }
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(40));
        assert_eq!(session.cache.lock().unwrap().occupied(), session.slots);
        assert!(!session.needed(0));
        assert!(!session.needed(79));
    }

    #[test]
    fn next_piece_has_a_soft_deadline_without_duplicating_the_entire_window() {
        let session = local_session(sample(4));
        let late = Instant::now() - Duration::from_secs(2);
        session.complete(0, Some(vec![42]));
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(1));
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(2));
        {
            let mut cache = session.cache.lock().unwrap();
            cache.started.insert(1, late);
            cache.started.insert(2, late);
            assert!(session.rescue(&cache, |i| i == 2).is_none());
        }
        assert_eq!(session.reserve(|_| true, true).unwrap(), Some(1));
    }

    #[test]
    fn concurrent_probes_do_not_steal_focus_from_a_newer_seek() {
        let r = Reader(Arc::new(local_session(sample(20))));
        let first = r.clone();
        let end = Instant::now() + Duration::from_secs(3);
        let head = thread::spawn(move || first.read_at(0, &mut [0]));
        while !r.0.cache.lock().unwrap().waiting.contains_key(&0) {
            assert!(Instant::now() < end);
            thread::yield_now();
        }
        let last = r.clone();
        let tail = thread::spawn(move || last.read_at(19 * 16384, &mut [0]));
        while !r.0.cache.lock().unwrap().waiting.contains_key(&19) {
            assert!(Instant::now() < end);
            thread::yield_now();
        }
        r.0.ready.notify_all();
        assert_eq!(r.0.claim(|_| true).unwrap(), Some(19));
        assert_eq!(r.0.claim(|_| true).unwrap(), Some(0));
        r.0.complete(0, Some(vec![0]));
        r.0.complete(19, Some(vec![1]));
        assert_eq!(head.join().unwrap().unwrap(), 1);
        assert_eq!(tail.join().unwrap().unwrap(), 1);
        let cache = r.0.cache.lock().unwrap();
        assert_eq!(cache.target, 19);
        assert!(cache.waiting.is_empty());
    }

    #[test]
    fn sequential_reads_keep_the_seek_index_and_one_backward_piece() {
        let mut session = local_session(sample(100));
        session.meta.size = 1024 * 1024;
        session.slots = 24;
        session.complete(99, Some(vec![2]));
        for i in 0..40 {
            session.cache.lock().unwrap().target = i;
            session.complete(i, Some(vec![1]));
        }
        let cache = session.cache.lock().unwrap();
        assert!(cache.cached(99) && cache.cached(39) && cache.cached(38));
        assert!(cache.pieces.len() <= 5);
    }

    #[test]
    fn slow_source_discards_old_pieces_under_the_memory_ceiling() {
        let mut session = local_session(sample(100));
        session.slots = 24;
        session.meta.size = 1024 * 1024;
        for i in 0..50 {
            session.cache.lock().unwrap().target = i;
            session.complete(i, Some(vec![1]));
        }
        let cache = session.cache.lock().unwrap();
        assert!(cache.cached(49));
        assert!(cache.cached(48));
        assert!(cache.pieces.len() <= 5);
    }
}
