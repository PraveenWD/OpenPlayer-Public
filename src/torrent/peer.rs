use super::{
    Network, PeerStage, Shared, bad,
    proxy::{self, Wire},
};
use librqbit_utp::{SocketOpts, UtpSocketUdp};
#[cfg(test)]
use sha1::{Digest, Sha1};
use std::{collections::VecDeque, io, net::SocketAddr, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::Semaphore,
    time::{Instant, timeout, timeout_at},
};

const BLOCK: usize = 16 * 1024;
// An unadvertised queue stays conservative. On a normal-memory device
// a peer that explicitly offers more requests can keep up to 1 MiB in
// flight, still within its single allocated piece.
const DEFAULT_PIPELINE: usize = 32;
const MAX_PIPELINE: usize = 64;
const INITIAL_PIPELINE: usize = 4;
const FIRST_BLOCK: Duration = Duration::from_secs(12);
const HANDSHAKE: &[u8; 20] = b"\x13BitTorrent protocol";
const WAIT: Duration = Duration::from_secs(5);
// A connected peer may only offer an upload slot on the next choke round.
// Limit silent handshakes separately so they cannot delay other candidates.
const WAIT_FOR_UPLOAD: Duration = Duration::from_secs(32);
const ROTATE_AFTER: Duration = Duration::from_secs(6);
const FAST: u8 = 0x04;
const MAX_ALLOWED: usize = 64;
pub(super) struct PartialPiece {
    bytes: Vec<u8>,
    received: Vec<bool>,
    blocks: usize,
}
impl PartialPiece {
    fn empty(len: usize) -> Self {
        Self {
            bytes: vec![0; len],
            received: vec![false; len.div_ceil(BLOCK)],
            blocks: 0,
        }
    }
}

struct Peer {
    wire: Wire,
    message: Vec<u8>,
    // Preserve partial messages when an idle reader is woken by a seek.
    header: [u8; 4],
    filled: usize,
    pex: Option<Exchange>,
    tree_wire: bool,
    available: Option<Vec<u8>>,
    count: usize,
    unchoked: bool,
    pipeline: usize,
    request_limit: usize,
    fast: bool,
    allowed: Vec<u32>,
    cancelled: VecDeque<(u32, usize, usize)>,
}

struct Exchange {
    net: Network,
    hash: [u8; 20],
    send: tokio::sync::mpsc::Sender<super::discovery::Batch>,
    next: Option<Instant>,
}
// At most one outbound UDP socket per address family. A proxy session
// must never bind this socket or fall back to an unprotected connection.
#[derive(Clone)]
pub(super) struct Connections {
    pub(super) pex: Option<tokio::sync::mpsc::Sender<super::discovery::Batch>>,
    net: Network,
    utp: Option<Arc<UtpSocketUdp>>,
    utp6: Arc<tokio::sync::OnceCell<Option<Arc<UtpSocketUdp>>>>,
    patient: Arc<Semaphore>,
    dial: Arc<Semaphore>,
}
impl Connections {
    pub(super) async fn open(net: Network) -> Self {
        // A few peers can wait a full upload rotation. Continue trying
        // fresh candidates instead of tying up every slot with choked peers.
        let patient = Arc::new(Semaphore::new(3));
        let dial = Arc::new(Semaphore::new(3));
        let bind = match net {
            Network::Protected(_) => {
                return Self {
                    net,
                    utp: None,
                    utp6: Default::default(),
                    pex: None,
                    patient,
                    dial,
                };
            }
            Network::TorrentOnce => std::net::Ipv4Addr::UNSPECIFIED,
            #[cfg(any(test, all(debug_assertions, feature = "session-tests")))]
            Network::Loopback => std::net::Ipv4Addr::LOCALHOST,
        };
        Self {
            net,
            utp: Self::udp((bind, 0).into()).await,
            utp6: Default::default(),
            patient,
            dial,
            pex: None,
        }
    }
    async fn udp(bind: SocketAddr) -> Option<Arc<UtpSocketUdp>> {
        let opts = SocketOpts {
            max_live_vsocks: std::num::NonZeroUsize::new(super::OPENING_PEERS * 2),
            vsock_rx_bufsize_bytes: std::num::NonZeroUsize::new(512 * 1024),
            vsock_tx_bufsize_bytes_initial: std::num::NonZeroUsize::new(8192),
            vsock_tx_bufsize_bytes_max: std::num::NonZeroUsize::new(32 * 1024),
            remote_inactivity_timeout: Some(Duration::from_secs(40)),
            disable_nagle: true,
            dont_wait_for_lastack: true,
            ..Default::default()
        };
        UtpSocketUdp::new_udp_with_opts(bind, opts, Default::default())
            .await
            .ok()
    }
    async fn transport(&self, addr: SocketAddr) -> Option<&Arc<UtpSocketUdp>> {
        if matches!(self.net, Network::Protected(_)) || !self.net.permits_peer(addr) {
            return None;
        }
        if addr.is_ipv4() {
            return self.utp.as_ref();
        }
        // Most sessions never receive an IPv6 peer. Bind lazily, only on
        // the explicitly selected direct route or in the test sandbox.
        let bind = if matches!(self.net, Network::TorrentOnce) {
            std::net::Ipv6Addr::UNSPECIFIED
        } else {
            std::net::Ipv6Addr::LOCALHOST
        };
        self.utp6
            .get_or_init(|| Self::udp((bind, 0).into()))
            .await
            .as_ref()
    }
    pub(super) async fn handshake(
        &self,
        addr: SocketAddr,
        hash: &[u8; 20],
        id: &[u8; 20],
        extended: bool,
    ) -> io::Result<(Wire, bool, bool)> {
        if !self.net.permits_peer(addr) {
            return Err(bad());
        }
        // Keep a few long slots for high RTT peers. Release additional
        // direct dial slots promptly on silent addresses. A successful
        // connection still receives the full protocol handshake deadline.
        let slow = self.dial.try_acquire().ok();
        let connect_budget = if slow.is_some() || matches!(self.net, Network::Protected(_)) {
            WAIT
        } else {
            Duration::from_millis(2150)
        };
        let tcp = async {
            let wire = timeout(connect_budget, proxy::peer_socket(self.net, addr))
                .await
                .map_err(|_| bad())??;
            hello(wire, hash, id, extended, self.pex.is_some()).await
        };
        let Some(socket) = self.transport(addr).await else {
            return tcp.await;
        };
        let udp = async {
            tokio::time::sleep(Duration::from_millis(180)).await;
            let wire = timeout(connect_budget, socket.connect(addr))
                .await
                .map_err(|_| bad())?
                .map_err(|_| bad())?;
            hello(Box::new(wire), hash, id, extended, self.pex.is_some()).await
        };
        // A TCP listener may accept a connection but never answer the
        // BitTorrent handshake. Only a validated reply wins this race.
        tokio::pin!(tcp, udp);
        tokio::select! {
            first=&mut tcp=>if first.is_ok(){first}else{udp.await},
            first=&mut udp=>if first.is_ok(){first}else{tcp.await},
        }
    }
}
async fn hello(
    mut wire: Wire,
    hash: &[u8; 20],
    id: &[u8; 20],
    extended: bool,
    pex: bool,
) -> io::Result<(Wire, bool, bool)> {
    let mut hello = [0u8; 68];
    hello[..20].copy_from_slice(HANDSHAKE);
    if extended || pex {
        hello[25] |= 0x10;
    }
    if !extended {
        // BEP 6 applies to the piece connection, not our metadata-only wire.
        hello[27] |= FAST;
    }
    hello[28..48].copy_from_slice(hash);
    hello[48..].copy_from_slice(id);
    wire.write_all(&hello).await?;
    wire.read_exact(&mut hello).await?;
    if &hello[..20] != HANDSHAKE || hello[28..48] != *hash || &hello[48..] == id {
        return Err(bad());
    }
    if extended && hello[25] & 0x10 == 0 {
        return Err(bad());
    }
    Ok((
        wire,
        !extended && hello[27] & FAST != 0,
        pex && hello[25] & 0x10 != 0,
    ))
}

