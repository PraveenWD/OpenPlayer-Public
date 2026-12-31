//! Tracker and peer-assisted magnets. Fetch BEP 9 metadata, then pass the exact
//! verified dictionary through the same file and piece limits as a local pick.
use super::{MAX_BYTES, Network, Torrent, bad, bencode, peer, tracker::Tracker};
use data_encoding::{BASE32_NOPAD, HEXLOWER};
use futures_util::{StreamExt, stream::FuturesUnordered};
use sha1::{Digest, Sha1};
use std::{collections::VecDeque, io, net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    time::{Instant, timeout, timeout_at},
};
use url::Url;
const BLOCK: usize = 16 * 1024;
const BLOCK_WAIT: Duration = Duration::from_secs(4);
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const MAX_ATTEMPTS: usize = 8;
const INVALID: &str = "Use a magnet link with a valid BitTorrent info hash.";

#[derive(Clone, Copy)]
struct Identity {
    v1: Option<[u8; 20]>,
    v2: Option<[u8; 32]>,
}
impl Identity {
    fn wire(self) -> [u8; 20] {
        self.v1
            .unwrap_or_else(|| self.v2.expect("parsed info hash")[..20].try_into().unwrap())
    }
    fn verify(self, bytes: &[u8]) -> bool {
        self.v1.is_none_or(|h| Sha1::digest(bytes).as_slice() == h)
            && self
                .v2
                .is_none_or(|h| sha2::Sha256::digest(bytes).as_slice() == h)
    }
}
struct Magnet {
    identity: Identity,
    tracks: Vec<Tracker>,
    sources: super::discovery::Sources,
    seeds: Vec<String>,
}
fn parse(link: &Url) -> Option<Magnet> {
    if link.scheme() != "magnet" || !link.path().is_empty() || link.host().is_some() {
        return None;
    }
    let mut hash = None;
    let mut v2 = None;
    let mut trackers = Vec::new();
    let mut sources = super::discovery::Sources::default();
    let mut seeds = Vec::new();
    for (key, value) in link.query_pairs().take(256) {
        // Some magnet exporters number otherwise repeated keys, e.g. xt.1.
        // Decode keys only. Never rewrite a percent-encoded tracker query.
        let key = key.strip_prefix("amp;").unwrap_or(&key);
        let key = key
            .rsplit_once('.')
            .filter(|(_, n)| !n.is_empty() && n.len() <= 3 && n.bytes().all(|c| c.is_ascii_digit()))
            .map_or(key, |(k, _)| k);
        if key.eq_ignore_ascii_case("x.pe")
            && sources.peers.len() < 16
            && let Ok(addr) = value.parse::<SocketAddr>()
            && !sources.peers.contains(&addr)
        {
            sources.peers.push(addr)
        }
        if key.eq_ignore_ascii_case("ws")
            && seeds.len() < 4
            && Tracker::parse(value.as_bytes()).is_some_and(|t| t.tcp())
        {
            seeds.push(value.to_string());
        }
        if key.eq_ignore_ascii_case("xt")
            && value
                .get(..9)
                .is_some_and(|s| s.eq_ignore_ascii_case("urn:btmh:"))
        {
            let code = &value[9..];
            if code.len() != 68 || !code.starts_with("1220") {
                return None;
            }
            let digest: [u8; 32] = HEXLOWER
                .decode(code[4..].to_ascii_lowercase().as_bytes())
                .ok()?
                .try_into()
                .ok()?;
            if v2.is_some_and(|old| old != digest) {
                return None;
            }
            v2 = Some(digest)
        }
        if key.eq_ignore_ascii_case("xt")
            && value
                .get(..9)
                .is_some_and(|s| s.eq_ignore_ascii_case("urn:btih:"))
        {
            let encoded = &value[9..];
            let bytes = match encoded.len() {
                40 => HEXLOWER.decode(encoded.to_ascii_lowercase().as_bytes()),
                32 => BASE32_NOPAD.decode(encoded.to_ascii_uppercase().as_bytes()),
                _ => return None,
            }
            .ok()?;
            let next: [u8; 20] = bytes.try_into().ok()?;
            if hash.is_some_and(|old| old != next) {
                return None;
            }
            hash = Some(next)
        }
        if key.eq_ignore_ascii_case("tr")
            && trackers.len() < super::tracker::MAX_TRACKERS
            && let Some(tracker) = Tracker::parse(value.as_bytes())
            && !trackers.contains(&tracker)
        {
            trackers.push(tracker)
        }
    }
    if hash.is_none() && v2.is_none() {
        return None;
    }
    Some(Magnet {
        identity: Identity { v1: hash, v2 },
        tracks: trackers,
        sources,
        seeds,
    })
}

