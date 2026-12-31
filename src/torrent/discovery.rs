//! Combine tracker results with a bounded, read-only BEP 5 / 32 / 43 lookup.
//! A protected stream never resolves bootstrap hosts or sends UDP. Per-pick
//! candidate addresses stay in memory and never appear in the media library.
use super::{
    Network, bad,
    bencode::{self, Value},
    tracker::{self, Tracker},
};
use futures_util::{
    Stream, StreamExt,
    stream::{self, FuturesUnordered},
};
use std::{
    collections::{HashSet, VecDeque},
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::{
    net::{UdpSocket, lookup_host},
    time::{Instant, timeout},
};

const QUERY_LIMIT: usize = 48;
const IN_FLIGHT: usize = 6;
const MAX_NODES: usize = 384;
const BOOTSTRAP: [(&str, u16); 3] = [
    ("router.bittorrent.com", 6881),
    ("dht.transmissionbt.com", 6881),
    ("router.utorrent.com", 6881),
];

pub(super) type Swarm = [u8; 20];
pub(super) type Batch = (Swarm, Vec<SocketAddr>);
pub(super) type Candidate = (Swarm, SocketAddr);
#[derive(Default)]
pub(super) struct Sources {
    pub private: bool,
    pub peers: Vec<SocketAddr>,
    pub nodes: Vec<SocketAddr>,
}
impl Sources {
    pub fn from_file(root: &Value<'_>, private: bool) -> Self {
        let mut sources = Self {
            private,
            ..Self::default()
        };
        if !private && let Some(nodes) = root.get(b"nodes").and_then(Value::list) {
            for pair in nodes.iter().take(32).filter_map(Value::list) {
                if let [host, port] = pair
                    && let Some(ip) = host
                        .bytes()
                        .and_then(|v| std::str::from_utf8(v).ok())
                        .and_then(|s| s.parse::<IpAddr>().ok())
                    && let Some(port) = port.uint().and_then(|p| u16::try_from(p).ok())
                {
                    sources.nodes.push(SocketAddr::new(ip, port));
                }
            }
        }
        sources
    }
    pub fn batches<'a>(
        &'a self,
        tracks: &'a [Tracker],
        net: Network,
        hashes: (Swarm, Option<Swarm>),
        total: u64,
        id: [u8; 20],
        port: u16,
    ) -> impl Stream<Item = Batch> + 'a {
        let (main, alternative) = hashes;
        let primary = self
            .find(tracks, net, main, total, id, port)
            .map(move |batch| (main, batch));
        // Only a validated hybrid has a second swarm. Give the primary a
        // head start. Once playback is healthy no more discovery is polled.
        let secondary = stream::iter(alternative.filter(|hash| *hash != main && !self.private))
            .flat_map(move |hash| {
                stream::once(async move {
                    tokio::time::sleep(Duration::from_millis(850)).await;
                })
                .flat_map(move |_| {
                    self.find(tracks, net, hash, total, id, port)
                        .map(move |batch| (hash, batch))
                })
            });
        stream::select(primary, secondary)
    }
    fn find<'a>(
        &'a self,
        tracks: &'a [Tracker],
        net: Network,
        hash: [u8; 20],
        total: u64,
        id: [u8; 20],
        port: u16,
    ) -> impl Stream<Item = Vec<SocketAddr>> + 'a {
        let direct = !self.private && matches!(net, Network::TorrentOnce);
        let mut nodes: Vec<_> = self
            .nodes
            .iter()
            .copied()
            .filter(|addr| net.permits_peer(*addr))
            .collect();
        let use_nodes = (!self.private && !matches!(net, Network::Protected(_)))
            && (direct || !nodes.is_empty());
        let has_candidates = !tracks.is_empty() || !self.peers.is_empty();
        let lookup = stream::once(async move {
            if use_nodes {
                if has_candidates {
                    tokio::time::sleep(Duration::from_millis(1100)).await;
                }
                if direct {
                    let mut jobs = stream::iter(BOOTSTRAP)
                        .map(|addr| async move {
                            let mut families = [None; 2];
                            if let Ok(Ok(answers)) =
                                timeout(Duration::from_millis(1400), lookup_host(addr)).await
                            {
                                for endpoint in answers.filter(|a| net.permits_peer(*a)) {
                                    families[endpoint.is_ipv6() as usize].get_or_insert(endpoint);
                                }
                            }
                            families
                        })
                        .buffer_unordered(3);
                    while let Some(result) = jobs.next().await {
                        nodes.extend(result.into_iter().flatten());
                    }
                }
            } else {
                nodes.clear()
            }
            Search::new(net, hash, nodes)
        })
        .flat_map(|s| {
            stream::unfold(s, |mut s| async move {
                let batch = s.next().await?;
                Some((batch, s))
            })
        });
        let hints = self
            .peers
            .iter()
            .copied()
            .filter(|&a| !self.private && net.permits_peer(a))
            .collect::<Vec<_>>();
        let trackers = tracker::batches(tracks, net, hash, total, id, port);
        stream::iter((!hints.is_empty()).then_some(hints)).chain(stream::select(trackers, lookup))
    }
}