impl Peer {
    async fn connect(
        (hash, addr): super::discovery::Candidate,
        shared: &Shared,
        connections: &Connections,
    ) -> io::Result<Self> {
        let (mut wire, fast, exchange) =
            timeout(WAIT, connections.handshake(addr, &hash, &shared.id, false))
                .await
                .map_err(|_| bad())??;
        shared.reached(PeerStage::Handshake);
        // Interested, but always choked for uploads. Never advertise pieces.
        let interested: &[u8] = if fast {
            // Have None must precede Interested when Fast is negotiated.
            &[0, 0, 0, 1, 15, 0, 0, 0, 1, 2]
        } else {
            &[0, 0, 0, 1, 2]
        };
        timeout(WAIT, wire.write_all(interested))
            .await
            .map_err(|_| bad())??;
        if exchange {
            // Some clients wait for our BEP 10 handshake before sending
            // their own. Only request addresses, never publish our peers.
            let hello = b"d1:md6:ut_pexi2eee";
            timeout(WAIT, async {
                wire.write_u32((hello.len() + 2) as u32).await?;
                wire.write_all(&[20, 0]).await?;
                wire.write_all(hello).await
            })
            .await
            .map_err(|_| bad())??;
        }
        Ok(Self {
            wire,
            message: Vec::new(),
            header: [0; 4],
            filled: 0,
            tree_wire: shared.meta.pieces.is_empty() || shared.meta.alternative == Some(hash),
            pex: connections
                .pex
                .clone()
                .filter(|_| exchange)
                .map(|send| Exchange {
                    hash,
                    net: connections.net,
                    send,
                    next: None,
                }),
            available: None,
            count: shared.meta.count(),
            unchoked: false,
            pipeline: INITIAL_PIPELINE,
            request_limit: DEFAULT_PIPELINE,
            fast,
            allowed: Vec::new(),
            cancelled: VecDeque::new(),
        })
    }
    async fn wait_for_upload(
        &mut self,
        shared: &Shared,
        connections: &Connections,
    ) -> io::Result<()> {
        if self.unchoked {
            return Ok(());
        }
        let patient = connections.patient.try_acquire().ok();
        let budget = if patient.is_some() {
            WAIT_FOR_UPLOAD
        } else {
            ROTATE_AFTER
        };
        timeout(budget, async {
            loop {
                if self.unchoked
                    || self
                        .allowed
                        .iter()
                        .any(|&i| self.has(i) && shared.can_fetch(i))
                {
                    return Ok(());
                }
                if self.next().await? {
                    // Unsolicited blocks are never accepted as playback data.
                    return Err(bad());
                }
            }
        })
        .await
        .map_err(|_| bad())?
    }
    fn has(&self, index: u32) -> bool {
        // Allowed Fast is permission, not a claim that a piece exists.
        let present = self.available.as_ref().map_or(self.unchoked, |bits| {
            bits[index as usize / 8] & (0x80 >> (index % 8)) != 0
        });
        present && (self.unchoked || self.allowed.contains(&index))
    }
    // Only the read half of an idle operation is cancellation safe. Never
    // abandon a partial header, payload or reply when new work arrives.
    async fn frame(&mut self) -> io::Result<()> {
        while self.filled < 4 {
            let read = self.wire.read(&mut self.header[self.filled..]).await?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.filled += read;
        }
        let n = u32::from_be_bytes(self.header) as usize;
        if n > 128 * 1024 {
            return Err(bad());
        }
        self.message.resize(n, 0);
        while self.filled - 4 < n {
            let read = self.wire.read(&mut self.message[self.filled - 4..]).await?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.filled += read;
        }
        self.filled = 0;
        Ok(())
    }
    async fn next(&mut self) -> io::Result<bool> {
        self.frame().await?;
        Ok(self.handle().await? && !self.late_reply())
    }
    // A seek can leave a response in flight during a choke, while idle,
    // or during the next v2 proof. Discard only the exact cancelled range.
    fn late_reply(&mut self) -> bool {
        let b = &self.message;
        if b.len() < 10 || b[0] != 7 {
            return false;
        }
        let key = (number(&b[1..5]), number(&b[5..9]) as usize, b.len() - 9);
        let Some(pos) = self.cancelled.iter().position(|&r| r == key) else {
            return false;
        };
        self.cancelled.remove(pos);
        true
    }
    async fn handle(&mut self) -> io::Result<bool> {
        let n = self.message.len();
        if n == 0 {
            return Ok(false);
        }
        match self.message[0] {
            0 => self.unchoked = false,
            1 => self.unchoked = true,
            4 if n == 5 => {
                let index = number(&self.message[1..]) as usize;
                if index >= self.count {
                    return Err(bad());
                }
                let bits = self
                    .available
                    .get_or_insert_with(|| vec![0; self.count.div_ceil(8)]);
                bits[index / 8] |= 0x80 >> (index % 8);
            }
            5 if n == self.count.div_ceil(8) + 1 => self.available = Some(self.message[1..].into()),
            7 => return Ok(true),
            // We never announce pieces, so reject incoming hash requests.
            21 if n == 49 => {
                self.wire.write_u32(49).await?;
                self.message[0] = 23;
                self.wire.write_all(&self.message).await?;
            }
            20 if n >= 2 && self.message[1] == 0 => {
                // BEP 10 allows the peer to reduce its request queue even on
                // an existing wire. Drain outstanding replies before refilling.
                if let Some(max) = super::bencode::parse(&self.message[2..])
                    .as_ref()
                    .and_then(request_limit)
                {
                    self.request_limit = max;
                    self.pipeline = self.pipeline.min(max);
                }
            }
            20 if n >= 2 => {
                if let Some(pex) = &mut self.pex
                    && self.message[1] == 2
                    && pex.next.is_none_or(|t| t <= Instant::now())
                {
                    let addrs = super::discovery::pex(&self.message[2..], pex.net);
                    if !addrs.is_empty() {
                        let _ = pex.send.try_send((pex.hash, addrs));
                    }
                    pex.next = Some(Instant::now() + Duration::from_secs(30));
                }
            }
            13..=17 if !self.fast => return Err(bad()),
            14 | 15 if n == 1 => {
                let mask = if self.message[0] == 14 { 0xff } else { 0 };
                self.available = Some(vec![mask; self.count.div_ceil(8)]);
            }
            17 if n == 5 => {
                let index = number(&self.message[1..]);
                if index as usize >= self.count {
                    return Err(bad());
                }
                if self.allowed.len() < MAX_ALLOWED && !self.allowed.contains(&index) {
                    self.allowed.push(index);
                }
            }
            16 if n == 13 => {
                let rejected = (
                    number(&self.message[1..5]),
                    number(&self.message[5..9]) as usize,
                    number(&self.message[9..]) as usize,
                );
                // A rejection of a cancelled block is a normal acknowledgment.
                if let Some(pos) = self.cancelled.iter().position(|&r| r == rejected) {
                    self.cancelled.remove(pos);
                } else {
                    return Err(bad());
                }
            }
            // We never upload. Fast requires an explicit rejection.
            6 if self.fast && n == 13 => {
                self.message[0] = 16;
                self.wire.write_u32(13).await?;
                self.wire.write_all(&self.message).await?;
            }
            13 if n == 5 => {}
            13..=17 => return Err(bad()),
            _ => {}
        }
        Ok(false)
    }
    // BEP 3 cancels have the same fields as requests. A late reply may be
    // in flight, so remember only exact cancelled ranges, never their data.
    async fn cancel(&mut self, index: u32, len: usize, sent: &[bool]) -> io::Result<()> {
        let mut batch = Vec::with_capacity(17 * self.pipeline);
        for (block, _) in sent.iter().enumerate().filter(|(_, received)| !**received) {
            let pos = block * BLOCK;
            let amount = (len - pos).min(BLOCK);
            batch.extend([0, 0, 0, 13, 8]);
            batch.extend(index.to_be_bytes());
            batch.extend((pos as u32).to_be_bytes());
            batch.extend((amount as u32).to_be_bytes());
            if self.cancelled.len() == 2 * MAX_PIPELINE {
                self.cancelled.pop_front();
            }
            self.cancelled.push_back((index, pos, amount));
        }
        timeout(WAIT, self.wire.write_all(&batch))
            .await
            .map_err(|_| bad())?
    }
    async fn piece(&mut self, shared: &Shared, index: u32) -> io::Result<Option<Vec<u8>>> {
        let meta = &shared.meta;
        if self.tree_wire
            && let Some(req) = meta.v2.as_ref().and_then(|layout| layout.request(index))
        {
            self.wire.write_u32(49).await?;
            self.wire.write_u8(21).await?;
            self.wire.write_all(&req.header).await?;
            let deadline = Instant::now() + WAIT;
            loop {
                if timeout_at(deadline, self.next())
                    .await
                    .map_err(|_| bad())??
                {
                    return Err(bad());
                }
                match self.message.first() {
                    Some(22) if req.accept(&self.message[1..]) => break,
                    Some(22) => return Err(io::ErrorKind::InvalidData.into()),
                    Some(23) => return Err(bad()),
                    _ => {}
                }
            }
        }
        let len = meta.length(index);
        let saved = {
            let mut cache = shared.cache.lock().map_err(|_| bad())?;
            if cache.target == index {
                cache.partial.take()
            } else {
                None
            }
        };
        let mut mixed = saved.is_some();
        let mut partial = saved.unwrap_or_else(|| PartialPiece::empty(len));
        let deadline = Instant::now() + Duration::from_secs(72);
        let result = loop {
            match timeout_at(deadline, self.blocks(shared, index, &mut partial)).await {
                Ok(Ok(true)) if meta.verify(index, &partial.bytes) => {
                    return Ok(Some(partial.bytes));
                }
                Ok(Ok(true)) if mixed => {
                    // The disconnected peer may have supplied the bad block.
                    // Reuse the current connection for one clean copy, within
                    // the original deadline and memory budget.
                    mixed = false;
                    partial.received.fill(false);
                    partial.blocks = 0;
                }
                Ok(result) => break result,
                Err(_) => break Err(io::ErrorKind::TimedOut.into()),
            }
        };
        match result {
            Ok(false) => Ok(None),
            Ok(true) => Err(io::ErrorKind::InvalidData.into()),
            Err(e) => {
                // Staged blocks are not trusted. Never reuse a rejected hash
                // or a superseded seek, and do not exceed the piece budget.
                if partial.blocks > 0
                    && partial.blocks < partial.received.len()
                    && let Ok(mut c) = shared.cache.lock()
                    && !c.ended
                    && c.target == index
                    && c.busy.contains(&index)
                    && !c.racing.contains(&index)
                    && !c.pieces.iter().any(|(i, _)| *i == index)
                {
                    c.partial = Some(partial);
                }
                Err(e)
            }
        }
    }
    async fn blocks(
        &mut self,
        shared: &Shared,
        index: u32,
        partial: &mut PartialPiece,
    ) -> io::Result<bool> {
        let len = partial.bytes.len();
        let received = &mut partial.received;
        let bytes = &mut partial.bytes;
        let (mut sent, mut done) = (0, 0);
        let options = &shared.meta.buffering;
        let cap = if options.compact || !options.ram {
            DEFAULT_PIPELINE
        } else {
            MAX_PIPELINE
        };
        // Register once per piece. While waiting on a silent peer the
        // decoder can change position, or a spare peer can finish first.
        let obsolete = shared.obsolete(index);
        tokio::pin!(obsolete);
        // Some peers grant an upload slot before they start sending data.
        // Start with a short queue and expand it as requested blocks arrive.
        let mut expires = Instant::now()
            + if self.pipeline <= INITIAL_PIPELINE {
                FIRST_BLOCK
            } else {
                WAIT
            };
        let mut batch = [0u8; 17 * MAX_PIPELINE];
        while done < received.len() {
            if !self.has(index) {
                return Err(bad());
            }
            let mut used = 0;
            while sent < received.len() && sent - done < self.pipeline {
                if received[sent] {
                    sent += 1;
                    done += 1;
                    continue;
                }
                let pos = sent * BLOCK;
                let packet = &mut batch[used..used + 17];
                packet[..5].copy_from_slice(&[0, 0, 0, 13, 6]);
                packet[5..9].copy_from_slice(&index.to_be_bytes());
                packet[9..13].copy_from_slice(&(pos as u32).to_be_bytes());
                packet[13..].copy_from_slice(&((len - pos).min(BLOCK) as u32).to_be_bytes());
                sent += 1;
                used += 17;
            }
            if done == received.len() {
                break;
            }
            if used > 0 {
                timeout_at(expires, self.wire.write_all(&batch[..used]))
                    .await
                    .map_err(|_| bad())??
            }
            // frame() preserves partially read headers and payloads. Do not
            // interrupt handle(), which may itself be writing a reply.
            tokio::select! {
                biased;
                _ = &mut obsolete => {
                    self.cancel(index, len, &received[..sent]).await?;
                    return Ok(false);
                }
                result = timeout_at(expires, self.frame()) => result.map_err(|_| bad())??,
            }
            if !timeout_at(expires, self.handle())
                .await
                .map_err(|_| bad())??
            {
                continue;
            }
            let data = &self.message;
            if data.len() <= 9 {
                return Err(bad());
            }
            let incoming = number(&data[1..5]);
            let start = number(&data[5..9]) as usize;
            let block = start / BLOCK;
            if incoming != index
                || !start.is_multiple_of(BLOCK)
                || block >= sent
                || received[block]
                || data.len() - 9 != (len - start).min(BLOCK)
            {
                if self.late_reply() {
                    continue;
                }
                return Err(bad());
            }
            bytes[start..start + data.len() - 9].copy_from_slice(&data[9..]);
            partial.blocks += 1;
            let stale = if let Ok(mut c) = shared.cache.lock() {
                c.stage = c.stage.max(PeerStage::Receiving);
                if c.target == index {
                    c.last_block = Some((index, std::time::Instant::now()));
                }
                shared.superseded(&c, index)
            } else {
                return Err(bad());
            };
            received[block] = true;
            done += 1;
            self.pipeline = (self.pipeline + 1).min(self.request_limit).min(cap);
            // Only a requested block resets the stall deadline. Keepalives
            // and late replies from an old seek do not count as progress.
            expires = Instant::now() + Duration::from_secs(12);
            if stale && done < received.len() {
                self.cancel(index, len, &received[..sent]).await?;
                return Ok(false);
            }
        }
        Ok(true)
    }
}
pub(super) fn request_limit(hello: &super::bencode::Value<'_>) -> Option<usize> {
    let limit = hello.get(b"reqq")?.uint()?;
    (limit > 0).then(|| limit.min(MAX_PIPELINE as u64) as usize)
}
fn number(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes.try_into().expect("four-byte field"))
}