async fn send(wire: &mut super::proxy::Wire, id: u8, payload: &[u8]) -> io::Result<()> {
    wire.write_u32((payload.len() + 2) as u32).await?;
    wire.write_all(&[20, id]).await?;
    wire.write_all(payload).await
}
async fn read(wire: &mut super::proxy::Wire, id: u8) -> io::Result<Vec<u8>> {
    for _ in 0..64 {
        let length = wire.read_u32().await? as usize;
        if length > 128 * 1024 {
            return Err(bad());
        }
        let mut msg = vec![0; length];
        wire.read_exact(&mut msg).await?;
        if msg.starts_with(&[20, id]) {
            return Ok(msg);
        }
    }
    Err(bad())
}

async fn metadata(
    addr: SocketAddr,
    identity: Identity,
    swarm: [u8; 20],
    id: &[u8; 20],
    peers: &peer::Connections,
) -> io::Result<Vec<u8>> {
    let (wire, hello) = timeout(CONNECT_WAIT, async {
        let (mut wire, _, _) = peers.handshake(addr, &swarm, id, true).await?;
        send(&mut wire, 0, b"d1:md11:ut_metadatai1eee").await?;
        let hello = read(&mut wire, 0).await?;
        Ok::<_, io::Error>((wire, hello))
    })
    .await
    .map_err(|_| bad())??;
    receive(wire, &hello[2..], identity, BLOCK_WAIT).await
}

async fn receive(
    mut wire: super::proxy::Wire,
    hello: &[u8],
    identity: Identity,
    wait: Duration,
) -> io::Result<Vec<u8>> {
    let handshake = bencode::parse(hello).ok_or_else(bad)?;
    let remote_id = handshake
        .get(b"m")
        .and_then(|m| m.get(b"ut_metadata"))
        .and_then(|n| n.uint())
        .filter(|n| (1..=255).contains(n))
        .ok_or_else(bad)? as u8;
    let size = handshake
        .get(b"metadata_size")
        .and_then(|n| n.uint())
        .filter(|n| (1..=MAX_BYTES as u64).contains(n))
        .ok_or_else(bad)? as usize;
    let mut result = vec![0; size];
    // Outgoing extension IDs belong to the remote peer. They send replies
    // to our advertised ID 1. Keep up to four requests in flight.
    let blocks = size.div_ceil(BLOCK);
    // A large dictionary may take several seconds even when making progress.
    // Later replies cannot keep a missing earlier block alive indefinitely.
    let limit = peer::request_limit(&handshake).unwrap_or(4).min(4);
    let mut pending: VecDeque<(usize, Instant)> = VecDeque::with_capacity(limit);
    let mut sent = 0;
    for _ in 0..blocks {
        while sent < blocks && pending.len() < limit {
            let expires = Instant::now() + wait;
            pending.push_back((sent, expires));
            timeout_at(
                pending[0].1,
                send(
                    &mut wire,
                    remote_id,
                    format!("d8:msg_typei0e5:piecei{sent}ee").as_bytes(),
                ),
            )
            .await
            .map_err(|_| bad())??;
            sent += 1;
        }
        let msg = timeout_at(pending[0].1, read(&mut wire, 1))
            .await
            .map_err(|_| bad())??;
        let (header, body) = bencode::prefix(&msg[2..]).ok_or_else(bad)?;
        let piece = header
            .get(b"piece")
            .and_then(|v| v.uint())
            .filter(|p| *p < sent as u64)
            .ok_or_else(bad)? as usize;
        let start = piece * BLOCK;
        if header.get(b"msg_type").and_then(|v| v.uint()) != Some(1)
            || header.get(b"total_size").and_then(|v| v.uint()) != Some(size as u64)
            || body.len() != (size - start).min(BLOCK)
        {
            return Err(bad());
        }
        let at = pending
            .iter()
            .position(|(id, _)| *id == piece)
            .ok_or_else(bad)?;
        pending.remove(at);
        result[start..start + body.len()].copy_from_slice(body)
    }
    if !identity.verify(&result) {
        return Err(bad());
    }
    Ok(result)
}

