//! One authorized stream, with an optional paired LAN room. A replacement
//! may queue while a previous network runtime drains, never alongside it.
use super::{Network, Reader, Torrent, bad};
use std::{io, sync::Mutex, thread};

struct Entry {
    key: u64,
    route: Network,
    reader: Reader,
    queued: bool,
    relaying: bool,
    attached: bool,
}

#[derive(Default)]
struct Sessions {
    current: Option<Entry>,
    running: bool,
}

static SESSIONS: Mutex<Sessions> = Mutex::new(Sessions {
    current: None,
    running: false,
});

impl Sessions {
    /// Returns true only when a dispatch thread needs to be created.
    fn install(&mut self, meta: Torrent, slot: u32, key: u64, route: Network) -> io::Result<bool> {
        if key == 0 {
            return Err(bad());
        }
        if let Some(entry) = &self.current {
            if !entry.attached {
                return Err(bad());
            }
            let shared = &entry.reader.0;
            let ended = shared.cache.lock().map_err(|_| bad())?.ended;
            // Identical info hashes can have different files and permissions.
            // Direct video URLs all have a zero hash and must never match.
            if !ended {
                if entry.key == key
                    && entry.route == route
                    && meta.direct.is_none()
                    && shared.meta.direct.is_none()
                    && meta.hash == shared.meta.hash
                    && shared.movie.id == slot
                    && meta.movies.iter().any(|movie| movie.id == slot)
                {
                    return Ok(false);
                }
                return Err(bad());
            }
            // Retrying after a failure needs a fresh playback authorization.
            if entry.key == key || entry.relaying {
                return Err(bad());
            }
        }
        let reader = Reader::prepare(meta, slot)?;
        if let Some(previous) = self.current.replace(Entry {
            key,
            route,
            reader,
            queued: true,
            relaying: false,
            attached: true,
        }) {
            previous.reader.0.stop();
        }
        Ok(!std::mem::replace(&mut self.running, true))
    }

    fn next(&mut self) -> Option<(Reader, Network)> {
        if let Some(entry) = self.current.as_mut()
            && std::mem::take(&mut entry.queued)
        {
            return Some((entry.reader.clone(), entry.route));
        }
        self.running = false;
        None
    }

    fn stop(&mut self, key: u64) {
        let Some(entry) = self.current.as_mut().filter(|e| e.key == key) else {
            return;
        };
        if entry.relaying {
            // Closing the local decoder must wake its blocked read without
            // interrupting the paired receiver or switching it to another film.
            entry.attached = false;
            if let Ok(mut cache) = entry.reader.0.cache.lock() {
                cache.detached = true;
                entry.reader.0.ready.notify_all();
            }
        } else if let Some(entry) = self.current.take() {
            entry.reader.0.stop();
        }
    }

    fn retain(&mut self, key: u64) -> io::Result<Reader> {
        let entry = self
            .current
            .as_mut()
            .filter(|e| e.key == key && e.attached && !e.relaying)
            .ok_or_else(bad)?;
        let cache = entry.reader.0.cache.lock().map_err(|_| bad())?;
        if cache.ended || cache.background || !cache.delivered {
            return Err(bad());
        }
        entry.relaying = true;
        Ok(entry.reader.clone())
    }

    fn release(&mut self, key: u64) {
        if let Some(entry) = self.current.as_mut().filter(|e| e.key == key) {
            entry.relaying = false;
            if !entry.attached {
                self.stop(key);
            }
        }
    }
}

/// Only a running playback ticket can create a relay. It exposes bounded
/// reads of one file, never the link, route, cache directory or metadata.
pub(crate) struct Relay {
    key: u64,
    reader: Reader,
}
impl Relay {
    pub(crate) fn open(key: u64) -> io::Result<Self> {
        let reader = SESSIONS.lock().map_err(|_| bad())?.retain(key)?;
        Ok(Self { key, reader })
    }

