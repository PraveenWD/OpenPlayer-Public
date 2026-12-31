//! Tracker discovery with IPv4 and IPv6 peer endpoints. UDP is disabled on the proxy route, including DNS.
use super::{Network, bad, bencode};
use bytes::Bytes;
use futures_util::{Stream, StreamExt, stream};
use http_body_util::Empty;
use hyper::{Request, Uri};
use std::time::Duration;
use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4},
};
use tokio::time::{Instant, timeout};

use tokio::net::{UdpSocket, lookup_host};
const BODY_LIMIT: usize = 128 * 1024;
const WANT: u32 = 40;

pub(super) const MAX_TRACKERS: usize = 40;

// Limit the number of outstanding announcements. A silent first tracker
// must not consume the entire startup budget, especially on UDP-blocked Wi-Fi.
// Exclude UDP *before* any lookup on the protected route.
pub(super) fn batches(
    tracks: &[Tracker],
    net: Network,
    hash: [u8; 20],
    total: u64,
    id: [u8; 20],
    port: u16,
) -> impl Stream<Item = Vec<SocketAddr>> + '_ {
    stream::iter(
        tracks
            .iter()
            .filter(move |t| t.tcp() || !matches!(net, Network::Protected(_)))
            .take(MAX_TRACKERS)
            .enumerate(),
    )
    .map(move |(i, t)| async move {
        // Give a responsive primary tracker a head start.
        if (1..4).contains(&i) {
            tokio::time::sleep(Duration::from_millis(i as u64 * 140)).await;
        }
        let start = Instant::now();
        let outcome = timeout(
            Duration::from_secs(4),
            t.discover(net, &hash, total, &id, port),
        )
        .await;
        // BEP 15 permits a retransmission after 15 seconds. Keep the
        // initial scan moving so lost datagrams cannot delay later tiers.
        let retry = (!t.tcp() && outcome.is_err()).then_some(start + Duration::from_secs(15));
        let received = outcome.ok().and_then(Result::ok).unwrap_or_default();
        stream::iter([received])
            .chain(stream::iter(retry).then(move |when| async move {
                tokio::time::sleep_until(when).await;
                timeout(
                    Duration::from_secs(4),
                    t.discover(net, &hash, total, &id, port),
                )
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default()
            }))
            .boxed()
    })
    .buffer_unordered(6)
    .flatten_unordered(None)
}
#[derive(PartialEq)]
pub(super) struct Tracker(pub(super) Uri);
impl Tracker {
    pub fn parse(raw: &[u8]) -> Option<Self> {
        if raw.len() > super::MAX_LINK
            || raw
                .iter()
                .any(|b| !b.is_ascii_graphic() || matches!(b, b'#' | b'\\'))
        {
            return None;
        }
        let url = std::str::from_utf8(raw).ok()?.parse::<Uri>().ok()?;
        let host = url.host()?;
        let udp_v6 = url.scheme_str() == Some("udp")
            && host
                .strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .is_some_and(|s| s.parse::<Ipv6Addr>().is_ok());
        if host.len() > 253
            || !udp_v6 && !host.contains('.')
            || [
                ".local",
                ".localhost",
                ".home",
                ".internal",
                ".arpa",
                ".onion",
            ]
            .iter()
            .any(|s| host.to_ascii_lowercase().ends_with(s))
            || !udp_v6
                && host.split('.').any(|s| {
                    s.is_empty()
                        || s.len() > 63
                        || !s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                })
            || url.authority()?.as_str().contains('@')
            || url.authority()?.as_str().contains(':') && url.port_u16().is_none()
            || url.port_u16() == Some(0)
        {
            return None;
        }
        match url.scheme_str()? {
            "https" | "http" => {}
            "udp" if url.port_u16().is_some() => {}
            _ => return None,
        }
        Some(Self(url))
    }
    pub fn tcp(&self) -> bool {
        self.0.scheme_str() != Some("udp")
    }
    pub async fn discover(
        &self,
        net: Network,
        hash: &[u8; 20],
        total: u64,
        id: &[u8; 20],
        port: u16,
    ) -> io::Result<Vec<SocketAddr>> {
        let uri = &self.0;
        if !self.tcp() {
            if matches!(net, Network::Protected(_)) {
                return Err(bad());
            }
            let (main, other) = resolve(uri, net).await?;
            let path = uri.path_and_query().map_or("", |s| s.as_str());
            let first = udp(net, main, hash, total, id, port, path);
            let Some(other) = other else {
                return first.await;
            };
            let alternative = async {
                tokio::time::sleep(Duration::from_millis(850)).await;
                udp(net, other, hash, total, id, port, path).await
            };
            // A dual-stack tracker can be reachable in only one family.
            // The first useful list wins. An empty list is not a failure.
            tokio::pin!(first, alternative);
            return tokio::select! {
                a=&mut first => if a.as_ref().is_ok_and(|v|!v.is_empty()){a}else{alternative.await.or(a)},
                b=&mut alternative => if b.as_ref().is_ok_and(|v|!v.is_empty()){b}else{first.await.or(b)},
            };
        }
        let mut path = uri.path_and_query().map_or("/", |v| v.as_str()).to_string();
        if path.is_empty() {
            path.push('/')
        }
        path.push(if uri.query().is_none() { '?' } else { '&' });
        path.push_str(&format!("info_hash={}&peer_id={}&port={port}&uploaded=0&downloaded=0&left={}&compact=1&numwant={WANT}&event=started",
            escape(hash),escape(id),total));
        let req = Request::get(path)
            .header("Host", uri.authority().ok_or_else(bad)?.as_str())
            .header("Connection", "close")
            .body(Empty::<Bytes>::new())
            .map_err(|_| bad())?;
        let mut client = super::http::Client::default();
        let reply = client.get(uri, req, net).await?;
        if reply.status() != hyper::StatusCode::OK {
            return Err(bad());
        }
        let raw = super::http::collect(reply.into_body(), BODY_LIMIT).await?;
        let reply = bencode::parse(&raw).ok_or_else(bad)?;
        if reply.get(b"failure reason").is_some() {
            return Err(bad());
        }
        endpoints(net, &reply)
    }
}

