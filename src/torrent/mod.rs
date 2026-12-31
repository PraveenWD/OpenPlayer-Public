//! On-demand verified playback for one explicitly selected video. Only a
//! direct public torrent can use read-only DHT. No incoming peer listener,
//! seeding, payload files or external indexing.
mod access;
pub use access::{proxy_only, set_proxy_only};
mod artwork;
pub use artwork::stream_artwork;
mod bencode;
mod buffer;
mod discovery;
mod disk;
pub(crate) mod history;
mod http;
mod links;
mod magnet;
mod meta;
pub use links::{
    MAX_LINK, cancel_lookup, lookup_current, new_lookup, resolve_link, resolve_magnet_once,
};
mod peer;
mod proxy;
mod ranges;
mod scheduler;
mod session;
pub use proxy::{REQUIRED as PROXY_REQUIRED, configure_proxy, proxy_ready, restore_proxy};
pub(crate) use session::Relay;
pub use session::{reader, start, stop};
#[cfg(test)]
mod tests;
mod tracker;
mod v2;
mod webseed;

use futures_util::StreamExt;
use meta::Movie;
pub use meta::{MAX_BYTES, Torrent};
#[cfg(test)]
use std::thread;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io,
    net::SocketAddrV4,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use tokio::{runtime::Builder, sync::Notify, task::JoinSet};
const MEMORY: usize = 24 * 1024 * 1024;
// A slow first tracker or a peer waiting for its next upload rotation
// should not occupy every opening slot. No more than eight concurrent
// piece transfers, even while both transports are racing at startup.
const MAX_PEERS: usize = 8;
const OPENING_PEERS: usize = 12;