    pub(crate) fn size(&self) -> u64 {
        self.reader.size()
    }

    pub(crate) fn read_exact(
        &self,
        mut pos: u64,
        mut data: &mut [u8],
        active: impl Fn() -> bool,
    ) -> io::Result<()> {
        if pos > self.size() || data.len() as u64 > self.size() - pos {
            return Err(bad());
        }
        while !data.is_empty() {
            let n = self.reader.read_range(pos, data, Some(&active))?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            pos += n as u64;
            data = &mut data[n..];
        }
        Ok(())
    }
}
impl Drop for Relay {
    fn drop(&mut self) {
        if let Ok(mut state) = SESSIONS.lock() {
            state.release(self.key);
        }
    }
}

fn dispatch() {
    loop {
        // Release the registry lock before any network work or shutdown.
        let Some((reader, route)) = SESSIONS.lock().ok().and_then(|mut state| state.next()) else {
            return;
        };
        reader.drive(route);
    }
}

fn register(
    state: &mut Sessions,
    meta: Torrent,
    slot: u32,
    key: u64,
    net: Network,
) -> io::Result<()> {
    if state.install(meta, slot, key, net)?
        && let Err(error) = thread::Builder::new()
            .name("stream-reader".into())
            .spawn(dispatch)
    {
        state.stop(key);
        state.running = false;
        return Err(error);
    }
    Ok(())
}

/// Install the selected file for the matching native playback generation.
pub fn start(meta: Torrent, id: u32, key: u64) -> io::Result<()> {
    let mut state = SESSIONS.lock().map_err(|_| bad())?;
    let net = meta.route().map_err(io::Error::other)?;
    register(&mut state, meta, id, key, net)
}

pub(super) fn when_idle<T>(change: impl FnOnce() -> T) -> Option<T> {
    let state = SESSIONS.lock().ok()?;
    if state.current.is_some() || state.running {
        return None;
    }
    Some(change())
}

pub(super) fn active() -> io::Result<bool> {
    Ok(SESSIONS.lock().map_err(|_| bad())?.current.is_some())
}

pub fn reader(key: u64) -> Option<Reader> {
    SESSIONS
        .lock()
        .ok()?
        .current
        .as_ref()
        .filter(|entry| entry.key == key && entry.attached)
        .map(|entry| entry.reader.clone())
}

pub fn stop(key: u64) {
    if let Ok(mut state) = SESSIONS.lock() {
        state.stop(key);
    }
}

#[cfg(all(debug_assertions, feature = "session-tests"))]
pub(super) fn start_on(meta: Torrent, id: u32, key: u64, net: Network) -> io::Result<()> {
    let mut state = SESSIONS.lock().map_err(|_| bad())?;
    register(&mut state, meta, id, key, net)
}