fn endpoints(net: Network, reply: &bencode::Value<'_>) -> io::Result<Vec<SocketAddr>> {
    let peers = reply.get(b"peers");
    let v6 = reply.get(b"peers6").and_then(|v| v.bytes());
    let mut result = Vec::new();
    if let Some(raw) = peers.and_then(|v| v.bytes()) {
        result = compact(net, raw)?;
    } else if let Some(list) = peers.and_then(|v| v.list()) {
        for p in list.iter().take(256) {
            if let Some(host) = p
                .get(b"ip")
                .and_then(|s| s.bytes())
                .and_then(|s| std::str::from_utf8(s).ok())
                .and_then(|v| v.parse::<IpAddr>().ok())
                && let Some(port) = p
                    .get(b"port")
                    .and_then(|s| s.uint())
                    .and_then(|n| u16::try_from(n).ok())
            {
                let addr = SocketAddr::new(host, port);
                if net.permits_peer(addr) && !result.contains(&addr) {
                    result.push(addr)
                }
            }
        }
    } else if v6.is_none() {
        return Err(bad());
    }
    if let Some(raw) = v6 {
        // BEP 7. Alternate address families so a long IPv4 list cannot
        // starve reachable IPv6 seeds. Never discard a usable IPv4 reply.
        let (entries, remainder) = raw.as_chunks::<18>();
        if !remainder.is_empty() && result.is_empty() {
            return Err(bad());
        }
        if remainder.is_empty() {
            let mut at = 1;
            for entry in entries.iter().take(128) {
                let (ip, port) = entry.split_at(16);
                let host = Ipv6Addr::from(<[u8; 16]>::try_from(ip).map_err(|_| bad())?);
                let addr = SocketAddr::new(host.into(), u16::from_be_bytes([port[0], port[1]]));
                if net.permits_peer(addr) && !result.contains(&addr) {
                    result.insert(at.min(result.len()), addr);
                    at += 2;
                }
            }
        }
    }
    Ok(result)
}