// A single queue per lookup, bounded even when several peers report the same
// contacts or flood an extension with duplicates. Keep later sources reachable.
#[derive(Default)]
pub(super) struct Candidates {
    seen: HashSet<Candidate>,
    addresses: HashSet<SocketAddr>,
    pending: VecDeque<Candidate>,
    fallback: VecDeque<Candidate>,
    issued: usize,
}
impl Candidates {
    pub fn add(&mut self, net: Network, (hash, addresses): Batch) {
        let mut position = 0;
        for addr in addresses.into_iter().take(64) {
            if self.seen.len() >= 2048 {
                break;
            }
            if net.permits_peer(addr) && self.seen.insert((hash, addr)) {
                // A hybrid torrent may list the same peer twice. Give
                // different addresses a chance before redialling one with
                // the alternate swarm ID. Bound the delay of alternate IDs.
                if !self.addresses.insert(addr) {
                    self.fallback.push_back((hash, addr));
                    continue;
                }
                self.pending
                    .insert(position.min(self.pending.len()), (hash, addr));
                position += 2;
            }
        }
    }
    pub fn pop(&mut self) -> Option<Candidate> {
        if self.is_empty() {
            return None;
        }
        self.issued += 1;
        if self.pending.is_empty() || self.issued.is_multiple_of(7) {
            return self
                .fallback
                .pop_front()
                .or_else(|| self.pending.pop_front());
        }
        self.pending.pop_front()
    }
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty() && self.fallback.is_empty()
    }
}
pub(super) fn compact(raw: &[u8]) -> Option<SocketAddr> {
    let (ip, port) = raw.split_at_checked(raw.len().checked_sub(2)?)?;
    let ip = match ip.len() {
        4 => Ipv4Addr::from(<[u8; 4]>::try_from(ip).ok()?).into(),
        16 => Ipv6Addr::from(<[u8; 16]>::try_from(ip).ok()?).into(),
        _ => return None,
    };
    Some(SocketAddr::new(
        ip,
        u16::from_be_bytes(port.try_into().ok()?),
    ))
}
pub(super) fn pex(raw: &[u8], net: Network) -> Vec<SocketAddr> {
    let mut out = Vec::new();
    let Some(reply) = bencode::parse(raw) else {
        return out;
    };
    for (key, width) in [(b"added".as_slice(), 6), (b"added6", 18)] {
        if let Some(data) = reply.get(key).and_then(Value::bytes)
            && data.len().is_multiple_of(width)
        {
            for addr in data.chunks_exact(width).take(32).filter_map(compact) {
                if net.permits_peer(addr) && !out.contains(&addr) {
                    out.push(addr)
                }
            }
        }
    }
    out
}
type Distance = [u8; 20];
struct Answer {
    peers: Vec<SocketAddr>,
    nodes: Vec<(Distance, SocketAddr)>,
}
fn parse_response(
    packet: &[u8],
    tx: &[u8],
    target: &[u8; 20],
    net: Network,
    ipv6: bool,
) -> Option<Answer> {
    let response = bencode::parse(packet)?;
    if response.get(b"t")?.bytes()? != tx || response.get(b"y")?.bytes()? != b"r" {
        return None;
    }
    let result = response.get(b"r")?;
    if result.get(b"id")?.bytes()?.len() != 20 {
        return None;
    }
    let mut out = Answer {
        peers: vec![],
        nodes: vec![],
    };
    if let Some(values) = result.get(b"values").and_then(Value::list) {
        for addr in values
            .iter()
            .take(64)
            .filter_map(Value::bytes)
            .filter_map(compact)
        {
            if addr.is_ipv6() == ipv6 && net.permits_peer(addr) && !out.peers.contains(&addr) {
                out.peers.push(addr)
            }
        }
    }
    // No 'want' override. Follow compact nodes in the queried family.
    let (key, width) = if ipv6 {
        (b"nodes6".as_slice(), 38)
    } else {
        (b"nodes".as_slice(), 26)
    };
    if let Some(nodes) = result.get(key).and_then(Value::bytes) {
        for node in nodes.chunks_exact(width).take(16) {
            if let Some(addr) = compact(&node[20..])
                && net.permits_peer(addr)
            {
                out.nodes
                    .push((std::array::from_fn(|i| node[i] ^ target[i]), addr));
            }
        }
    }
    Some(out)
}
async fn query(net: Network, addr: SocketAddr, hash: [u8; 20], id: [u8; 20]) -> io::Result<Answer> {
    if !net.permits_peer(addr) || matches!(net, Network::Protected(_)) {
        return Err(bad());
    }
    let mut tx = [0; 4];
    getrandom::fill(&mut tx).map_err(|_| bad())?;
    let mut ask = b"d1:ad2:id20:".to_vec();
    ask.extend(id);
    ask.extend(b"9:info_hash20:");
    ask.extend(hash);
    ask.extend(b"e1:q9:get_peers2:roi1e1:t4:");
    ask.extend(tx);
    ask.extend(b"1:y1:qe");
    let bind = match (addr.is_ipv6(), matches!(net, Network::TorrentOnce)) {
        (false, true) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        (false, false) => IpAddr::V4(Ipv4Addr::LOCALHOST),
        (true, true) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
        (true, false) => IpAddr::V6(Ipv6Addr::LOCALHOST),
    };
    let socket = UdpSocket::bind((bind, 0)).await?;
    socket.connect(addr).await?;
    socket.send(&ask).await?;
    let mut packet = [0; 4096];
    for _ in 0..3 {
        let used = socket.recv(&mut packet).await?;
        if let Some(reply) = parse_response(&packet[..used], &tx, &hash, net, addr.is_ipv6()) {
            return Ok(reply);
        }
    }
    Err(bad())
}
type Lookup = futures_util::future::BoxFuture<'static, Option<Answer>>;
struct Search {
    net: Network,
    hash: [u8; 20],
    ids: [[u8; 20]; 2],
    pending: Vec<(Distance, SocketAddr)>,
    seen: HashSet<SocketAddr>,
    attempts: usize,
    active: FuturesUnordered<Lookup>,
    until: Instant,
}
impl Search {
    fn new(net: Network, hash: [u8; 20], nodes: Vec<SocketAddr>) -> Self {
        let mut ids = [[0; 20]; 2];
        let mut seen = HashSet::new();
        let mut pending = vec![];
        if !nodes.is_empty()
            && getrandom::fill(ids.as_flattened_mut()).is_ok()
            && !matches!(net, Network::Protected(_))
        {
            for addr in nodes {
                if net.permits_peer(addr) && seen.insert(addr) {
                    pending.push(([0; 20], addr))
                }
            }
        }
        Self {
            net,
            hash,
            ids,
            pending,
            seen,
            attempts: 0,
            active: FuturesUnordered::new(),
            until: Instant::now() + Duration::from_secs(13),
        }
    }
    async fn next(&mut self) -> Option<Vec<SocketAddr>> {
        loop {
            if Instant::now() >= self.until {
                return None;
            }
            while self.attempts < QUERY_LIMIT && self.active.len() < IN_FLIGHT {
                // Use separate node identities and give both DHTs a turn
                // within the original connection and query budgets.
                let Some(last) = self.pending.len().checked_sub(1) else {
                    break;
                };
                let want_v6 = self.attempts % 2 == 1;
                let next = self
                    .pending
                    .iter()
                    .rposition(|(_, a)| a.is_ipv6() == want_v6)
                    .unwrap_or(last);
                let (_, addr) = self.pending.remove(next);
                self.attempts += 1;
                let job = query(self.net, addr, self.hash, self.ids[addr.is_ipv6() as usize]);
                self.active.push(Box::pin(async move {
                    timeout(Duration::from_millis(1400), job).await.ok()?.ok()
                }))
            }
            let Some(answer) = self.active.next().await? else {
                continue;
            };
            for (d, a) in answer.nodes {
                if self.seen.len() < MAX_NODES && self.seen.insert(a) {
                    let ix = self.pending.partition_point(|(other, _)| other > &d);
                    self.pending.insert(ix, (d, a));
                }
            }
            if !answer.peers.is_empty() {
                return Some(answer.peers);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn read_only_lookup_follows_nodes_and_matches_transactions() {
        let first = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let next = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let addr = first.local_addr().unwrap();
        let hash = [7; 20];
        let service = async {
            for (i, socket) in [&first, &next].into_iter().enumerate() {
                let mut data = [0; 512];
                let (n, client) = socket.recv_from(&mut data).await.unwrap();
                let q = bencode::parse(&data[..n]).unwrap();
                assert_eq!(q.get(b"q").unwrap().bytes().unwrap(), b"get_peers");
                assert_eq!(q.get(b"ro").unwrap().uint(), Some(1));
                assert_eq!(
                    q.get(b"a")
                        .unwrap()
                        .get(b"info_hash")
                        .unwrap()
                        .bytes()
                        .unwrap(),
                    hash
                );
                let t = q.get(b"t").unwrap().bytes().unwrap();
                let mut reply = b"d1:rd2:id20:".to_vec();
                reply.extend([3; 20]);
                if i == 0 {
                    reply.extend(b"5:nodes26:");
                    reply.extend([8; 20]);
                    reply.extend([127, 0, 0, 1]);
                    reply.extend(next.local_addr().unwrap().port().to_be_bytes());
                } else {
                    reply.extend(b"6:valuesl6:");
                    reply.extend([127, 0, 0, 1, 1, 2]);
                    reply.extend(b"6:");
                    reply.extend([10, 0, 0, 1, 1, 2]);
                    reply.push(b'e');
                }
                reply.extend(b"e1:t4:");
                reply.extend(t);
                reply.extend(b"1:y1:re");
                let mut wrong = reply.clone();
                let mark = wrong.len() - 11;
                wrong[mark] ^= 0xff;
                assert!(parse_response(&wrong, t, &hash, Network::Loopback, false).is_none());
                socket.send_to(&wrong, client).await.unwrap();
                socket.send_to(&reply, client).await.unwrap();
            }
        };
        let mut search = Search::new(Network::Loopback, hash, vec![addr, addr]);
        let (_, result) = timeout(Duration::from_secs(3), async {
            tokio::join!(service, search.next())
        })
        .await
        .unwrap();
        assert_eq!(
            result.unwrap(),
            vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 258))]
        );
        assert!(search.next().await.is_none());
        assert_eq!(search.attempts, 2);
    }