#[cfg(test)]
pub(super) fn sample(count: usize) -> Torrent {
    let tracker = "https://example.org/announce";
    let mut raw = format!(
        "d8:announce{}:{tracker}4:infod6:lengthi{}e4:name9:Movie.mkv12:piece lengthi16384e6:pieces{}:",
        tracker.len(), 16384 * count, 20 * count,
    ).into_bytes();
    raw.resize(raw.len() + count * 20, b'a');
    raw.extend(b"ee");
    Torrent::parse(&raw).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn relay_pins_exact_selection_until_sender_and_room_are_both_done() {
        let mut sessions = Sessions::default();
        sessions
            .install(sample(4), 1, 41, Network::Loopback)
            .unwrap();
        let (local, _) = sessions.next().unwrap();
        assert!(sessions.retain(41).is_err());
        local.0.complete(0, Some(vec![17; 16384]));
        local.0.complete(1, Some(vec![29; 16384]));
        local.read_at(0, &mut [0]).unwrap();
        assert!(sessions.retain(42).is_err());
        let reader = sessions.retain(41).unwrap();
        assert!(sessions.retain(41).is_err());
        let relay = Relay { key: 0, reader };
        let mut data = [0; 4];
        relay.read_exact(16382, &mut data, || true).unwrap();
        assert_eq!(data, [17, 17, 29, 29]);
        assert!(
            relay
                .read_exact(relay.size() - 1, &mut data, || true)
                .is_err()
        );
        assert!(relay.read_exact(0, &mut data, || false).is_err());
        sessions.release(41);
        assert!(local.read_at(0, &mut data).is_ok());
        sessions.retain(41).unwrap();
        sessions.stop(41);
        assert!(local.read_at(0, &mut data).is_err());
        assert!(
            sessions
                .install(sample(4), 1, 42, Network::Loopback)
                .is_err()
        );
        relay.read_exact(16384, &mut data, || true).unwrap();
        assert_eq!(data, [29; 4]);
        sessions.release(41);
        assert!(sessions.current.is_none());
        assert!(relay.read_exact(0, &mut data, || true).is_err());
    }

    #[test]
    fn cancelled_relay_does_not_end_a_buffering_decoder() {
        let local = Reader::prepare(sample(3), 1).unwrap();
        let relay = Relay {
            key: 0,
            reader: local.clone(),
        };
        let cancel = std::time::Instant::now();
        let error = relay
            .read_exact(0, &mut [0; 1], || {
                cancel.elapsed() < std::time::Duration::from_millis(40)
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(cancel.elapsed() < std::time::Duration::from_secs(2));
        assert!(local.0.cache.lock().unwrap().waiting.is_empty());
        local.0.complete(0, Some(vec![17; 16384]));
        assert!(local.read_at(0, &mut [0]).is_ok());
    }

    #[test]
    fn reuse_requires_same_file_generation_and_permission() {
        let mut s = Sessions::default();
        let net = Network::Protected(2);
        assert!(s.install(sample(4), 1, 0, net).is_err());
        assert!(s.install(sample(4), 1, 7, net).unwrap());
        let (original, _) = s.next().unwrap();
        original.0.complete(0, Some(vec![19]));
        assert!(!s.install(sample(4), 1, 7, net).unwrap());
        let current = &s.current.as_ref().unwrap().reader;
        assert!(Arc::ptr_eq(&original.0, &current.0));
        let mut byte = [0];
        assert_eq!(current.read_at(0, &mut byte).unwrap(), 1);
        assert_eq!(byte, [19]);
        assert!(s.install(sample(4), 2, 7, net).is_err());
        assert!(s.install(sample(5), 1, 7, net).is_err());
        assert!(s.install(sample(4), 1, 8, net).is_err());
        assert!(s.install(sample(4), 1, 7, Network::Protected(3)).is_err());
        assert!(s.install(sample(4), 1, 7, Network::TorrentOnce).is_err());
        assert!(s.next().is_none());
    }

    #[test]
    fn rapid_reopen_dispatches_only_the_last_selection_after_shutdown() {
        let mut s = Sessions::default();
        let net = Network::Loopback;
        assert!(s.install(sample(4), 1, 1, net).unwrap());
        let (first, _) = s.next().unwrap();
        s.stop(1);
        assert!(first.read_at(0, &mut [0]).is_err());
        for key in 2..=100 {
            assert!(!s.install(sample(4), 1, key, net).unwrap());
            s.stop(key - 1);
            if key != 100 {
                s.stop(key);
            }
        }
        // Only the owner of the old runtime calls next(), after it drains.
        let (last, _) = s.next().unwrap();
        assert!(!Arc::ptr_eq(&first.0, &last.0));
        assert_eq!(s.current.as_ref().unwrap().key, 100);
        last.0.finish();
        assert!(s.next().is_none());
        assert!(s.install(sample(4), 1, 100, net).is_err());
        assert!(s.install(sample(4), 1, 101, net).unwrap());
        s.stop(101);
        assert!(s.next().is_none());
        assert!(!s.running);
    }
}