fn bad() -> io::Error {
    io::Error::other("Stream unavailable")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Network {
    Protected(u64),
    TorrentOnce,
    #[cfg(any(test, all(debug_assertions, feature = "session-tests")))]
    Loopback,
}
impl Network {
    fn permits_peer(self, addr: std::net::SocketAddr) -> bool {
        match addr {
            std::net::SocketAddr::V4(v4) => self.permits(v4),
            std::net::SocketAddr::V6(v6) => self.permits_v6(v6),
        }
    }
    fn permits_v6(self, addr: std::net::SocketAddrV6) -> bool {
        if addr.port() == 0 || addr.scope_id() != 0 {
            return false;
        }
        #[cfg(any(test, all(debug_assertions, feature = "session-tests")))]
        if matches!(self, Self::Loopback) {
            return addr.ip().is_loopback();
        }
        let [a, b, ..] = addr.ip().segments();
        // Only native global unicast. Exclude special assignments, including
        // transition tunnels and documentation networks.
        (0x2000..=0x3fff).contains(&a)
            && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
            && a != 0x2002
            && !(a == 0x3fff && b < 0x1000)
    }
    fn permits(self, addr: SocketAddrV4) -> bool {
        if addr.port() == 0 {
            return false;
        }
        let ip = *addr.ip();
        #[cfg(any(test, all(debug_assertions, feature = "session-tests")))]
        if matches!(self, Self::Loopback) {
            return ip.is_loopback();
        }
        !matches!(
            ip.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        )
    }
}

#[derive(Clone, Copy, Default, Eq, Ord, PartialEq, PartialOrd)]
enum PeerStage {
    #[default]
    Discovery,
    Candidates,
    Handshake,
    Ready,
    Receiving,
    InvalidPiece,
}

#[derive(Default)]
struct Cache {
    // Only record the furthest stage. Never retain endpoint data for errors.
    stage: PeerStage,
    // Front is the most recently read piece, including on backwards seeks.
    pieces: VecDeque<(u32, Vec<u8>)>,
    disk: Option<disk::Disk>,
    delivered: bool,
    detached: bool,
    received: u64,
    reconnecting: bool,
    // Recent sources of verified bytes, scoped to this reader and its
    // immutable network route. Never written to history or the disk cache.
    sources: VecDeque<(discovery::Candidate, Instant)>,
    busy: HashSet<u32>,
    // A single interrupted foreground piece can be completed by a new
    // peer. It is never returned by read_at until both hashes pass.
    partial: Option<peer::PartialPiece>,
    last_block: Option<(u32, Instant)>,
    last_dial: Option<Instant>,
    // Concurrent demuxer probes must not repeatedly overwrite the latest seek.
    waiting: HashMap<u32, usize>,
    // Allow one spare peer to rescue a late foreground piece. Both copies
    // count against the same memory budget until their workers finish.
    started: HashMap<u32, Instant>,
    racing: HashSet<u32>,
    delivery: buffer::Delivery,
    deferred: HashSet<u32>,
    target: u32,
    // A callback failure before the end of the file isn't a natural EOF.
    read_failed: bool,
    background: bool,
    // In-flight reads from an old decoder must never complete into a new one.
    epoch: u64,
    ended: bool,
}
struct Shared {
    meta: Torrent,
    movie: Movie,
    id: [u8; 20],
    port: u16,
    slots: usize,
    last: u32,
    cache: Mutex<Cache>,
    ready: Condvar,
    work: Notify,
    cancel: Notify,
    suspend: Notify,
}
impl Shared {
    fn update_source(&self, addr: discovery::Candidate, verified: bool) {
        if self.meta.sources.private {
            return;
        }
        if let Ok(mut cache) = self.cache.lock() {
            cache.sources.retain(|(peer, _)| *peer != addr);
            if verified {
                cache.sources.push_front((addr, Instant::now()));
                cache.sources.truncate(MAX_PEERS);
            }
        }
    }

    fn reached(&self, stage: PeerStage) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.stage = cache.stage.max(stage);
        }
    }
    fn through(&self, cache: &Cache) -> u32 {
        let count = cache.delivery.window(self.meta.size, self.slots);
        let through = cache.target.saturating_add(count - 1).min(self.last);
        // No out-of-order index probe when the whole file fits the initial
        // window plus the one slot normally reserved for backward seeks.
        if self.meta.direct.is_none()
            && count < self.slots as u32
            && cache.target == (self.movie.offset / self.meta.size as u64) as u32
            && through.checked_add(1) == Some(self.last)
        {
            return self.last;
        }
        through
    }
    fn defer(&self, index: u32) -> io::Result<()> {
        let mut cache = self.cache.lock().map_err(|_| bad())?;
        if cache.target == index {
            return Err(bad());
        }
        if (cache.target..=self.through(&cache)).contains(&index) {
            cache.deferred.insert(index);
        }
        Ok(())
    }
    fn claim(&self, has: impl Fn(u32) -> bool) -> io::Result<Option<u32>> {
        self.reserve(has, false)
    }
    fn finish(&self) {
        // A peer can disconnect after the last good piece. The decoder may
        // still consume verified cached bytes until the user closes the video.
        if let Ok(mut cache) = self.cache.lock() {
            cache.ended = true;
        }
        self.ready.notify_all();
    }
    fn stop(&self) {
        if let Ok(mut cache) = self.cache.lock() {
            cache.ended = true;
            cache.pieces.clear();
            cache.disk = None;
            cache.partial = None;
        }
        self.ready.notify_all();
        self.cancel.notify_one();
    }
    async fn run(self: Arc<Self>, net: Network, resuming: bool) {
        if !self.cache.lock().is_ok_and(|cache| !cache.ended) {
            return;
        }
        if let Some(source) = self.meta.direct.as_ref() {
            tokio::select! {
                biased;
                _=self.cancel.notified()=>{},
                _=source.pump(&self,net,resuming)=>{},
            }
            return;
        }
        let discovery = self.meta.sources.batches(
            &self.meta.tracks,
            net,
            (self.meta.hash, self.meta.alternative),
            self.meta.total,
            self.id,
            self.port,
        );
        tokio::pin!(discovery);
        let mut connections = peer::Connections::open(net).await;
        let (pex_send, mut pex) = tokio::sync::mpsc::channel(8);
        if !self.meta.sources.private {
            connections.pex = Some(pex_send);
        }
        let mut exhausted = false;
        let mut workers = JoinSet::new();
        let mut candidates = discovery::Candidates::default();
        if let Some((route, peers)) = &self.meta.metadata_peers
            && *route == net
            && !self.meta.sources.private
        {
            for &(swarm, addr) in peers.iter().rev() {
                if net.permits_peer(addr) {
                    self.reached(PeerStage::Candidates);
                    candidates.add(net, (swarm, vec![addr]));
                }
            }
        }
        // Discovery can be rate-limited or offline after a Wi-Fi interruption.
        // Recheck route permissions and use the ordinary bounded dial pool.
        if resuming
            && !self.meta.sources.private
            && let Ok(c) = self.cache.lock()
        {
            for &((swarm, addr), last_ok) in c.sources.iter().rev() {
                if last_ok.elapsed() < Duration::from_secs(180) {
                    candidates.add(net, (swarm, vec![addr]));
                }
            }
        }
        // A verified web seed can satisfy the entire request by itself.
        // Do not poll the tracker stream until the available seeds fail.
        let mut seed = 0;
        loop {
            if net != Network::TorrentOnce
                && workers.is_empty()
                && seed < self.meta.seeds.bases.len()
            {
                for _ in 0..self.slots.min(3) {
                    workers.spawn(webseed::download(self.clone(), seed, net));
                }
                seed += 1;
            }
            // Subscribe first so a decoder miss cannot get lost between
            // checking its target and waiting for a discovery result.
            let changed = self.work.notified();
            let (waiting, limit) = {
                let Ok(c) = self.cache.lock() else { return };
                if c.ended {
                    return;
                }
                let missing = !c.cached(c.target);
                // Reuse the opening dial budget when a seek or underrun
                // actually blocks the decoder. Keep the usual transfer
                // and memory limits, even with additional handshakes.
                let urgent = c.pieces.is_empty() || (missing && c.waiting.contains_key(&c.target));
                (missing, if urgent { OPENING_PEERS } else { MAX_PEERS })
            };
            while workers.len() < limit {
                let Some(addr) = candidates.pop() else {
                    break;
                };
                if let Ok(mut c) = self.cache.lock() {
                    c.last_dial = Some(Instant::now());
                }
                workers.spawn(peer::download(self.clone(), addr, connections.clone()));
            }
            if workers.is_empty() && exhausted && pex.is_empty() {
                return;
            }
            let no_seed = net == Network::TorrentOnce
                || self.meta.seeds.bases.is_empty()
                || (seed >= self.meta.seeds.bases.len() && workers.is_empty());
            let more = !exhausted
                && no_seed
                && (workers.is_empty()
                    || (waiting && (candidates.is_empty() || workers.len() >= limit)));
            tokio::select! {
                biased;
                _=self.cancel.notified()=>return,
                result=discovery.next(),if more=>{
                    match result {
                        Some(addrs)=>{
                            if !addrs.1.is_empty() {
                                self.reached(PeerStage::Candidates);
                            }
                            candidates.add(net,addrs);
                        }
                        None=>exhausted=true,
                    }
                }
                Some(addrs)=pex.recv(),if connections.pex.is_some()=>{candidates.add(net,addrs);}
                _=workers.join_next(),if !workers.is_empty()=>{}
                // A fresh read can use queued candidates even after every
                // tracker has finished. Don't wait for a silent dial to exit.
                _=changed,if no_seed && (!exhausted
                    || (limit < OPENING_PEERS && !candidates.is_empty()))=>{}
            }
        }
    }
}