pub(super) async fn resolve(link: Url, net: Network) -> Result<Torrent, &'static str> {
    let Magnet {
        identity,
        tracks,
        sources,
        seeds,
    } = parse(&link).ok_or(INVALID)?;
    let primary = identity.wire();
    let alternative = identity
        .v2
        .map(|full| <[u8; 20]>::try_from(&full[..20]).unwrap())
        .filter(|&a| a != primary);
    if matches!(net, Network::Protected(_))
        && !tracks.iter().any(Tracker::tcp)
        && !sources.peers.iter().any(|&a| net.permits_peer(a))
    {
        return Err("This magnet needs direct peer discovery. Review direct access to continue.");
    }
    let mut id = [0; 20];
    getrandom::fill(&mut id).map_err(|_| INVALID)?;
    let port = 49152 + (u16::from_be_bytes([id[0], id[1]]) % 16384);
    // A tracker can decline the immediate second announce on the same
    // magnet. Some peers serve metadata but have no video pieces. Retain
    // the rest of this selection's contacts in RAM until the decoder opens.
    let mut first_peers = Vec::new();
    let verified = {
        let connections = peer::Connections::open(net).await;
        let mut candidates = super::discovery::Candidates::default();
        let batches = sources.batches(&tracks, net, (primary, alternative), 1, id, port);
        tokio::pin!(batches);
        let mut exhausted = false;
        let mut attempts = FuturesUnordered::new();
        // Discovery must keep advancing when a tracker lists silent peers.
        // Limit total handshakes and interleave independent tracker results.
        loop {
            while attempts.len() < MAX_ATTEMPTS {
                let Some((swarm, addr)) = candidates.pop() else {
                    break;
                };
                let connections = &connections;
                attempts.push(async move {
                    metadata(addr, identity, swarm, &id, connections)
                        .await
                        .map(|info| (info, addr, swarm))
                });
            }
            if exhausted && attempts.is_empty() {
                break None;
            }
            tokio::select! {
                biased;
                result = attempts.next(), if !attempts.is_empty() => {
                    if let Some(Ok(reply)) = result {break Some(reply)}
                }
                batch = batches.next(), if !exhausted => match batch {
                    Some(addrs) => {
                        for &a in &addrs.1 {
                            if first_peers.len() >= 64 { break; }
                            if net.permits_peer(a) && !first_peers.contains(&(addrs.0,a)) {
                                first_peers.push((addrs.0,a));
                            }
                        }
                        candidates.add(net,addrs);
                    }
                    None => exhausted = true,
                }
            }
        }
    };
    if let Some((info, addr, hash)) = verified {
        // Keep all verified tracker choices available on replay.
        let mut bytes = b"d13:announce-listll".to_vec();
        for t in &tracks {
            let uri = t.0.to_string();
            bytes.extend(format!("{}:{uri}", uri.len()).as_bytes());
        }
        bytes.extend(b"ee4:info");
        bytes.extend(info);
        if identity.v1.is_none() {
            bytes.extend(b"9:op-use-v2i1e")
        }
        if !seeds.is_empty() {
            bytes.extend(b"8:url-listl");
            for seed in &seeds {
                bytes.extend(format!("{}:{seed}", seed.len()).as_bytes())
            }
            bytes.push(b'e');
        }
        bytes.push(b'e');
        let mut torrent = Torrent::parse(&bytes)?;
        if torrent.hash != primary
            || (torrent.hash != hash && torrent.alternative != Some(hash))
            || identity.v2.is_some() && torrent.v2.is_none()
        {
            return Err(INVALID);
        }
        if torrent.sources.private {
            return Err("Use the original .torrent file for a private tracker.");
        }
        torrent.tracks = tracks;
        torrent.sources.peers = sources.peers;
        first_peers.retain(|p| {
            *p != (hash, addr) && (p.0 == torrent.hash || Some(p.0) == torrent.alternative)
        });
        first_peers.insert(0, (hash, addr));
        torrent.metadata_peers = Some((net, first_peers));
        return Ok(torrent);
    }
    Err("No peer supplied the video list. Try again or choose a .torrent file.")
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn mock_blocks(order: &[usize], stall: bool) -> io::Result<Vec<u8>> {
        let expected = vec![81; BLOCK * 5 + 77];
        let hash = Sha1::digest(&expected).into();
        let size = expected.len();
        let hello = format!("d1:md11:ut_metadatai7ee13:metadata_sizei{size}ee");
        let (rx, tx) = tokio::io::duplex(BLOCK * 2);
        let wait = if stall {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(3)
        };
        let load = receive(
            Box::new(rx),
            hello.as_bytes(),
            Identity {
                v1: Some(hash),
                v2: None,
            },
            wait,
        );
        let serve = async {
            let mut tx: super::super::proxy::Wire = Box::new(tx);
            let mut sent = 0;
            for (i, &index) in order.iter().enumerate() {
                while sent < 6 && sent < i + 4 {
                    let request = read(&mut tx, 7).await.unwrap();
                    assert_eq!(
                        &request[2..],
                        format!("d8:msg_typei0e5:piecei{sent}ee").as_bytes()
                    );
                    sent += 1;
                }
                let mut reply =
                    format!("d8:msg_typei1e5:piecei{index}e10:total_sizei{size}ee").into_bytes();
                reply.extend_from_slice(&expected[BLOCK * index..size.min(BLOCK * (index + 1))]);
                send(&mut tx, 1, &reply).await.unwrap();
            }
            if stall {
                std::future::pending::<()>().await
            }
        };
        tokio::select! {
            result=load=>result,
            _=async{serve.await;std::future::pending::<()>().await}=>unreachable!()
        }
    }

    #[tokio::test]
    async fn accepts_out_of_order_verified_blocks_but_rejects_repeats() {
        assert_eq!(
            mock_blocks(&[3, 2, 4, 1, 0, 5], false).await.unwrap(),
            vec![81; 5 * BLOCK + 77]
        );
        assert!(mock_blocks(&[2, 2], false).await.is_err());
    }

    #[tokio::test]
    async fn a_missing_block_expires_while_the_connection_is_still_open() {
        let outcome = timeout(Duration::from_secs(3), mock_blocks(&[1, 2, 3, 4, 5], true))
            .await
            .unwrap();
        assert!(outcome.is_err());
    }

    #[test]
    fn trackerless_v2_and_hybrid_links_bind_all_declared_hashes() {
        let info = b"d4:name5:moviee";
        let v1 = HEXLOWER.encode(&Sha1::digest(info));
        let v2 = HEXLOWER.encode(&sha2::Sha256::digest(info));
        let head = format!("magnet:?xt=urn:btmh:1220{v2}&x.pe=127.0.0.1%3A6881");
        for link in [head.clone(), format!("{head}&xt=urn:btih:{v1}")] {
            let m = parse(&Url::parse(&link).unwrap()).unwrap();
            assert!(m.identity.verify(info));
            assert!(!m.identity.verify(b"d4:name5:othere"));
            assert!(m.tracks.is_empty());
            assert_eq!(m.sources.peers.len(), 1);
        }
        let numbered = Url::parse(&format!(
            "magnet:?xt.1=urn:btih:{v1}&amp;xt.2=urn:btmh:1220{v2}&amp;tr.1=https%3A%2F%2Ftracker.example%2Fa&x.pe.2=127.0.0.1%3A6881"
        )).unwrap();
        let parsed = parse(&numbered).unwrap();
        assert!(parsed.identity.verify(info));
        assert!(parsed.identity.v1.is_some() && parsed.identity.v2.is_some());
        assert_eq!(parsed.tracks.len(), 1);
        assert_eq!(parsed.sources.peers.len(), 1);
        let different = HEXLOWER.encode(&[7; 32]);
        assert!(
            parse(&Url::parse(&format!("{head}&xt=urn:btmh:1220{different}")).unwrap()).is_none()
        );
        let link = Url::parse(&format!(
            "magnet:?xt=urn:btih:{v1}&xt=urn:btmh:1220{different}"
        ))
        .unwrap();
        assert!(!parse(&link).unwrap().identity.verify(info));
    }

    #[test]
    fn supports_hex_and_base32_with_a_tracker() {
        for value in [HEXLOWER.encode(&[97; 20]), BASE32_NOPAD.encode(&[97; 20])] {
            let link=Url::parse(&format!("magnet:?dn=Test&xt=urn:btih:{value}&tr=https%3A%2F%2Ftracker.example%2Fa&tr=https://tracker.example/a")).unwrap();
            let parsed = parse(&link).unwrap();
            assert_eq!(parsed.identity.wire(), [97; 20]);
            assert_eq!(parsed.tracks.len(), 1)
        }
        for text in [
            "magnet:?xt=urn:btih:tiny&tr=https://example.org/",
            "magnet:?xt=urn:btih:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA1",
            "magnet:?tr=udp://example.org:80",
        ] {
            assert!(parse(&Url::parse(text).unwrap()).is_none());
        }
    }
}