    #[tokio::test]
    async fn ipv6_dht_follows_nodes6_and_keeps_discovery_in_its_family() {
        let first = UdpSocket::bind((Ipv6Addr::LOCALHOST, 0)).await.unwrap();
        let next = UdpSocket::bind((Ipv6Addr::LOCALHOST, 0)).await.unwrap();
        let hash = [13; 20];
        let service = async {
            for (i, socket) in [&first, &next].into_iter().enumerate() {
                let mut packet = [0; 512];
                let (n, client) = socket.recv_from(&mut packet).await.unwrap();
                assert!(client.is_ipv6());
                let q = bencode::parse(&packet[..n]).unwrap();
                assert_eq!(q.get(b"ro").unwrap().uint(), Some(1));
                assert_eq!(q.get(b"q").unwrap().bytes().unwrap(), b"get_peers");
                let mut reply = b"d1:rd2:id20:".to_vec();
                reply.extend([3; 20]);
                if i == 0 {
                    reply.extend(b"6:nodes638:");
                    reply.extend([9; 20]);
                    reply.extend(Ipv6Addr::LOCALHOST.octets());
                    reply.extend(next.local_addr().unwrap().port().to_be_bytes());
                } else {
                    reply.extend(b"6:valuesl6:");
                    reply.extend([127, 0, 0, 1, 1, 2]);
                    reply.extend(b"18:");
                    reply.extend(Ipv6Addr::LOCALHOST.octets());
                    reply.extend(6881_u16.to_be_bytes());
                    reply.push(b'e');
                }
                reply.extend(b"e1:t4:");
                reply.extend(q.get(b"t").unwrap().bytes().unwrap());
                reply.extend(b"1:y1:re");
                socket.send_to(&reply, client).await.unwrap();
            }
        };
        let mut search = Search::new(Network::Loopback, hash, vec![first.local_addr().unwrap()]);
        let (_, result) = timeout(Duration::from_secs(3), async {
            tokio::join!(service, search.next())
        })
        .await
        .unwrap();
        assert_eq!(
            result.unwrap(),
            vec![SocketAddr::from((Ipv6Addr::LOCALHOST, 6881))]
        );
        assert!(search.next().await.is_none());
        assert_eq!(search.attempts, 2);
    }