/// Clones refer to the same verified in-memory cache. The input position is
/// always relative to one selected file, including shared boundary pieces.
#[derive(Clone)]
pub struct Reader(Arc<Shared>);
impl Reader {
    fn prepare(mut meta: Torrent, id: u32) -> io::Result<Self> {
        let movie = meta
            .movies
            .iter()
            .find(|m| m.id == id)
            .ok_or_else(bad)?
            .clone();
        let first = (movie.offset / meta.size as u64) as u32;
        let last = ((movie.offset + movie.bytes - 1) / meta.size as u64) as u32;
        meta.source.clear();
        meta.source.shrink_to_fit();
        let mut id = [0u8; 20];
        getrandom::fill(&mut id).map_err(|_| bad())?;
        let port = 49152 + (u16::from_be_bytes([id[0], id[1]]) % 16384);
        let mut pieces = VecDeque::new();
        if let Some(link) = meta.direct.as_mut()
            && !link.first.is_empty()
        {
            pieces.push_back((0, std::mem::take(&mut link.first)));
        }
        let slots = meta.buffering.slots(meta.size, meta.direct.is_some());
        let disk = meta
            .buffering
            .disk
            .take()
            .and_then(|dir| disk::Disk::new(&dir, meta.size));
        let state = Arc::new(Shared {
            meta,
            movie,
            id,
            port,
            slots,
            last,
            cache: Mutex::new(Cache {
                target: first,
                disk,
                pieces,
                ..Default::default()
            }),
            ready: Condvar::new(),
            work: Notify::new(),
            cancel: Notify::new(),
            suspend: Notify::new(),
        });
        Ok(Self(state))
    }
    /// Android releases its decoder when leaving the foreground. Keep only
    /// verified pieces and the current ticket. No background traffic or
    /// new authorization, even during rapid app switches.
    pub fn background(&self, away: bool) {
        let s = &self.0;
        if let Ok(mut cache) = s.cache.lock()
            && !cache.ended
            && cache.background != away
        {
            cache.background = away;
            if away {
                cache.epoch = cache.epoch.wrapping_add(1);
                s.suspend.notify_waiters();
            }
            s.ready.notify_all();
        }
    }