async fn resolve(uri: &Uri, net: Network) -> io::Result<(SocketAddr, Option<SocketAddr>)> {
    if matches!(net, Network::Protected(_)) {
        return Err(bad());
    }
    let host = uri.host().ok_or_else(bad)?;
    let host = host
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host);
    let port = uri.port_u16().ok_or_else(bad)?;
    if let Ok(ip) = host.parse::<IpAddr>() {
        let addr = SocketAddr::new(ip, port);
        return net
            .permits_peer(addr)
            .then_some((addr, None))
            .ok_or_else(bad);
    }
    if !matches!(net, Network::TorrentOnce)
        || host
            .rsplit('.')
            .next()
            .is_none_or(|s| !s.bytes().any(|c| c.is_ascii_alphabetic()))
    {
        return Err(bad());
    }
    choose_addresses(net, lookup_host((host, port)).await?)
}
fn choose_addresses(
    net: Network,
    addresses: impl Iterator<Item = SocketAddr>,
) -> io::Result<(SocketAddr, Option<SocketAddr>)> {
    let mut allowed = addresses.filter(|&a| net.permits_peer(a)).take(16);
    let first = allowed.next().ok_or_else(bad)?;
    let second = allowed
        .filter(|a| *a != first)
        .min_by_key(|a| a.is_ipv4() == first.is_ipv4());
    Ok((first, second))
}

fn escape(input: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(input.len() * 3);
    for &v in input {
        let _ = write!(&mut out, "%{v:02X}");
    }
    out
}
fn compact(net: Network, input: &[u8]) -> io::Result<Vec<SocketAddr>> {
    if !input.len().is_multiple_of(6) {
        return Err(bad());
    }
    let mut out = Vec::new();
    for b in input.as_chunks::<6>().0.iter().take(256) {
        let addr = SocketAddrV4::new(
            Ipv4Addr::new(b[0], b[1], b[2], b[3]),
            u16::from_be_bytes([b[4], b[5]]),
        );
        let addr = SocketAddr::V4(addr);
        if net.permits_peer(addr) && !out.contains(&addr) {
            out.push(addr)
        }
    }
    Ok(out)
}

async fn udp(
    net: Network,
    addr: SocketAddr,
    hash: &[u8; 20],
    total: u64,
    id: &[u8; 20],
    port: u16,
    path: &str,
) -> io::Result<Vec<SocketAddr>> {
    if matches!(net, Network::Protected(_)) || !net.permits_peer(addr) {
        return Err(bad());
    }
    let bind: IpAddr = match (addr.is_ipv4(), matches!(net, Network::TorrentOnce)) {
        (true, true) => Ipv4Addr::UNSPECIFIED.into(),
        (true, false) => Ipv4Addr::LOCALHOST.into(),
        (false, true) => Ipv6Addr::UNSPECIFIED.into(),
        (false, false) => Ipv6Addr::LOCALHOST.into(),
    };
    let socket = UdpSocket::bind((bind, 0)).await?;
    socket.connect(addr).await?;
    let mut request = [0u8; 98];
    let mut reply = [0u8; 4096];
    request[..8].copy_from_slice(&0x0417_2710_1980_u64.to_be_bytes());
    getrandom::fill(&mut request[12..16]).map_err(|_| bad())?;
    socket.send(&request[..16]).await?;
    response(&socket, &mut reply, &request[12..16], 0, 16).await?;
    request[..8].copy_from_slice(&reply[8..16]);
    request[8..12].copy_from_slice(&1u32.to_be_bytes());
    getrandom::fill(&mut request[12..16]).map_err(|_| bad())?;
    request[16..36].copy_from_slice(hash);
    request[36..56].copy_from_slice(id);
    request[64..72].copy_from_slice(&total.to_be_bytes());
    request[80..84].copy_from_slice(&2u32.to_be_bytes());
    getrandom::fill(&mut request[88..92]).map_err(|_| bad())?;
    request[92..96].copy_from_slice(&WANT.to_be_bytes());
    request[96..].copy_from_slice(&port.to_be_bytes());
    if matches!(path, "" | "/" | "/announce") {
        socket.send(&request).await?;
    } else {
        // BEP 41 supplies the tracker's path and query in URLData options.
        // Do not truncate a route or create fragmented UDP announces.
        if path.len() > 1080 {
            return Err(bad());
        }
        let mut packet = request.to_vec();
        for part in path.as_bytes().chunks(255) {
            packet.extend([2, part.len() as u8]);
            packet.extend(part);
        }
        socket.send(&packet).await?;
    }
    let n = response(&socket, &mut reply, &request[12..16], 1, 20).await?;
    if addr.is_ipv4() {
        return compact(net, &reply[20..n]);
    }
    let payload = &reply[20..n];
    if !payload.len().is_multiple_of(18) {
        return Err(bad());
    }
    Ok(payload
        .as_chunks::<18>()
        .0
        .iter()
        .take(128)
        .filter_map(|peer| super::discovery::compact(peer))
        .filter(|&a| net.permits_peer(a))
        .collect())
}