    #[tokio::test]
    async fn protected_and_private_lookups_do_not_start_udp_discovery() {
        let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, 1));
        let sources = Sources {
            nodes: vec![addr],
            peers: vec![addr],
            private: true,
        };
        let mut batches = Box::pin(sources.batches(
            &[],
            Network::Loopback,
            ([1; 20], Some([2; 20])),
            11,
            [3; 20],
            1234,
        ));
        assert!(
            timeout(Duration::from_millis(200), batches.next())
                .await
                .unwrap()
                .is_none()
        );
        let node = SocketAddr::from((Ipv4Addr::new(8, 8, 8, 8), 6881));
        let mut search = Search::new(Network::Protected(1), [1; 20], vec![node]);
        assert!(search.next().await.is_none());
        assert_eq!(search.attempts, 0);
    }

    #[test]
    fn peer_exchange_deduplicates_and_obeys_network_boundaries() {
        let mut raw = b"d5:added18:".to_vec();
        raw.extend([127, 0, 0, 1, 0, 1, 127, 0, 0, 1, 0, 1, 10, 0, 0, 1, 0, 1]);
        raw.extend(b"6:added618:");
        raw.extend(Ipv6Addr::LOCALHOST.octets());
        raw.extend([0, 2, b'e']);
        let allowed = pex(&raw, Network::Loopback);
        assert_eq!(allowed.len(), 2);
        assert!(pex(&raw, Network::Protected(2)).is_empty());
        assert!(pex(&raw, Network::TorrentOnce).is_empty());
        let mut queue = Candidates::default();
        for id in [1, 1, 2] {
            queue.add(Network::Loopback, ([id; 20], allowed.clone()));
        }
        assert_eq!(std::iter::from_fn(|| queue.pop()).count(), 4);
    }
}