#[derive(Default)]
struct TransferProgress {
    connected: bool,
    verified: bool,
    partial: bool,
}

pub(super) async fn download(
    shared: Arc<Shared>,
    addr: super::discovery::Candidate,
    connections: Connections,
) -> io::Result<()> {
    // Any peer can disconnect after the swarm handshake but before the
    // first block, including legacy peers without extension negotiation.
    // Reuse the same address and route, omitting optional peer exchange.
    let mut connections = connections;
    // Bound consecutive retries rather than disconnects over the whole
    // movie. Only a verified piece replenishes the budget. Neither a
    // handshake nor repeated fragments can sustain a retry loop.
    let mut retry = 0;
    let mut useful = false;
    while let Some(&delay) = [0, 350, 1250].get(retry) {
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
            if shared.cache.lock().map_err(|_| bad())?.ended {
                return Ok(());
            }
        }
        let mut progress = TransferProgress::default();
        let result = transfer(&shared, addr, &connections, &mut progress).await;
        if progress.verified {
            retry = 0;
        }
        retry += 1;
        useful |= progress.verified || progress.partial;
        match result {
            Err(err) if err.kind() == io::ErrorKind::InvalidData => return Err(err),
            Err(_) if useful => {}
            Err(err)
                if progress.connected
                    && matches!(
                        err.kind(),
                        io::ErrorKind::UnexpectedEof
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionAborted
                    ) =>
            {
                connections.pex = None;
            }
            result => return result,
        }
    }
    Err(bad())
}