// A UDP socket can still contain a late connection reply when an announce
// is outstanding. Ignore unrelated transactions within the original timeout.
async fn response(
    socket: &UdpSocket,
    reply: &mut [u8],
    tx: &[u8],
    action: u32,
    min: usize,
) -> io::Result<usize> {
    for _ in 0..4 {
        let n = socket.recv(reply).await?;
        if n < 8 || reply[4..8] != *tx {
            continue;
        }
        if reply[..4] == 3u32.to_be_bytes() {
            return Err(bad());
        }
        if n >= min && reply[..4] == action.to_be_bytes() {
            return Ok(n);
        }
    }
    Err(bad())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracker_fallback_prefers_distinct_address_families() {
        let v4 = "127.0.0.1:45".parse().unwrap();
        let v6 = "[::1]:45".parse().unwrap();
        let answers = [v4, v4, "127.0.0.2:45".parse().unwrap(), v6];
        assert_eq!(
            choose_addresses(Network::Loopback, answers.into_iter()).unwrap(),
            (v4, Some(v6))
        );
        assert!(choose_addresses(Network::TorrentOnce, answers.into_iter()).is_err());
    }
    #[tokio::test]
    async fn ipv6_udp_accepts_a_valid_reply_after_a_stale_transaction() {
        let tracker = UdpSocket::bind("[::1]:0").await.unwrap();
        let url = format!(
            "udp://{}/custom/announce?channel=2",
            tracker.local_addr().unwrap()
        );
        let t = Tracker::parse(url.as_bytes()).unwrap();
        let discover = t.discover(Network::Loopback, &[1; 20], 10, &[9; 20], 4567);
        let serve = async {
            let mut packet = [0u8; 256];
            let (n, from) = tracker.recv_from(&mut packet).await.unwrap();
            assert_eq!(n, 16);
            let mut connected = vec![0; 4];
            connected.extend(&packet[12..16]);
            connected.extend(7u64.to_be_bytes());
            tracker.send_to(&connected, from).await.unwrap();
            let (n, client) = tracker.recv_from(&mut packet).await.unwrap();
            assert_eq!(client, from);
            assert_eq!(packet[98], 2);
            assert_eq!(packet[99] as usize, n - 100);
            assert_eq!(&packet[100..n], b"/custom/announce?channel=2");
            tracker.send_to(&connected, from).await.unwrap();
            let mut answer = 1u32.to_be_bytes().to_vec();
            answer.extend(&packet[12..16]);
            answer.extend([0; 12]);
            answer.extend(Ipv6Addr::LOCALHOST.octets());
            answer.extend(4444u16.to_be_bytes());
            tracker.send_to(&answer, from).await.unwrap();
        };
        let (result, ()) = timeout(Duration::from_secs(3), async {
            tokio::join!(discover, serve)
        })
        .await
        .unwrap();
        assert_eq!(
            result.unwrap(),
            vec!["[::1]:4444".parse::<SocketAddr>().unwrap()]
        );
        assert!(
            t.discover(Network::Protected(0), &[1; 20], 10, &[9; 20], 4567)
                .await
                .is_err()
        );
    }
    #[test]
    fn compact_v6_keeps_eligible_peers_and_ignores_unusable_endpoints() {
        let mut raw = b"d5:peers12:".to_vec();
        raw.extend([127, 0, 0, 1, 0, 5, 127, 0, 0, 1, 0, 6]);
        raw.extend(b"6:peers672:");
        for (ip, port) in [
            (Ipv6Addr::LOCALHOST, 7u16),
            (Ipv6Addr::UNSPECIFIED, 8),
            (Ipv6Addr::LOCALHOST, 7),
            (Ipv6Addr::LOCALHOST, 0),
        ] {
            raw.extend(ip.octets());
            raw.extend(port.to_be_bytes());
        }
        raw.push(b'e');
        let decoded = bencode::parse(&raw).unwrap();
        let candidates = endpoints(Network::Loopback, &decoded).unwrap();
        assert_eq!(candidates.len(), 3);
        assert!(candidates[0].is_ipv4());
        assert_eq!(candidates[1], SocketAddr::from((Ipv6Addr::LOCALHOST, 7)));
        assert!(candidates[2].is_ipv4());
        assert!(
            endpoints(Network::Protected(0), &decoded)
                .unwrap()
                .is_empty()
        );
        assert!(
            endpoints(Network::TorrentOnce, &decoded)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn truncated_peers6_preserves_valid_ipv4_candidates() {
        let mut raw = b"d5:peers6:".to_vec();
        raw.extend([127, 0, 0, 1, 0, 8]);
        raw.extend(b"6:peers61:xe");
        let decoded = bencode::parse(&raw).unwrap();
        assert_eq!(endpoints(Network::Loopback, &decoded).unwrap().len(), 1);
        let bad = bencode::parse(b"d6:peers61:xe").unwrap();
        assert!(endpoints(Network::Loopback, &bad).is_err());
    }
    #[tokio::test]
    async fn ipv6_peer_completes_a_real_tcp_handshake_and_protected_mode_refuses_loopback() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let Ok(server) = tokio::net::TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await else {
            // Some minimal CI images disable IPv6 entirely.
            return;
        };
        let addr = server.local_addr().unwrap();
        let mut raw = b"d6:peers618:".to_vec();
        raw.extend(Ipv6Addr::LOCALHOST.octets());
        raw.extend(addr.port().to_be_bytes());
        raw.push(b'e');
        let decoded = bencode::parse(&raw).unwrap();
        let peer = endpoints(Network::Loopback, &decoded).unwrap()[0];
        let protected = super::super::peer::Connections::open(Network::Protected(0)).await;
        assert!(
            protected
                .handshake(peer, &[1; 20], &[2; 20], false)
                .await
                .is_err()
        );
        let direct = super::super::peer::Connections::open(Network::Loopback).await;
        let serve = async {
            let (mut wire, _) = server.accept().await.unwrap();
            let mut hello = [0; 68];
            wire.read_exact(&mut hello).await.unwrap();
            assert_eq!(&hello[28..48], &[1; 20]);
            hello[48..].fill(5);
            wire.write_all(&hello).await.unwrap();
        };
        let connect = async {
            direct
                .handshake(peer, &[1; 20], &[2; 20], false)
                .await
                .unwrap()
        };
        timeout(Duration::from_secs(4), async {
            tokio::join!(serve, connect)
        })
        .await
        .unwrap();
    }
}