    fn foreground_epoch(&self) -> Option<u64> {
        let s = &self.0;
        let cache = s
            .ready
            .wait_while(s.cache.lock().ok()?, |c| c.background && !c.ended)
            .ok()?;
        (!cache.ended).then_some(cache.epoch)
    }

    fn drive(&self, net: Network) {
        let s = &self.0;
        let mut attempts = 0usize;
        let mut received = 0;
        let mut resuming = false;
        while let Some(epoch) = self.foreground_epoch() {
            let Ok(runtime) = Builder::new_current_thread().enable_all().build() else {
                break;
            };
            let suspended = runtime.block_on(async {
                // Register before checking the epoch so a pause between
                // creating the runtime and polling the task isn't missed.
                let pause = s.suspend.notified();
                if !s.cache.lock().is_ok_and(|c| c.epoch == epoch) {
                    return true;
                }
                tokio::select! {
                    biased;
                    _ = pause => true,
                    _ = s.clone().run(net, resuming) => false,
                }
            });
            // Drop all tasks and sockets before retiring their reservations.
            drop(runtime);
            let Ok(mut c) = s.cache.lock() else { break };
            if c.ended {
                break;
            }
            c.busy.clear();
            c.racing.clear();
            c.deferred.clear();
            c.started.clear();
            c.last_block = None;
            c.last_dial = None;
            c.delivery.reset_requests();
            resuming = true;
            if suspended || c.epoch != epoch {
                c.partial = None;
                attempts = 0;
                continue;
            }
            // A connection can disappear after useful data arrived. Retain
            // verified chunks and the original route. No permission or proxy
            // change, playback restart or fabricated EOF on a short outage.
            if !c.delivered && c.received == 0 && c.pieces.is_empty() && c.partial.is_none() {
                break;
            }
            if c.received != received {
                attempts = 0;
                received = c.received;
            }
            // A paused, partly buffered player can spend its whole retry
            // budget with no decoder waiting. Sleep until a real cache miss
            // instead of turning a later Play/seek into a permanent EOF.
            if attempts >= 32 {
                if c.waiting.keys().any(|&i| !c.cached(i)) {
                    break;
                }
                c.reconnecting = true;
                let Ok(mut idle) = s.ready.wait_while(c, |c| {
                    !c.ended && c.epoch == epoch && c.waiting.keys().all(|&i| c.cached(i))
                }) else {
                    break;
                };
                idle.reconnecting = false;
                attempts = 0;
                continue;
            }
            c.reconnecting = true;
            // Do not redial after the last piece or during a fully buffered pause.
            let Ok(c) = s.ready.wait_while(c, |c| {
                !c.ended
                    && c.epoch == epoch
                    && (c.target..=s.through(c)).all(|i| c.cached(i))
                    && c.waiting.keys().all(|&i| c.cached(i))
            }) else {
                break;
            };
            if c.ended {
                break;
            }
            let delay = [250, 600, 1200, 2400, 4000][attempts.min(4)];
            let Ok((mut c, _)) = s
                .ready
                .wait_timeout_while(c, Duration::from_millis(delay), |c| {
                    !c.ended && c.epoch == epoch
                })
            else {
                break;
            };
            if c.ended {
                break;
            }
            if c.epoch == epoch {
                attempts += 1;
            }
            c.reconnecting = false;
        }
        s.finish();
    }
    #[cfg(test)]
    fn spawn(meta: Torrent, id: u32, net: Network) -> io::Result<Self> {
        let reader = Self::prepare(meta, id)?;
        let worker = reader.clone();
        thread::Builder::new()
            .name("stream-reader".into())
            .spawn(move || worker.drive(net))?;
        Ok(reader)
    }
    pub fn size(&self) -> u64 {
        self.0.movie.bytes
    }
    /// The decoder knows the duration only after opening the container.
    /// Keep the same memory ceiling, routes and piece verification rules.
    pub fn tune_playback(&self, duration_ms: i64, low_memory: bool) {
        let s = &self.0;
        if duration_ms > 0
            && let Ok(mut cache) = s.cache.lock()
            && !cache.ended
            && cache
                .delivery
                .tune(s.movie.bytes, duration_ms as u64, low_memory)
        {
            s.work.notify_waiters();
        }
    }