async fn transfer(
    shared: &Shared,
    addr: super::discovery::Candidate,
    connections: &Connections,
    progress: &mut TransferProgress,
) -> io::Result<()> {
    let mut peer = Peer::connect(addr, shared, connections).await?;
    progress.connected = true;
    let mut idle_until = None;
    loop {
        peer.wait_for_upload(shared, connections).await?;
        shared.reached(PeerStage::Ready);
        let signal = shared.work.notified();
        match shared.reserve(|i| peer.has(i), true)? {
            Some(index) => {
                idle_until = None;
                match peer.piece(shared, index).await {
                    Ok(data) => {
                        if data.is_some() {
                            shared.update_source(addr, true);
                        }
                        progress.verified |= data.is_some();
                        shared.complete(index, data)
                    }
                    Err(err) => {
                        if err.kind() == io::ErrorKind::InvalidData {
                            shared.update_source(addr, false);
                            shared.reached(PeerStage::InvalidPiece);
                        }
                        progress.partial = shared
                            .cache
                            .lock()
                            .is_ok_and(|c| c.target == index && c.partial.is_some());
                        shared.complete(index, None);
                        return Err(err);
                    }
                }
            }
            None => {
                let (rescue, missing) = {
                    let cache = shared.cache.lock().map_err(|_| bad())?;
                    (
                        shared.rescue(&cache, |i| peer.has(i)).map(|(_, wait)| wait),
                        !cache.cached(cache.target) && !peer.has(cache.target),
                    )
                };
                let until = if missing {
                    Some(*idle_until.get_or_insert_with(|| Instant::now() + ROTATE_AFTER))
                } else {
                    idle_until = None;
                    None
                };
                // A peer may unchoke before it sends HAVE or a bitfield. An
                // idle connection must still consume these and PEX messages.
                tokio::select! {
                    biased;
                    _=signal=>{},
                    _=tokio::time::sleep(rescue.unwrap_or_default()),if rescue.is_some()=>{},
                    _=tokio::time::sleep_until(until.unwrap_or_else(Instant::now)),if until.is_some()=>return Err(bad()),
                    result=peer.frame()=>{
                        result?;
                        if timeout(WAIT,peer.handle()).await.map_err(|_|bad())?? && !peer.late_reply() {
                            return Err(bad());
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Torrent;
    use super::*;
    use std::net::Ipv4Addr;

    fn unchoked(wire: tokio::io::DuplexStream, count: usize) -> Peer {
        Peer {
            wire: Box::new(wire),
            message: Vec::new(),
            header: [0; 4],
            filled: 0,
            pex: None,
            tree_wire: false,
            available: None,
            count,
            unchoked: true,
            pipeline: INITIAL_PIPELINE,
            request_limit: DEFAULT_PIPELINE,
            fast: false,
            allowed: Vec::new(),
            cancelled: VecDeque::new(),
        }
    }

    #[tokio::test]
    async fn a_seek_interrupts_a_silent_peer_before_its_first_block() {
        use super::super::{Reader, session::sample, tests::local_session};
        let mut meta = sample(20);
        let video = vec![23u8; BLOCK];
        meta.pieces[12] = Sha1::digest(&video).into();
        let reader = Reader(Arc::new(local_session(meta)));
        let (rx, mut sender) = tokio::io::duplex(BLOCK * 2);
        let mut peer = unchoked(rx, 20);
        let serve = async {
            let mut packet = [0; 17];
            sender.read_exact(&mut packet).await.unwrap();
            assert_eq!(packet[4], 6);
            assert_eq!(number(&packet[5..9]), 0);
            // No block ever arrives for the old request. The same wire
            // becomes useful again only once we cancel and request #12.
            let start = Instant::now();
            reader.seek_hint((BLOCK * 12) as u64);
            for (id, piece) in [(8, 0), (6, 12)] {
                sender.read_exact(&mut packet).await.unwrap();
                assert_eq!(packet[4], id);
                assert_eq!(number(&packet[5..9]), piece);
            }
            sender.write_u32((BLOCK + 9) as u32).await.unwrap();
            sender.write_u8(7).await.unwrap();
            sender.write_all(&packet[5..13]).await.unwrap();
            sender.write_all(&video).await.unwrap();
            start
        };
        let client = async {
            let shared = &reader.0;
            assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
            assert!(peer.piece(shared, 0).await.unwrap().is_none());
            shared.complete(0, None);
            assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(12));
            let data = peer.piece(shared, 12).await.unwrap();
            assert_eq!(data.as_ref(), Some(&video));
            shared.complete(12, data);
        };
        let (start, ()) = timeout(Duration::from_secs(1), async {
            tokio::join!(serve, client)
        })
        .await
        .expect("seek waited for the old peer timeout");
        println!(
            "In-memory seek to a verified 16 KiB piece in {:?}",
            start.elapsed()
        );
        let mut bytes = [0; 16];
        assert_eq!(reader.read_at((12 * BLOCK) as u64, &mut bytes).unwrap(), 16);
        assert_eq!(bytes, [23; 16]);
    }

    #[tokio::test]
    async fn rescue_interrupts_a_partial_frame_and_drains_only_its_cancelled_reply() {
        use super::super::{session::sample, tests::local_session};
        use futures_util::FutureExt;
        let mut meta = sample(4);
        let video = vec![5u8; BLOCK];
        meta.pieces[0] = Sha1::digest(&video).into();
        let shared = local_session(meta);
        assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
        let (rx, mut tx) = tokio::io::duplex(BLOCK * 2);
        let mut peer = unchoked(rx, 4);
        let mut packet = [0; 17];
        let mut late = ((9 + BLOCK) as u32).to_be_bytes().to_vec();
        late.push(7);
        late.extend([0; 8]);
        late.extend([35; BLOCK]);
        {
            let mut receiving = Box::pin(peer.piece(&shared, 0));
            assert!(receiving.as_mut().now_or_never().is_none());
            tx.read_exact(&mut packet).await.unwrap();
            assert_eq!(packet[4], 6);
            tx.write_all(&late[..11]).await.unwrap();
            assert!(receiving.as_mut().now_or_never().is_none());
            let old = std::time::Instant::now() - Duration::from_secs(2);
            shared.cache.lock().unwrap().started.insert(0, old);
            assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
            assert!(shared.meta.verify(0, &video));
            shared.complete(0, Some(video));
            assert!(
                timeout(Duration::from_secs(1), receiving)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_none()
            );
        }
        shared.complete(0, None);
        assert_eq!(peer.filled, 11);
        tx.read_exact(&mut packet).await.unwrap();
        assert_eq!(packet[4], 8);
        tx.write_all(&late[11..]).await.unwrap();
        assert!(!peer.next().await.unwrap());
        assert!(peer.cancelled.is_empty());
        tx.write_all(&late).await.unwrap();
        assert!(
            peer.next().await.unwrap(),
            "an unsolicited repeat must be rejected"
        );
        let cache = shared.cache.lock().unwrap();
        assert!(cache.busy.is_empty() && cache.racing.is_empty());
        assert_eq!(cache.pieces[0].1[0], 5);
    }

    #[tokio::test]
    async fn a_large_advertised_queue_fills_a_piece_in_fewer_request_rounds() {
        // The fixture returns one entire request window at a time. Count
        // actual wire rounds rather than inferring internet throughput.
        let video = vec![23u8; 256 * BLOCK];
        for (advertised, compact, cap, expected) in [
            (false, false, 32, 11),
            (true, true, 32, 11),
            (true, false, 64, 8),
        ] {
            let mut meta = super::super::session::sample(1);
            meta.size = video.len();
            meta.total = video.len() as u64;
            meta.movies[0].bytes = meta.total;
            meta.pieces[0] = Sha1::digest(&video).into();
            meta.buffering.compact = compact;
            let session = super::super::tests::local_session(meta);
            let (rx, mut tx) = tokio::io::duplex(BLOCK * 2);
            let mut peer = unchoked(rx, 1);
            if advertised {
                let msg = b"\x14\x00d4:reqqi128ee";
                tx.write_u32(msg.len() as u32).await.unwrap();
                tx.write_all(msg).await.unwrap();
                assert!(!peer.next().await.unwrap());
            }
            let serve = async {
                let mut sent = 0;
                let mut rounds = 0;
                let mut window = INITIAL_PIPELINE;
                while sent < 256 {
                    let n = window.min(256 - sent);
                    let mut requests = vec![0u8; n * 17];
                    tx.read_exact(&mut requests).await.unwrap();
                    for packet in requests.as_chunks::<17>().0 {
                        assert_eq!(packet[..5], [0, 0, 0, 13, 6]);
                        assert_eq!(number(&packet[9..13]) as usize, sent * BLOCK);
                        tx.write_u32((BLOCK + 9) as u32).await.unwrap();
                        tx.write_u8(7).await.unwrap();
                        tx.write_all(&packet[5..13]).await.unwrap();
                        tx.write_all(&video[..BLOCK]).await.unwrap();
                        sent += 1;
                    }
                    rounds += 1;
                    window = (window * 2).min(cap);
                }
                rounds
            };
            let (rounds, payload) =
                timeout(WAIT, async { tokio::join!(serve, peer.piece(&session, 0)) })
                    .await
                    .unwrap();
            assert_eq!(payload.unwrap().as_ref(), Some(&video));
            assert_eq!(peer.pipeline, cap);
            assert_eq!(rounds, expected);
            println!(
                "Verified 4 MiB, advertised={advertised} compact={compact} request rounds={rounds}"
            );
        }
    }

    #[tokio::test]
    async fn a_small_peer_request_queue_is_respected_across_the_entire_piece() {
        let video = vec![23u8; 6 * BLOCK];
        let mut meta = super::super::session::sample(1);
        meta.size = video.len();
        meta.total = video.len() as u64;
        meta.movies[0].bytes = meta.total;
        meta.pieces[0] = Sha1::digest(&video).into();
        let session = super::super::tests::local_session(meta);
        let (rx, mut sender) = tokio::io::duplex(BLOCK * 2);
        let mut peer = unchoked(rx, 1);
        let serve = async {
            let msg = b"\x14\x00d4:reqqi1ee";
            sender.write_u32(msg.len() as u32).await.unwrap();
            sender.write_all(msg).await.unwrap();
            for block in 0..6 {
                let mut req = [0; 17];
                sender.read_exact(&mut req).await.unwrap();
                assert_eq!(number(&req[9..13]) as usize, block * BLOCK);
                assert!(
                    timeout(Duration::from_millis(8), sender.read_u8())
                        .await
                        .is_err()
                );
                sender.write_u32((BLOCK + 9) as u32).await.unwrap();
                sender.write_u8(7).await.unwrap();
                sender.write_all(&req[5..13]).await.unwrap();
                sender.write_all(&video[..BLOCK]).await.unwrap();
            }
        };
        let client = async {
            assert!(!peer.next().await.unwrap());
            assert_eq!(
                peer.piece(&session, 0).await.unwrap().as_deref(),
                Some(video.as_slice())
            );
            assert_eq!(peer.pipeline, 1);
        };
        timeout(WAIT, async { tokio::join!(serve, client) })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn seek_cancels_old_blocks_and_reuses_peer_with_late_data() {
        let mut meta = super::super::session::sample(12);
        let video = vec![17u8; 4 * BLOCK];
        meta.size = video.len();
        meta.total = (12 * video.len()) as u64;
        meta.movies[0].bytes = meta.total;
        meta.pieces[9] = Sha1::digest(&video).into();
        let session = super::super::tests::local_session(meta);
        let (rx, mut sender) = tokio::io::duplex(BLOCK * 2);
        let mut peer = unchoked(rx, 12);
        let serve = async {
            for (id, index, blocks) in [(6, 0, 0..4), (8, 0, 1..4), (6, 9, 0..4)] {
                for block in blocks {
                    let mut packet = [0; 17];
                    sender.read_exact(&mut packet).await.unwrap();
                    assert_eq!(&packet[..5], &[0, 0, 0, 13, id]);
                    assert_eq!(number(&packet[5..9]), index);
                    assert_eq!(number(&packet[9..13]) as usize, block * BLOCK);
                    assert_eq!(number(&packet[13..]) as usize, BLOCK);
                }
                if id == 6 && index == 0 {
                    let mut cache = session.cache.lock().unwrap();
                    cache.target = 9;
                    cache.waiting.insert(9, 1);
                }
                for block in if id == 8 {
                    1..2
                } else if index == 0 {
                    0..1
                } else {
                    0..4
                } {
                    sender.write_u32((BLOCK + 9) as u32).await.unwrap();
                    sender.write_u8(7).await.unwrap();
                    sender.write_u32(index).await.unwrap();
                    sender.write_u32((block * BLOCK) as u32).await.unwrap();
                    sender.write_all(&video[..BLOCK]).await.unwrap();
                }
            }
        };
        let client = async {
            assert!(peer.piece(&session, 0).await.unwrap().is_none());
            assert_eq!(
                peer.piece(&session, 9).await.unwrap().as_deref(),
                Some(video.as_slice())
            );
            assert_eq!(peer.cancelled.len(), 2);
        };
        timeout(WAIT, async { tokio::join!(serve, client) })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn allowed_fast_fetches_only_an_offered_piece_while_choked() {
        let server = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = server.local_addr().unwrap();
        let connections = Connections::open(Network::Loopback).await;
        let video = vec![19; BLOCK];
        let mut meta = super::super::session::sample(3);
        meta.pieces[0] = Sha1::digest(&video).into();
        let session = super::super::tests::local_session(meta);
        let serve = async {
            let (mut wire, _) = server.accept().await.unwrap();
            let mut hello = [0; 68];
            wire.read_exact(&mut hello).await.unwrap();
            assert_ne!(hello[27] & FAST, 0);
            hello[48..].fill(3);
            wire.write_all(&hello).await.unwrap();
            let mut startup = [0; 10];
            wire.read_exact(&mut startup).await.unwrap();
            assert_eq!(startup, [0, 0, 0, 1, 15, 0, 0, 0, 1, 2]);
            // Have none, Allowed Fast #0, Have #1. Neither can be requested yet.
            wire.write_all(&[
                0, 0, 0, 1, 15, 0, 0, 0, 5, 17, 0, 0, 0, 0, 0, 0, 0, 5, 4, 0, 0, 0, 1,
            ])
            .await
            .unwrap();
            assert!(
                timeout(Duration::from_millis(60), wire.read_u8())
                    .await
                    .is_err()
            );
            wire.write_all(&[0, 0, 0, 5, 4, 0, 0, 0, 0]).await.unwrap();
            let mut packet = [0; 17];
            wire.read_exact(&mut packet).await.unwrap();
            assert_eq!(&packet[..5], &[0, 0, 0, 13, 6]);
            assert_eq!(number(&packet[5..9]), 0);
            wire.write_u32((9 + BLOCK) as u32).await.unwrap();
            wire.write_all(&[7, 0, 0, 0, 0, 0, 0, 0, 0]).await.unwrap();
            wire.write_all(&video).await.unwrap();
        };
        let client = async {
            let mut peer = Peer::connect((session.meta.hash, addr), &session, &connections)
                .await
                .unwrap();
            peer.wait_for_upload(&session, &connections).await.unwrap();
            assert!(!peer.unchoked && peer.has(0) && !peer.has(1));
            assert_eq!(
                peer.piece(&session, 0).await.unwrap().as_deref(),
                Some(video.as_slice())
            );
        };
        timeout(WAIT, async { tokio::join!(serve, client) })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn interrupted_piece_keeps_only_missing_ranges_and_checks_whole_digest() {
        for (corrupt, bad_retry) in [(false, false), (true, false), (true, true)] {
            let video = vec![92u8; BLOCK * 3];
            let mut meta = super::super::session::sample(1);
            meta.total = video.len() as u64;
            meta.size = video.len();
            meta.pieces[0] = Sha1::digest(&video).into();
            let mut session = super::super::tests::local_session(meta);
            session.slots = 1;
            for pass in 0..2 {
                assert_eq!(session.reserve(|_| true, true).unwrap(), Some(0));
                let (user, mut remote) = tokio::io::duplex(BLOCK * 4);
                let mut peer = unchoked(user, 1);
                let send = async move {
                    for &pos in if pass == 0 {
                        &[0, BLOCK, 2 * BLOCK][..]
                    } else if corrupt {
                        &[0, 2 * BLOCK, 0, BLOCK, 2 * BLOCK][..]
                    } else {
                        &[0, 2 * BLOCK][..]
                    } {
                        let mut req = [0; 17];
                        remote.read_exact(&mut req).await.unwrap();
                        assert_eq!(pos, number(&req[9..13]) as usize);
                        if pass == 0 && pos != BLOCK {
                            continue;
                        }
                        remote.write_u32((BLOCK + 9) as u32).await.unwrap();
                        remote.write_u8(7).await.unwrap();
                        remote.write_all(&req[5..13]).await.unwrap();
                        let byte = if pass == 0 && corrupt || bad_retry {
                            5
                        } else {
                            92
                        };
                        remote.write_all(&vec![byte; BLOCK]).await.unwrap();
                    }
                };
                let (result, ()) =
                    timeout(WAIT, async { tokio::join!(peer.piece(&session, 0), send) })
                        .await
                        .unwrap();
                if pass == 0 {
                    assert!(result.is_err());
                    session.complete(0, None);
                    let cache = session.cache.lock().unwrap();
                    assert!(cache.pieces.is_empty());
                    assert_eq!(cache.partial.as_ref().unwrap().blocks, 1);
                } else if bad_retry {
                    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
                    assert!(session.cache.lock().unwrap().partial.is_none());
                } else {
                    assert_eq!(result.unwrap().as_deref(), Some(video.as_slice()));
                }
            }
        }
    }

    #[tokio::test]
    async fn peer_closes_on_exchange_then_serves_verified_video_without_it() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let data = vec![7u8; BLOCK];
        let mut meta = super::super::session::sample(1);
        meta.pieces[0] = Sha1::digest(&data).into();
        let shared = Arc::new(super::super::tests::local_session(meta));
        let mut con = Connections::open(Network::Loopback).await;
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        con.pex = Some(tx);
        let worker = tokio::spawn(download(shared.clone(), (shared.meta.hash, addr), con));
        let serve = async {
            for extensions in [true, false] {
                let (mut wire, _) = listener.accept().await.unwrap();
                let mut hello = [0; 68];
                wire.read_exact(&mut hello).await.unwrap();
                assert_eq!(hello[25] & 16 != 0, extensions);
                assert_eq!(hello[28..48], shared.meta.hash);
                hello[48..].fill(31);
                wire.write_all(&hello).await.unwrap();
                let mut opening = [0; 10];
                wire.read_exact(&mut opening).await.unwrap();
                assert_eq!(opening, [0, 0, 0, 1, 15, 0, 0, 0, 1, 2]);
                if extensions {
                    let mut pex = [0; 24];
                    wire.read_exact(&mut pex).await.unwrap();
                    assert_eq!(&pex[4..], b"\x14\x00d1:md6:ut_pexi2eee");
                    continue;
                }
                wire.write_all(&[0, 0, 0, 1, 14, 0, 0, 0, 1, 1])
                    .await
                    .unwrap();
                let mut request = [0; 17];
                wire.read_exact(&mut request).await.unwrap();
                assert_eq!(&request[..5], &[0, 0, 0, 13, 6]);
                wire.write_u32((BLOCK + 9) as u32).await.unwrap();
                wire.write_u8(7).await.unwrap();
                wire.write_all(&request[5..13]).await.unwrap();
                wire.write_all(&data).await.unwrap();
                loop {
                    if let Some((index, piece)) = shared.cache.lock().unwrap().pieces.front() {
                        assert_eq!(*index, 0);
                        assert_eq!(&piece[..], &data);
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
            shared.stop();
        };
        timeout(WAIT, serve).await.unwrap();
        worker.abort();
    }

    #[tokio::test]
    async fn delayed_have_and_disconnect_continue_at_next_verified_piece() {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let addr = listener.local_addr().unwrap();
        let mut meta = super::super::session::sample(2);
        for (i, piece) in meta.pieces.iter_mut().enumerate() {
            *piece = Sha1::digest(vec![i as u8; BLOCK]).into()
        }
        let shared = Arc::new(super::super::tests::local_session(meta));
        let mut con = Connections::open(Network::Loopback).await;
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        con.pex = Some(tx);
        let worker = tokio::spawn(download(shared.clone(), (shared.meta.hash, addr), con));
        let serve = async {
            for i in [0u32, 1] {
                let (mut wire, _) = listener.accept().await.unwrap();
                let mut hello = [0; 68];
                wire.read_exact(&mut hello).await.unwrap();
                assert_ne!(hello[25] & 16, 0);
                hello[48..].fill(32);
                wire.write_all(&hello).await.unwrap();
                let mut opening = [0; 10];
                wire.read_exact(&mut opening).await.unwrap();
                assert_eq!(opening, [0, 0, 0, 1, 15, 0, 0, 0, 1, 2]);
                assert_eq!(wire.read_u32().await.unwrap(), 20);
                let mut ext = [0; 20];
                wire.read_exact(&mut ext).await.unwrap();
                assert_eq!(&ext, b"\x14\x00d1:md6:ut_pexi2eee");
                wire.write_all(&[0, 0, 0, 1, 15, 0, 0, 0, 1, 1])
                    .await
                    .unwrap();
                let peers = b"\x14\x02d5:added6:\x7f\x00\x00\x01\x1a\xe1e";
                wire.write_u32(peers.len() as u32).await.unwrap();
                wire.write_all(peers).await.unwrap();
                let (hash, list) = rx.recv().await.unwrap();
                assert_eq!(hash, shared.meta.hash);
                assert_eq!(list, vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 6881))]);
                wire.write_all(&[0, 0, 0]).await.unwrap();
                tokio::time::sleep(Duration::from_millis(15)).await;
                shared.work.notify_waiters();
                wire.write_all(&[5, 4]).await.unwrap();
                wire.write_u32(i).await.unwrap();
                let mut req = [0; 17];
                wire.read_exact(&mut req).await.unwrap();
                assert_eq!(number(&req[5..9]), i);
                wire.write_u32((BLOCK + 9) as u32).await.unwrap();
                wire.write_u8(7).await.unwrap();
                wire.write_all(&req[5..13]).await.unwrap();
                wire.write_all(&vec![i as u8; BLOCK]).await.unwrap();
            }
            while shared.cache.lock().unwrap().pieces.len() < 2 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            shared.stop();
        };
        timeout(WAIT, serve).await.unwrap();
        worker.abort();
    }

    #[tokio::test]
    async fn tunnel_never_creates_a_direct_udp_transport() {
        let connections = Connections::open(Network::Protected(0)).await;
        assert!(connections.utp.is_none());
        assert!(
            connections
                .transport("[2606:4700:4700::1111]:6881".parse().unwrap())
                .await
                .is_none()
        );
        assert!(connections.utp6.get().is_none());
    }

    #[tokio::test]
    async fn utp_only_peer_delivers_verified_video_when_tcp_is_silent() {
        utp_fixture(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).await;
    }
    #[tokio::test]
    async fn ipv6_utp_peer_delivers_verified_video_when_tcp_is_silent() {
        utp_fixture(SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, 0))).await;
    }
    async fn utp_fixture(bind: SocketAddr) {
        // On Windows an ephemeral UDP port may be excluded from TCP.
        // Reserve TCP first and use the same loopback port for both
        // transports. Retry only fixture allocation, never a failed read.
        let mut pair = None;
        for _ in 0..8 {
            let tcp = tokio::net::TcpListener::bind(bind).await.unwrap();
            if let Ok(server) = UtpSocketUdp::new_udp(tcp.local_addr().unwrap()).await {
                pair = Some((tcp, server));
                break;
            }
        }
        let (_silent_tcp, server) = pair.expect("no common loopback TCP and UDP port");
        let addr = server.bind_addr();
        let connections = Connections::open(Network::Loopback).await;
        assert!(connections.utp.is_some());
        let bytes = vec![42u8; BLOCK * 2];
        let mut raw=b"d8:announce25:http://example.org/remote4:infod6:lengthi32768e4:name9:Coast.mkv12:piece lengthi32768e6:pieces20:".to_vec();
        raw.extend(Sha1::digest(&bytes));
        raw.extend(b"ee");
        let meta = Torrent::parse(&raw).unwrap();
        let expected = meta.hash;
        let serve = async {
            let mut wire = server.accept().await.unwrap();
            let mut hello = [0; 68];
            wire.read_exact(&mut hello).await.unwrap();
            assert_eq!(&hello[28..48], &expected);
            hello[27] = 0; // Legacy peer without BEP 6.
            hello[48..].fill(3);
            wire.write_all(&hello).await.unwrap();
            let mut msg = [0u8; 5];
            wire.read_exact(&mut msg).await.unwrap();
            assert_eq!(msg, [0, 0, 0, 1, 2]);
            wire.write_all(&[0, 0, 0, 2, 5, 128, 0, 0, 0, 1, 1])
                .await
                .unwrap();
            for _ in 0..2 {
                let mut req = [0; 17];
                wire.read_exact(&mut req).await.unwrap();
                assert_eq!(req[4], 6);
                let from = number(&req[9..13]) as usize;
                let len = number(&req[13..]) as usize;
                let mut out = ((len + 9) as u32).to_be_bytes().to_vec();
                out.push(7);
                out.extend(&req[5..13]);
                out.extend(&bytes[from..from + len]);
                wire.write_all(&out).await.unwrap();
            }
            wire.flush().await.unwrap();
        };
        let read = async {
            let session = super::super::tests::local_session(meta);
            let mut p = Peer::connect((session.meta.hash, addr), &session, &connections)
                .await
                .unwrap();
            p.wait_for_upload(&session, &connections).await.unwrap();
            assert_eq!(
                p.piece(&session, 0).await.unwrap().as_deref(),
                Some(bytes.as_slice())
            );
        };
        timeout(WAIT, async { tokio::join!(serve, read) })
            .await
            .unwrap();
    }
}