    /// An exhausted swarm alone is not an error if the remainder is cached.
    pub fn read_failed(&self) -> bool {
        self.0.cache.lock().is_ok_and(|cache| cache.read_failed)
    }

    /// Container readers can signal EOF after a short or failed read. A
    /// stream well before its known end must retain its resume position.
    pub fn interrupted_at_end(&self, position: i64, duration: i64) -> bool {
        self.read_failed()
            || (duration > 0
                && duration.saturating_sub(position) > (duration / 20).clamp(250, 2_000))
    }

    /// Extend the native opening deadline only while video bytes arrive.
    pub fn receiving(&self) -> bool {
        self.0.cache.lock().is_ok_and(|c| {
            !c.ended
                && (c
                    .last_block
                    .is_some_and(|(i, t)| i == c.target && t.elapsed() < Duration::from_secs(16))
                    || c.pieces.is_empty()
                        && c.last_dial
                            .is_some_and(|t| t.elapsed() < Duration::from_secs(12)))
        })
    }
    /// Coarse, local-only startup state. No network identifiers or URLs.
    pub fn opening_message(&self) -> &'static str {
        if self
            .0
            .cache
            .lock()
            .is_ok_and(|c| c.reconnecting && !c.ended && !c.cached(c.target))
        {
            return "Reconnecting…";
        }
        if self.0.meta.direct.is_some() {
            return "Opening stream…";
        }
        let Ok(cache) = self.0.cache.lock() else {
            return "Opening stream…";
        };
        if cache.pieces.iter().any(|(id, _)| *id == cache.target) {
            return "Starting playback…";
        }
        match cache.stage {
            PeerStage::Discovery if !self.0.meta.seeds.bases.is_empty() => "Connecting to source…",
            PeerStage::Discovery => "Finding peers…",
            PeerStage::Candidates => "Connecting to peers…",
            PeerStage::Handshake => "Waiting for a peer…",
            PeerStage::Ready => "Requesting video…",
            PeerStage::Receiving | PeerStage::InvalidPiece => "Buffering video…",
        }
    }
    pub fn failure_message(&self) -> &'static str {
        if self.0.meta.direct.is_some() {
            return "Stream unavailable. Check the link, proxy and video format.";
        }
        let Ok(cache) = self.0.cache.lock() else {
            return "Stream unavailable. Try again.";
        };
        if !cache.pieces.is_empty() {
            return "Stream interrupted. Resume to try again.";
        }
        match cache.stage {
            PeerStage::Discovery if !self.0.meta.seeds.bases.is_empty() => {
                "No source supplied the video. Check your proxy and the torrent sources."
            }
            PeerStage::Discovery => "No peers found. Try again later or choose another source.",
            PeerStage::Candidates => {
                "Peers found, but none connected. Check your network or try another source."
            }
            PeerStage::Handshake => {
                "Peers connected but haven't offered the video yet. Try again later."
            }
            PeerStage::Ready => {
                "Peers didn't send the requested video data. Try again or choose another source."
            }
            PeerStage::Receiving => {
                "The stream stalled before a full piece arrived. Try again later."
            }
            PeerStage::InvalidPiece => {
                "The video data failed verification. Try a different source."
            }
        }
    }
    fn focus(&self, cache: &mut Cache, index: u32) {
        if cache.target == index {
            return;
        }
        let s = &self.0;
        cache.target = index;
        cache.partial = None;
        cache.last_block = None;
        let through = s.through(cache);
        cache.deferred.retain(|i| *i > index && *i <= through);
        s.work.notify_waiters();
        if cache.reconnecting {
            s.ready.notify_all();
        }
    }

    /// Begin the new window at seek time, before the decoder's next read.
    pub fn seek_hint(&self, pos: u64) {
        let s = &self.0;
        if pos < s.movie.bytes
            && let Ok(mut cache) = s.cache.lock()
            && !cache.ended
            && !cache.background
        {
            self.focus(
                &mut cache,
                ((s.movie.offset + pos) / s.meta.size as u64) as u32,
            );
        }
    }

    pub fn read_at(&self, pos: u64, out: &mut [u8]) -> io::Result<usize> {
        self.read_range(pos, out, None)
    }

    fn read_range(
        &self,
        pos: u64,
        out: &mut [u8],
        relay: Option<&dyn Fn() -> bool>,
    ) -> io::Result<usize> {
        let s = &self.0;
        if out.is_empty() || pos >= s.movie.bytes {
            return Ok(0);
        }
        let at = s.movie.offset + pos;
        let index = (at / s.meta.size as u64) as u32;
        let start = (at % s.meta.size as u64) as usize;
        let started = Instant::now();
        let mut until = started + Duration::from_secs(40);
        let mut cache = s.cache.lock().map_err(|_| bad())?;
        if cache.background || (cache.detached && relay.is_none()) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let epoch = cache.epoch;
        // A paired player reading behind the host must not continually
        // restart its prefetch window. A missing piece still gets priority.
        if relay.is_none() || cache.detached || !cache.cached(index) {
            self.focus(&mut cache, index);
        }
        if cache.delivered {
            until = started + Duration::from_secs(120);
        }
        let mut waiting = false;
        let result = loop {
            if cache.epoch != epoch
                || (cache.detached && relay.is_none())
                || relay.is_some_and(|active| !active())
            {
                break Err(io::ErrorKind::Interrupted.into());
            }
            if let Some(slot) = cache.pieces.iter().position(|(id, _)| *id == index) {
                let piece = cache.pieces.remove(slot).ok_or_else(bad)?;
                let amount = (piece.1.len() - start)
                    .min(out.len())
                    .min((s.movie.bytes - pos).min(usize::MAX as u64) as usize);
                out[..amount].copy_from_slice(&piece.1[start..start + amount]);
                cache.pieces.push_front(piece);
                cache.delivered = true;
                break Ok(amount);
            }
            if let Some(pending) = cache.disk.as_ref().and_then(|disk| disk.read(index)) {
                drop(cache);
                let stored = pending.load();
                cache = s.cache.lock().map_err(|_| bad())?;
                if cache.epoch != epoch || cache.disk.is_none() {
                    break Err(io::ErrorKind::Interrupted.into());
                }
                match stored {
                    Ok(Some(bytes))
                        if bytes.len() == s.meta.length(index) && bytes.len() > start =>
                    {
                        let amount = (bytes.len() - start)
                            .min(out.len())
                            .min((s.movie.bytes - pos).min(usize::MAX as u64) as usize);
                        out[..amount].copy_from_slice(&bytes[start..start + amount]);
                        // Promote once so small decoder reads reuse the decrypted chunk.
                        s.promote(&mut cache, index, bytes);
                        cache.delivered = true;
                        break Ok(amount);
                    }
                    Ok(None) => (),
                    _ => cache.disk = None,
                }
                s.work.notify_waiters();
            }
            if cache.ended {
                break Err(bad());
            }
            if !waiting {
                *cache.waiting.entry(index).or_default() += 1;
                waiting = true;
                if cache.reconnecting {
                    s.ready.notify_all();
                }
                s.work.notify_waiters();
            }
            // Allow a peer that granted a slot near the end of discovery
            // time to send its first blocks, within the native opening limit.
            if index == cache.target
                && cache.pieces.is_empty()
                && let Some(requested) = cache.started.get(&index)
            {
                until = until.max(
                    (*requested + Duration::from_secs(12)).min(started + Duration::from_secs(50)),
                );
            }
            if index == cache.target
                && cache.pieces.is_empty()
                && let Some(at) = cache.last_dial
            {
                // Give active connection attempts a bounded window to finish.
                until = until
                    .max((at + Duration::from_secs(10)).min(started + Duration::from_secs(60)));
            }
            if let Some((piece, last)) = cache.last_block
                && piece == index
            {
                // A slow but responsive uploader may need several windows
                // for a large piece. Keepalives never extend this deadline.
                until = until
                    .max((last + Duration::from_secs(15)).min(started + Duration::from_secs(75)));
            }
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                // A superseded probe must not cancel playback at a newer seek.
                if cache.target == index && relay.is_none() {
                    cache.ended = true;
                    s.ready.notify_all();
                    s.cancel.notify_one();
                }
                break Err(bad());
            }
            let wait = if relay.is_some() {
                remaining.min(Duration::from_millis(180))
            } else {
                remaining
            };
            cache = s.ready.wait_timeout(cache, wait).map_err(|_| bad())?.0;
        };
        if result.is_err() && cache.epoch == epoch && cache.target == index && cache.ended {
            cache.read_failed = true;
        }
        if waiting && let Some(count) = cache.waiting.get_mut(&index) {
            *count -= 1;
            if *count == 0 {
                cache.waiting.remove(&index);
                s.work.notify_waiters();
            }
        }
        result
    }
}
/// Test-only native decoder path. No public address and no production
/// builds can use this transport, including builds with every feature.
#[cfg(all(debug_assertions, feature = "session-tests"))]
pub mod probe {
    use super::*;
    pub fn inspect(link: &str) -> Result<Torrent, &'static str> {
        let rt = Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "test runtime")?;
        rt.block_on(async {
            tokio::time::timeout(
                Duration::from_secs(10),
                links::inspect(link, Network::Loopback),
            )
            .await
            .map_err(|_| "test timeout")?
        })
    }
    pub fn start(meta: Torrent, slot: u32, key: u64) -> io::Result<()> {
        session::start_on(meta, slot, key, Network::Loopback)
    }
}
