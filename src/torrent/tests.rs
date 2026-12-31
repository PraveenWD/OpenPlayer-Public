//! Fixtures bind only to loopback. No real tracker or swarm is contacted.
use super::*;
use sha1::{Digest, Sha1};
use std::{
    io::{Read, Write},
    net::{TcpListener, UdpSocket},
    sync::mpsc,
};
use tokio::time::timeout;

const SIZE: usize = 32768;
const PREFIX: usize = 77;
const SUFFIX: usize = 1370;
fn fixture(tracker: &str, bytes: &[u8]) -> Vec<u8> {
    let len = bytes.len() - PREFIX - SUFFIX;
    let hashes = bytes
        .chunks(SIZE)
        .flat_map(|v| <[u8; 20]>::from(Sha1::digest(v)))
        .collect::<Vec<_>>();
    let mut data=format!("d8:announce{}:{}4:infod5:filesld6:lengthi{PREFIX}e4:pathl6:in.txteed6:lengthi{len}e4:pathl7:private14:Rain.S1E02.mkveed6:lengthi{SUFFIX}e4:pathl7:end.txteee4:name5:batch12:piece lengthi{SIZE}e6:pieces{}:",tracker.len(),tracker,hashes.len()).into_bytes();
    data.extend(hashes);
    data.extend(b"ee");
    data
}
#[test]
fn a_legacy_v1_filename_does_not_hide_a_playable_video() {
    let mut raw = fixture("https://example.org/announce", &[1; 4000]);
    let original = Torrent::parse(&raw).unwrap();
    let at = raw.windows(4).position(|s| s == b"Rain").unwrap();
    raw[at + 1] = 0xe9;
    let parsed = Torrent::parse(&raw).unwrap();
    assert_ne!(original.hash, parsed.hash);
    assert_eq!(parsed.movies.len(), 1);
    assert_eq!(parsed.movies[0].offset, PREFIX as u64);
    assert!(parsed.verify(0, &[1; 4000]));
    raw[at + 2] = b'/';
    assert!(Torrent::parse(&raw).is_err());
}

#[test]
fn metadata_is_bounded_and_only_reveals_the_movie() {
    let data = fixture("https://example.org/track?key=private", &[1; 4000]);
    let meta = Torrent::parse(&data).unwrap();
    assert_eq!(meta.title(1), Some("Rain · S1 E2"));
    assert_eq!(meta.title(2), None);
    assert!(!meta.view().to_string().contains("private"));
    assert_eq!(meta.movies[0].offset, 77);
    assert!(Torrent::parse(&vec![0; MAX_BYTES + 1]).is_err());
    let mut truncated = data.clone();
    truncated.pop();
    assert!(Torrent::parse(&truncated).is_err());
    let mut malformed = data;
    let start = malformed.windows(7).rposition(|s| s == b"private").unwrap();
    malformed[start..start + 7].copy_from_slice(b"../name");
    assert!(Torrent::parse(&malformed).is_err());
    for uri in [
        "http://127.0.0.1:0/a",
        "file:///video",
        "https://user@site.example/t",
        "udp://tracker.example",
        "http://a.example/#ref",
    ] {
        assert!(tracker::Tracker::parse(uri.as_bytes()).is_none())
    }
    for ip in [
        "127.0.0.1",
        "0.1.2.3",
        "192.168.25.1",
        "10.0.5.8",
        "172.16.1.2",
        "169.254.169.254",
        "100.124.0.1",
        "198.18.1.1",
        "203.0.113.2",
        "255.255.255.255",
    ] {
        assert!(!Network::Protected(0).permits(SocketAddrV4::new(ip.parse().unwrap(), 8000)));
    }
}
// Explicitly selected local file only. This probe neither opens a socket nor
// prints the title, path, tracker list, info hash or any of the file contents.
#[test]
#[ignore = "set OPEN_PLAYER_TEST_TORRENT to a local torrent"]
fn inspect_local_torrent_without_network() {
    let path = std::env::var_os("OPEN_PLAYER_TEST_TORRENT").expect("Select a local test file");
    let mut raw = Vec::new();
    std::fs::File::open(path)
        .expect("Cannot open test file")
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .unwrap();
    let source = Torrent::parse(&raw).expect("Unsupported test file");
    let mut db = crate::Catalog::open(std::path::Path::new(":memory:")).unwrap();
    let slot = source.movies[0].id;
    let id = db.remember_stream(&source, slot, wrap_fixture).unwrap();
    let (mut restored, recorded) = db
        .saved_stream(id, wrap_fixture)
        .expect("Reopen saved selection");
    assert!(
        slot == recorded
            && source.hash == restored.hash
            && source.tracks.len() == restored.tracks.len()
            && source.alternative == restored.alternative
            && source.count() == restored.count()
    );
    assert!(restored.review_slot(slot));
    assert_eq!(restored.view()["once"], false);
    println!(
        "Offline selection and history OK. Videos={} bytes={} pieces={} piece_size={} trackers={} HTTP(S)={} web_seeds={} v2={} dual={} requests=0",
        source.movies.len(),
        source.movies[0].bytes,
        source.count(),
        source.size,
        source.tracks.len(),
        source.tracks.iter().filter(|v| v.tcp()).count(),
        source.seeds.bases.len(),
        source.v2.is_some(),
        source.alternative.is_some()
    );
}

fn data() -> Vec<u8> {
    (0..SIZE * 6 + 3100).map(|v| (v % 251) as u8).collect()
}

fn mock(bytes: Vec<u8>, corrupt: bool) -> (Reader, thread::JoinHandle<()>) {
    mock_with_fallback(bytes, corrupt, None)
}
fn mock_with_fallback(
    bytes: Vec<u8>,
    corrupt: bool,
    blocked: Option<std::net::SocketAddr>,
) -> (Reader, thread::JoinHandle<()>) {
    mock_with_delay(bytes, corrupt, blocked, Duration::ZERO)
}
fn mock_with_delay(
    bytes: Vec<u8>,
    corrupt: bool,
    blocked: Option<std::net::SocketAddr>,
    delay: Duration,
) -> (Reader, thread::JoinHandle<()>) {
    mock_connection(bytes, corrupt, blocked, delay, FixtureSource::File)
}

#[derive(Clone, Copy, PartialEq)]
enum FixtureSource {
    File,
    FileWithOutage,
    MagnetWithOutage,
    MagnetOpeningDrop,
    FileOpeningDrop,
}

fn mock_connection(
    bytes: Vec<u8>,
    corrupt: bool,
    blocked: Option<std::net::SocketAddr>,
    delay: Duration,
    source: FixtureSource,
) -> (Reader, thread::JoinHandle<()>) {
    let opening_drop = matches!(
        source,
        FixtureSource::MagnetOpeningDrop | FixtureSource::FileOpeningDrop
    );
    let interrupt = source != FixtureSource::File && !opening_drop;
    let from_magnet = matches!(
        source,
        FixtureSource::MagnetWithOutage | FixtureSource::MagnetOpeningDrop
    );
    let tracker = TcpListener::bind("127.0.0.1:0").unwrap();
    let peer = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut metainfo = fixture(
        &format!("http://{}/announce", tracker.local_addr().unwrap()),
        &bytes,
    );
    if let Some(stalled) = blocked {
        let mut multi = b"d13:announce-listl".to_vec();
        let start = metainfo.windows(6).position(|s| s == b"4:info").unwrap();
        let url = format!("http://{}/announce", tracker.local_addr().unwrap());
        for i in 0..9 {
            let t = if i == 8 {
                url.clone()
            } else {
                format!("http://{stalled}/tier{i}")
            };
            multi.extend(format!("l{}:{t}e", t.len()).as_bytes());
        }
        multi.push(b'e');
        multi.extend(&metainfo[start..]);
        metainfo = multi;
    }
    let meta = Torrent::parse(&metainfo).unwrap();
    assert_eq!(meta.tracks.len(), if blocked.is_some() { 9 } else { 1 });
    let hash = meta.hash;
    let magnet = from_magnet.then(|| {
        format!(
            "magnet:?xt=urn:btih:{}&tr=http://{}/announce",
            data_encoding::HEXLOWER.encode(&hash),
            tracker.local_addr().unwrap()
        )
    });
    let server = thread::spawn(move || {
        let (mut wire, _) = tracker.accept().unwrap();
        wire.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut b = [0u8; 1];
            wire.read_exact(&mut b).unwrap();
            request.push(b[0]);
            assert!(request.len() < 8192);
        }
        assert!(request.starts_with(b"GET /announce?info_hash="));
        let mut body = b"d5:peers6:".to_vec();
        body.extend([127, 0, 0, 1]);
        body.extend(peer.local_addr().unwrap().port().to_be_bytes());
        body.push(b'e');
        write!(
            wire,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        wire.write_all(&body).unwrap();
        drop(wire);
        drop(tracker);
        if from_magnet {
            // The only announce is consumed during magnet inspection.
            let root = bencode::parse(&metainfo).unwrap();
            let bencode::Value::Dict(info, _) = root.get(b"info").unwrap() else {
                panic!()
            };
            serve_metadata(&peer, &hash, info);
        }
        let (wire, _) = peer.accept().unwrap();
        if opening_drop {
            // Drop the first block request after unchoking. No tracker is
            // left for a second announce.
            serve_fixture(wire, hash, &bytes, delay, false, Some(0));
            peer.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                if let Ok((wire, _)) = peer.accept() {
                    wire.set_nonblocking(false).unwrap();
                    serve_fixture(wire, hash, &bytes, delay, false, None);
                    return;
                }
                thread::sleep(Duration::from_millis(15));
            }
            return;
        }
        serve_fixture(
            wire,
            hash,
            &bytes,
            delay,
            corrupt,
            interrupt.then_some(SIZE),
        );
        if interrupt {
            // A tracker may rate-limit new announces. The original source is
            // offline for both immediate retries, then becomes available again.
            peer.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(8);
            let mut attempts = 0;
            while Instant::now() < deadline {
                if let Ok((wire, _)) = peer.accept() {
                    attempts += 1;
                    if attempts == 3 {
                        wire.set_nonblocking(false).unwrap();
                        serve_fixture(wire, hash, &bytes, delay, false, None);
                        return;
                    }
                }
                thread::sleep(Duration::from_millis(15));
            }
        }
    });
    let selected = match magnet {
        Some(url) => {
            let parsed = lookup(&url).expect("magnet metadata");
            assert_eq!(parsed.hash, hash);
            assert_eq!(parsed.title(1), Some("Rain · S1 E2"));
            parsed
        }
        None => meta,
    };
    (
        Reader::spawn(selected, 1, Network::Loopback).unwrap(),
        server,
    )
}

fn serve_metadata(peer: &TcpListener, hash: &[u8], info: &[u8]) {
    let (mut wire, _) = peer.accept().unwrap();
    wire.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut hello = [0; 68];
    wire.read_exact(&mut hello).unwrap();
    assert_ne!(hello[25] & 0x10, 0);
    assert_eq!(&hello[28..48], hash);
    hello[48..].fill(15);
    wire.write_all(&hello).unwrap();
    for id in [0, 7] {
        let mut size = [0; 4];
        wire.read_exact(&mut size).unwrap();
        let len = u32::from_be_bytes(size) as usize;
        assert!(len < 256);
        let mut msg = vec![0; len];
        wire.read_exact(&mut msg).unwrap();
        assert_eq!(msg[..2], [20, id]);
        let mut out = if id == 0 {
            format!("d1:md11:ut_metadatai7ee13:metadata_sizei{}ee", info.len()).into_bytes()
        } else {
            assert_eq!(&msg[2..], b"d8:msg_typei0e5:piecei0ee");
            format!("d8:msg_typei1e5:piecei0e10:total_sizei{}ee", info.len()).into_bytes()
        };
        if id == 7 {
            out.extend_from_slice(info)
        }
        wire.write_all(&((out.len() + 2) as u32).to_be_bytes())
            .unwrap();
        wire.write_all(&[20, if id == 0 { 0 } else { 1 }]).unwrap();
        wire.write_all(&out).unwrap()
    }
}

fn serve_fixture(
    mut wire: std::net::TcpStream,
    hash: [u8; 20],
    bytes: &[u8],
    delay: Duration,
    corrupt: bool,
    drop_at: Option<usize>,
) {
    wire.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    let mut hello = [0u8; 68];
    wire.read_exact(&mut hello).unwrap();
    assert_eq!(hello[28..48], hash);
    hello[25] = 0; // Legacy wire does not negotiate BEP 10 or Fast.
    hello[27] = 0;
    hello[48..].fill(33);
    wire.write_all(&hello).unwrap();
    let mut interest = [0; 5];
    wire.read_exact(&mut interest).unwrap();
    assert_eq!(interest, [0, 0, 0, 1, 2]);
    thread::sleep(delay);
    wire.write_all(&[0, 0, 0, 2, 5, 254, 0, 0, 0, 1, 1])
        .unwrap();
    let mut msg = [0; 17];
    while wire.read_exact(&mut msg).is_ok() {
        if msg[..5] == [0, 0, 0, 13, 8] {
            // The last block may already be on the way after a seek.
            continue;
        }
        assert_eq!(msg[..5], [0, 0, 0, 13, 6]);
        let number = |i| u32::from_be_bytes(msg[i..i + 4].try_into().unwrap()) as usize;
        let start = number(5) * SIZE + number(9);
        if drop_at.is_some_and(|limit| start >= limit) {
            return;
        }
        let len = number(13);
        assert!((1..=16 * 1024).contains(&len));
        let mut response = ((len + 9) as u32).to_be_bytes().to_vec();
        response.push(7);
        response.extend(&msg[5..13]);
        response.extend(&bytes[start..start + len]);
        if corrupt {
            response[13] ^= 1;
        }
        if wire.write_all(&response).is_err() {
            break;
        }
    }
}

#[test]
fn verified_peer_survives_an_outage_without_another_announce() {
    check_peer_outage(FixtureSource::FileWithOutage);
}

#[test]
fn magnet_survives_an_outage_without_another_announce() {
    check_peer_outage(FixtureSource::MagnetWithOutage);
}

#[test]
fn magnet_recovers_before_first_block() {
    check_peer_outage(FixtureSource::MagnetOpeningDrop);
}

#[test]
fn torrent_file_recovers_before_first_block() {
    check_peer_outage(FixtureSource::FileOpeningDrop);
}

fn check_peer_outage(source: FixtureSource) {
    let bytes = data();
    let (reader, server) = mock_connection(bytes.clone(), false, None, Duration::ZERO, source);
    let movie = reader.clone();
    let (tx, rx) = mpsc::channel();
    let reading = thread::spawn(move || {
        let mut out = vec![0; movie.size() as usize];
        let mut read = 0;
        while read < out.len() {
            let Ok(n) = movie.read_at(read as u64, &mut out[read..]) else {
                break;
            };
            if n == 0 {
                break;
            }
            read += n;
        }
        let _ = tx.send((read, out == bytes[PREFIX..bytes.len() - SUFFIX]));
    });
    let result = rx.recv_timeout(Duration::from_secs(10));
    let failed = reader.read_failed();
    reader.0.stop();
    reading.join().unwrap();
    server.join().unwrap();
    assert!(!failed, "reconnection was marked as a failed read");
    assert_eq!(
        result.expect("verified peer was lost after fast retries"),
        (reader.size() as usize, true)
    );
}
#[test]
fn verified_playback_seeks_both_ways_and_does_not_expose_adjacent_files() {
    let bytes = data();
    let (reader, server) = mock(bytes.clone(), false);
    let selected = &bytes[PREFIX..bytes.len() - SUFFIX];
    assert_eq!(reader.size(), selected.len() as u64);
    for offset in [
        0,
        SIZE * 4 + 5,
        selected.len() - 18,
        211,
        SIZE - 120,
        SIZE * 3 - 7,
        selected.len(),
    ] {
        let mut target = [255; 16000];
        let n = reader.read_at(offset as u64, &mut target).unwrap();
        if offset != selected.len() {
            assert!(n > 0)
        }
        assert_eq!(&target[..n], &selected[offset..offset + n]);
        assert!(target[n..].iter().all(|v| *v == 255));
        if offset == selected.len() - 18 {
            assert_eq!(n, 18)
        }
    }
    reader.0.stop();
    assert!(reader.read_at(0, &mut [0]).is_err());
    server.join().unwrap();
}
#[test]
fn ninth_tracker_serves_verified_video_while_earlier_trackers_are_silent() {
    let stalled = TcpListener::bind("127.0.0.1:0").unwrap();
    let bytes = data();
    let start = Instant::now();
    let (reader, server) =
        mock_with_fallback(bytes.clone(), false, Some(stalled.local_addr().unwrap()));
    let mut target = [0; 1024];
    assert_eq!(reader.read_at(0, &mut target).unwrap(), target.len());
    assert_eq!(&target[..], &bytes[PREFIX..PREFIX + target.len()]);
    assert!(start.elapsed() < Duration::from_secs(16));
    reader.0.stop();
    server.join().unwrap();
}

#[tokio::test]
async fn blocked_seek_uses_a_ready_ninth_peer_without_waiting_for_silent_dials() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    let mut meta = session::sample(20);
    meta.tracks.clear();
    let warm = vec![7; meta.size];
    let video = vec![35; meta.size];
    meta.pieces[0] = Sha1::digest(&warm).into();
    meta.pieces[12] = Sha1::digest(&video).into();
    let mut listeners = vec![];
    for _ in 0..=MAX_PEERS {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        meta.sources.peers.push(listener.local_addr().unwrap());
        listeners.push(listener);
    }
    let reader = Reader::prepare(meta, 1).unwrap();
    // A warm decoder has the current piece and the usual peer budget.
    reader.0.complete(0, Some(warm));
    assert_eq!(reader.read_at(0, &mut [0]).unwrap(), 1);
    let worker = reader.0.clone().run(Network::Loopback, false);
    let fixture = async {
        let mut blocked = vec![];
        for listener in &listeners[..MAX_PEERS] {
            let (mut socket, _) = timeout(Duration::from_secs(2), listener.accept())
                .await
                .unwrap()
                .unwrap();
            let mut hello = [0; 68];
            socket.read_exact(&mut hello).await.unwrap();
            blocked.push(socket);
        }
        let spare = &listeners[MAX_PEERS];
        assert!(
            timeout(Duration::from_millis(30), spare.accept())
                .await
                .is_err()
        );
        let seek = async {
            let next = reader.clone();
            let target = 12 * video.len() as u64;
            let start = Instant::now();
            reader.seek_hint(target);
            let read = tokio::task::spawn_blocking(move || {
                let mut bytes = vec![0; next.0.meta.size];
                let n = next.read_at(target, &mut bytes)?;
                bytes.truncate(n);
                Ok::<_, io::Error>(bytes)
            });
            let (mut socket, _) = spare.accept().await?;
            let mut hello = [0; 68];
            socket.read_exact(&mut hello).await?;
            if hello[28..48] != reader.0.meta.hash {
                return Err(bad());
            }
            hello[25] = 0;
            hello[27] = 0;
            hello[48..].fill(37);
            socket.write_all(&hello).await?;
            let mut interested = [0; 5];
            socket.read_exact(&mut interested).await?;
            socket.write_all(&[0, 0, 0, 1, 1]).await?;
            let mut request = [0; 17];
            socket.read_exact(&mut request).await?;
            if interested != [0, 0, 0, 1, 2] || request[..9] != [0, 0, 0, 13, 6, 0, 0, 0, 12] {
                return Err(bad());
            }
            let mut response = ((video.len() + 9) as u32).to_be_bytes().to_vec();
            response.push(7);
            response.extend(&request[5..13]);
            response.extend(&video);
            socket.write_all(&response).await?;
            let bytes = read.await.map_err(|_| bad())??;
            Ok((bytes, start.elapsed()))
        };
        let outcome = timeout(Duration::from_secs(1), seek).await;
        reader.0.stop();
        let (bytes, elapsed) = outcome
            .expect("the pending candidate remained blocked")
            .unwrap();
        assert_eq!(bytes, video);
        println!("Loopback seek to verified 16 KiB with eight silent dials in {elapsed:?}");
    };
    tokio::join!(worker, fixture);
}
#[test]
fn a_verified_peer_may_offer_its_first_slot_after_the_handshake_deadline() {
    // Simulate a seed that has accepted the handshake but only rotates
    // upload slots after the original five-second total timeout.
    let bytes = data();
    let (reader, server) = mock_with_delay(bytes.clone(), false, None, Duration::from_millis(5350));
    let mut first = [0; 2048];
    assert_eq!(reader.read_at(0, &mut first).unwrap(), first.len());
    assert_eq!(first, bytes[PREFIX..PREFIX + first.len()]);
    reader.0.stop();
    server.join().unwrap();
}

#[test]
fn errors_report_the_furthest_verified_stage_without_identifying_the_source() {
    let raw = fixture("https://example.org/announce", &data());
    let reader = Reader(Arc::new(local_session(Torrent::parse(&raw).unwrap())));
    for (stage, prefix) in [
        (PeerStage::Discovery, "No peers"),
        (PeerStage::Candidates, "Peers found"),
        (PeerStage::Handshake, "Peers connected"),
        (PeerStage::Ready, "Peers didn't send"),
    ] {
        reader.0.reached(stage);
        reader.0.reached(PeerStage::Discovery);
        assert!(reader.failure_message().starts_with(prefix));
        assert!(!reader.failure_message().contains("example.org"));
    }
}

#[test]
fn invalid_piece_cannot_reach_the_demuxer() {
    let (reader, server) = mock(data(), true);
    let mut buffer = [123; 80];
    assert!(reader.read_at(0, &mut buffer).is_err());
    assert_eq!(buffer, [123; 80]);
    assert!(reader.failure_message().contains("failed verification"));
    reader.0.stop();
    server.join().unwrap();
}
#[test]
fn stop_unblocks_a_pending_network_read() {
    let tracker = TcpListener::bind("127.0.0.1:0").unwrap();
    let meta = Torrent::parse(&fixture(
        &format!("http://{}/", tracker.local_addr().unwrap()),
        &data(),
    ))
    .unwrap();
    let reader = Reader::spawn(meta, 1, Network::Loopback).unwrap();
    let other = reader.clone();
    let (send, receive) = mpsc::channel();
    thread::spawn(move || send.send(other.read_at(0, &mut [11; 32]).is_err()).unwrap());
    let _wire = tracker.accept().unwrap();
    reader.0.stop();
    assert!(receive.recv_timeout(Duration::from_millis(600)).unwrap());
}
#[test]
fn udp_trackers_cannot_bypass_the_required_tunnel() {
    let tracker = tracker::Tracker::parse(b"udp://tracker.example:443/announce").unwrap();
    let rt = Builder::new_current_thread().enable_all().build().unwrap();
    assert!(
        rt.block_on(tracker.discover(Network::Protected(0), &[0; 20], 1, &[0; 20], 443))
            .is_err()
    );
}
#[test]
fn udp_only_accepts_matching_transactions_and_compact_addresses() {
    let tracker = UdpSocket::bind("127.0.0.1:0").unwrap();
    tracker
        .set_read_timeout(Some(Duration::from_secs(4)))
        .unwrap();
    let meta = Torrent::parse(&fixture(
        &format!("udp://{}/announce", tracker.local_addr().unwrap()),
        &data(),
    ))
    .unwrap();
    let server = thread::spawn(move || {
        let mut buf = [0u8; 128];
        let (n, from) = tracker.recv_from(&mut buf).unwrap();
        assert_eq!(n, 16);
        let mut reply = vec![0; 4];
        reply.extend(&buf[12..16]);
        reply.extend(1234u64.to_be_bytes());
        tracker.send_to(&reply, from).unwrap();
        let (n, from) = tracker.recv_from(&mut buf).unwrap();
        assert_eq!(n, 98);
        assert_eq!(buf[..8], 1234u64.to_be_bytes());
        let mut reply = vec![0, 0, 0, 1];
        reply.extend(&buf[12..16]);
        reply.extend([0u8; 12]);
        reply.extend([127, 0, 0, 1, 16, 91, 192, 168, 1, 1, 0, 80]);
        tracker.send_to(&reply, from).unwrap();
    });
    let rt = Builder::new_current_thread().enable_all().build().unwrap();
    let peers = rt.block_on(async {
        timeout(
            Duration::from_secs(6),
            meta.tracks[0].discover(Network::Loopback, &meta.hash, meta.total, &[2; 20], 53000),
        )
        .await
        .unwrap()
        .unwrap()
    });
    assert_eq!(
        peers,
        vec!["127.0.0.1:4187".parse::<std::net::SocketAddr>().unwrap()]
    );
    server.join().unwrap();
}

fn request(socket: &mut std::net::TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut data = Vec::new();
    let mut block = [0; 2048];
    while !data.ends_with(b"\r\n\r\n") {
        let n = socket.read(&mut block).unwrap();
        assert!(n > 0 && data.len() < 8192);
        data.extend_from_slice(&block[..n]);
    }
    String::from_utf8(data).unwrap()
}

fn lookup(url: &str) -> Result<Torrent, &'static str> {
    let rt = Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        timeout(
            Duration::from_secs(7),
            links::inspect(url, Network::Loopback),
        )
        .await
        .unwrap()
    })
}

#[test]
fn seek_hints_move_the_window_and_disk_replays_evicted_chunks_without_a_source() {
    let tmp = tempfile::tempdir().unwrap();
    let size = 16384;
    for ram in [false, true] {
        for disk in [false, true] {
            let meta =
                session::sample(512).buffering(ram, false, disk.then(|| tmp.path().to_owned()));
            let reader = Reader::prepare(meta, 1).unwrap();
            let s = &reader.0;
            assert_eq!(s.slots, if ram { 128 } else { 1 });
            assert_eq!(s.claim(|_| true).unwrap(), Some(0));
            s.complete(0, Some(vec![31; size]));
            if !ram {
                assert_eq!(s.claim(|_| true).unwrap(), None);
            }
            let mut out = [0u8; 9];
            reader.read_at(4, &mut out).unwrap();
            assert_eq!(out, [31; 9]);
            reader.seek_hint((size * 380 + 15) as u64);
            assert_eq!(s.claim(|_| true).unwrap(), Some(380));
            s.complete(380, Some(vec![42; size]));
            reader.read_at((size * 380 + 10) as u64, &mut out).unwrap();
            assert_eq!(out, [42; 9]);
            if !ram {
                assert!(!s.cache.lock().unwrap().pieces.iter().any(|p| p.0 == 0));
            }
            reader.seek_hint(34);
            if ram || disk {
                assert!(!s.can_fetch(0));
                s.finish();
                reader.read_at(34, &mut out).unwrap();
                assert_eq!(out, [31; 9]);
            } else {
                assert_eq!(s.claim(|_| true).unwrap(), Some(0));
            }
            s.stop();
            assert!(s.cache.lock().unwrap().disk.is_none());
        }
    }
}

#[test]
fn short_outage_reconnects_same_range_and_disk_rewind_does_not_redownload() {
    // A loopback origin drops all three attempts at the next chunk, then
    // recovers. The reader must verify the source again before resuming.
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = format!("http://{}/media.mp4", origin.local_addr().unwrap());
    let chunk = 1024 * 1024;
    let total = chunk * 3;
    let server = thread::spawn(move || {
        let mut offsets = Vec::new();
        origin.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(15);
        while offsets.len() < 6 && Instant::now() < deadline {
            let Ok((mut wire, _)) = origin.accept() else {
                thread::sleep(Duration::from_millis(3));
                continue;
            };
            wire.set_nonblocking(false).unwrap();
            let req = request(&mut wire).to_lowercase();
            let range = req
                .lines()
                .find_map(|l| l.strip_prefix("range: bytes="))
                .unwrap();
            let (a, b) = range.split_once('-').unwrap();
            let start = a.parse::<usize>().unwrap();
            let end = b.parse::<usize>().unwrap().min(total - 1);
            offsets.push(start);
            if (2..=4).contains(&offsets.len()) {
                continue;
            }
            let mut bytes = vec![11 + (start / chunk) as u8; end - start + 1];
            if start == 0 {
                bytes[4..8].copy_from_slice(b"ftyp");
            }
            write!(wire,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nETag: \"test\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",bytes.len()).unwrap();
            wire.write_all(&bytes).unwrap();
        }
        offsets
    });
    let tmp = tempfile::tempdir().unwrap();
    let meta = lookup(&link)
        .unwrap()
        .buffering(false, false, Some(tmp.path().to_owned()));
    let reader = Reader::spawn(meta, 1, Network::Loopback).unwrap();
    let mut out = [0; 16];
    reader.read_at(30, &mut out).unwrap();
    assert_eq!(out, [11; 16]);
    let started = Instant::now();
    reader.read_at(chunk as u64 + 50, &mut out).unwrap();
    let reconnect = started.elapsed();
    assert_eq!(out, [12; 16]);
    assert_eq!(server.join().unwrap(), [0, chunk, chunk, chunk, 0, chunk]);
    let rewind = Instant::now();
    reader.read_at(30, &mut out).unwrap();
    eprintln!(
        "Loopback recovery {reconnect:?}, disk rewind {:?}, no server",
        rewind.elapsed()
    );
    assert_eq!(out, [11; 16]);
    assert!(!reader.read_failed());
    reader.0.stop();
}

#[test]
fn direct_links_follow_redirects_read_ranges_and_keep_urls_private() {
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = format!("http://{}/go", origin.local_addr().unwrap());
    let mut bytes = vec![0u8; 2 * 1024 * 1024 + 3501];
    for (i, v) in bytes.iter_mut().enumerate() {
        *v = (i % 251) as u8
    }
    bytes[4..8].copy_from_slice(b"ftyp");
    let original = Arc::new(bytes);
    let data = original.clone();
    let server = thread::spawn(move || {
        for n in 0..4 {
            let (mut wire, _) = origin.accept().unwrap();
            let q = request(&mut wire).to_lowercase();
            assert!(!q.contains("cookie:") && !q.contains("authorization:"));
            if n == 0 {
                assert!(q.starts_with("get /go "));
                wire.write_all(b"HTTP/1.1 302 Found\r\nLocation: /private/video.mp4?q=example\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            assert!(q.starts_with("get /private/video.mp4?q=example "));
            if n > 1 {
                assert!(q.contains("if-range: \"sample\""))
            }
            let range = q
                .lines()
                .find_map(|l| l.strip_prefix("range: bytes="))
                .unwrap();
            let (a, b) = range.split_once('-').unwrap();
            let start = a.parse::<usize>().unwrap();
            let end = b.parse::<usize>().unwrap().min(data.len() - 1);
            let part = &data[start..=end];
            write!(wire,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nETag: \"sample\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len(),part.len()).unwrap();
            wire.write_all(part).unwrap()
        }
    });
    let meta = lookup(&link).unwrap();
    let view = meta.view().to_string();
    for value in ["private", "example", "http", "video.mp4"] {
        assert!(!view.contains(value))
    }
    assert!(meta.tracks.is_empty());
    let reader = Reader::spawn(meta, 1, Network::Loopback).unwrap();
    assert_eq!(reader.size(), original.len() as u64);
    for pos in [0, original.len() - 101, 1024 * 1024 + 2, 45] {
        let mut out = [0; 101];
        assert_eq!(reader.read_at(pos as u64, &mut out).unwrap(), 101);
        assert_eq!(out, original[pos..pos + 101])
    }
    reader.0.stop();
    server.join().unwrap();
}

#[test]
fn rejects_text_mismatched_ranges_and_invalid_schemes() {
    for payload in [
        "200 OK\r\nContent-Type: text/html\r\nContent-Length: 12\r\n\r\n<html>Hi</b>",
        "206 Partial Content\r\nContent-Range: bytes 1-12/13\r\nContent-Length: 12\r\n\r\n1111ftyp1111",
        "206 Partial Content\r\nContent-Range: bytes 0-11/12\r\nContent-Length: 6\r\n\r\nftyp12",
        "302 Found\r\nLocation: file:///demo.mkv\r\nContent-Length: 0\r\n\r\n",
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/video", server.local_addr().unwrap());
        let job = thread::spawn(move || {
            let (mut wire, _) = server.accept().unwrap();
            request(&mut wire);
            write!(wire, "HTTP/1.1 {payload}").unwrap();
        });
        assert!(lookup(&url).is_err());
        job.join().unwrap();
    }
    for target in [
        "file:///a",
        "data:,123",
        "https://u@example.org/",
        "ftp://example.org/a",
        "https://localhost/",
        "http://host.local/a",
    ] {
        assert!(lookup(target).is_err())
    }
    let key = new_lookup();
    let current = new_lookup();
    cancel_lookup(key);
    assert!(lookup_current(current));
    assert!(resolve_link("https://example.invalid", key).is_err());
    cancel_lookup(current);
}

#[test]
fn torrent_link_inspects_metadata_without_contacting_tracker() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/file.torrent", server.local_addr().unwrap());
    let job = thread::spawn(move || {
        let (mut wire, _) = server.accept().unwrap();
        request(&mut wire);
        let bytes = fixture("https://tracker.example/announce", &data());
        write!(
            wire,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            bytes.len()
        )
        .unwrap();
        wire.write_all(&bytes).unwrap()
    });
    let meta = lookup(&url).unwrap();
    assert!(meta.direct.is_none());
    assert_eq!(meta.title(1), Some("Rain · S1 E2"));
    job.join().unwrap();
}

#[test]
fn tracker_magnet_checks_peer_metadata_before_selection() {
    for corrupt in [false, true] {
        let origin = TcpListener::bind("127.0.0.1:0").unwrap();
        let peer = TcpListener::bind("127.0.0.1:0").unwrap();
        // Another peer may have the video but not implement ut_metadata.
        let video = TcpListener::bind("127.0.0.1:0").unwrap();
        let second = video.local_addr().unwrap();
        let tracker = format!("http://{}/announce", origin.local_addr().unwrap());
        let raw = fixture(&tracker, &data());
        let root = bencode::parse(&raw).unwrap();
        let bencode::Value::Dict(info, _) = root.get(b"info").unwrap() else {
            panic!()
        };
        let mut info = info.to_vec();
        let hash = Sha1::digest(&info);
        let url = format!(
            "magnet:?xt=urn:btih:{}&tr={tracker}",
            data_encoding::HEXLOWER.encode(&hash)
        );
        if corrupt {
            info[1] ^= 1;
        }
        let job = thread::spawn(move || {
            let (mut wire, _) = origin.accept().unwrap();
            let line = request(&mut wire);
            assert!(line.starts_with("GET /announce?info_hash="));
            let mut reply = b"d5:peers12:".to_vec();
            reply.extend([127, 0, 0, 1]);
            reply.extend(peer.local_addr().unwrap().port().to_be_bytes());
            reply.extend([127, 0, 0, 1]);
            reply.extend(second.port().to_be_bytes());
            drop(video);
            reply.push(b'e');
            write!(
                wire,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                reply.len()
            )
            .unwrap();
            wire.write_all(&reply).unwrap();
            drop(wire);
            serve_metadata(&peer, &hash, &info);
        });
        let result = lookup(&url);
        job.join().unwrap();
        if corrupt {
            assert!(result.is_err())
        } else {
            let parsed = result.unwrap();
            assert_eq!(parsed.title(1), Some("Rain · S1 E2"));
            let (route, contacts) = parsed.metadata_peers.unwrap();
            assert!(route == Network::Loopback);
            assert!(contacts.contains(&(parsed.hash, second)));
        }
    }
}

// Symmetric fixture for testing the catalog boundary, not an app crypto implementation.
fn wrap_fixture(v: &[u8]) -> Option<Vec<u8>> {
    Some(v.iter().rev().copied().collect())
}

#[test]
fn history_reopens_explicit_magnet_peers_without_discovered_addresses_or_grants() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite");
    let mut db = crate::Catalog::open(&path).unwrap();
    let mut meta = Torrent::parse(&fixture("https://example.org/announce", &data())).unwrap();
    let explicit = vec![
        "127.0.0.1:4362".parse().unwrap(),
        "[::1]:4363".parse().unwrap(),
    ];
    meta.sources.peers = explicit.clone();
    meta.metadata_peers = Some((
        Network::Loopback,
        vec![(meta.hash, "127.0.0.1:6552".parse().unwrap())],
    ));
    let id = db.remember_stream(&meta, 1, wrap_fixture).unwrap();
    drop(db);
    let mut db = crate::Catalog::open(&path).unwrap();
    let (mut again, slot) = db.saved_stream(id, wrap_fixture).unwrap();
    assert!(again.review_slot(slot));
    assert_eq!(again.sources.peers, explicit);
    assert!(again.metadata_peers.is_none());
    assert_eq!(again.view()["once"], false);
    assert!(
        again
            .sources
            .peers
            .iter()
            .all(|a| !Network::TorrentOnce.permits_peer(*a))
    );
    assert_eq!(db.remember_stream(&again, slot, wrap_fixture).unwrap(), id);
    assert_eq!(
        db.saved_stream(id, wrap_fixture).unwrap().0.sources.peers,
        explicit
    );
}

#[test]
fn stream_card_reuses_a_show_poster_after_restart_without_crossing_titles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shows.sqlite");
    let mut db = crate::Catalog::open(&path).unwrap();
    let mut add = |label: &[u8]| {
        let mut raw = fixture("https://example.org/announce", &[1; 4000]);
        let pos = raw.windows(10).position(|s| s == b"Rain.S1E02").unwrap();
        raw[pos..pos + 10].copy_from_slice(label);
        let movie = Torrent::parse(&raw).unwrap();
        db.remember_stream(&movie, 1, wrap_fixture).unwrap()
    };
    let previous = add(b"Rain.S1E01");
    let current = add(b"Rain.S1E02");
    let other = add(b"Snow.S1E01");
    let film = add(b"Rain.1080p");
    let image = include_bytes!("../../Ui/assets/open-player.png");
    db.save_stream_cover(previous, image, wrap_fixture).unwrap();
    drop(db);
    let db = crate::Catalog::open(&path).unwrap();
    assert!(db.stream_cover(current, wrap_fixture).is_none());
    assert_eq!(db.stream_card(current, wrap_fixture).unwrap().1, image);
    assert!(db.stream_card(other, wrap_fixture).is_none());
    assert!(db.stream_card(film, wrap_fixture).is_none());
    let next = crate::test_art::jpeg();
    db.save_stream_cover(current, &next, wrap_fixture).unwrap();
    assert_eq!(db.stream_card(current, wrap_fixture).unwrap().1, next);
    assert_eq!(db.stream_card(previous, wrap_fixture).unwrap().1, image);
}

#[test]
fn reduced_stream_posters_survive_restart_and_are_bound_to_the_saved_video() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite");
    let mut db = crate::Catalog::open(&path).unwrap();
    let meta = Torrent::parse(&fixture("https://example.org/announce", &data())).unwrap();
    let id = db.remember_stream(&meta, 1, wrap_fixture).unwrap();
    let image = include_bytes!("../../Ui/assets/open-player.png");
    assert!(db.save_stream_cover(id, b"bad", wrap_fixture).is_none());
    assert!(db.save_stream_cover(id, image, |_| None).is_none());
    assert!(db.save_stream_cover(id + 10, image, wrap_fixture).is_none());
    db.save_stream_cover(id, image, wrap_fixture).unwrap();
    drop(db);
    let mut db = crate::Catalog::open(&path).unwrap();
    let (mime, pixels) = db.stream_cover(id, wrap_fixture).unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(pixels, image);
    assert!(db.stream_cover(id, |_| None).is_none());
    let mut changed = data();
    changed[0] ^= 1;
    let other = Torrent::parse(&fixture("https://example.org/announce", &changed)).unwrap();
    let second = db.remember_stream(&other, 1, wrap_fixture).unwrap();
    db.0.execute("INSERT INTO stream_covers(video,sealed) SELECT ?1,sealed FROM stream_covers WHERE video=?2",[second,id]).unwrap();
    assert!(db.stream_cover(second, wrap_fixture).is_none());
    db.clear_shelf_images().unwrap();
    assert!(db.stream_cover(id, wrap_fixture).is_none());
    db.save_stream_cover(id, image, wrap_fixture).unwrap();
    db.forget(id).unwrap();
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM stream_covers", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn history_persists_episode_order_separate_progress_and_only_selected_series() {
    use crate::{Catalog, Source};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.sqlite");
    let mut db = Catalog::open(&path).unwrap();
    let tracker = "https://example.org/metadata-only";
    let files = [
        "Rain.S01E02.mkv",
        "Other.2020.mkv",
        "Rain.S01E01.mkv",
        "Rain.S02E01.mkv",
    ];
    let mut raw = format!("d8:announce{}:{}4:infod5:filesl", tracker.len(), tracker);
    for (i, name) in files.into_iter().enumerate() {
        let bytes = 500 + i;
        raw.push_str(&format!("d6:lengthi{bytes}e4:pathl{}:{name}ee", name.len()))
    }
    raw.push_str("e4:name5:batch12:piece lengthi32768e6:pieces20:abcdefghijklmnopqrstee");
    let meta = Torrent::parse(raw.as_bytes()).unwrap();
    assert!(db.remember_stream(&meta, 1, |_| None).is_err());
    assert!(db.items().unwrap().is_empty());
    let id = db.remember_stream(&meta, 1, wrap_fixture).unwrap();
    db.progress(id, 44_000, 85_000, false).unwrap();
    db.stream_tracks(id, Some("Tamil 5.1"));
    let local = Source {
        location: "local".into(),
        name: "Rain.S01E01.mkv".into(),
    };
    db.import(&[local]).unwrap();
    drop(db);
    assert!(
        !std::fs::read(&path)
            .unwrap()
            .windows(tracker.len())
            .any(|w| w == tracker.as_bytes())
    );
    let mut db = Catalog::open(&path).unwrap();
    let items = db.items().unwrap();
    let rows = crate::group(&items);
    assert_eq!(rows.len(), 2);
    assert_eq!(items.len(), 4);
    for item in &items {
        let expected = match (item.is_stream(), item.season, item.episode) {
            (true, Some(1), Some(2)) => Some(500),
            (true, Some(1), Some(1)) => Some(502),
            (true, Some(2), Some(1)) => Some(503),
            _ => None,
        };
        assert_eq!(item.stream_bytes, expected);
        let json = serde_json::to_value(item).unwrap();
        assert_eq!(json["streamBytes"].as_u64(), expected);
    }
    assert_eq!(
        rows[0]
            .entries
            .iter()
            .map(|&i| (items[i].season.unwrap(), items[i].episode.unwrap()))
            .collect::<Vec<_>>(),
        vec![(1, 1), (1, 2), (2, 1)]
    );
    assert!(items[rows[0].current].is_stream());
    assert_eq!(items[rows[0].current].position, 44_000);
    db.hide_watching(id, true).unwrap();
    assert!(
        db.items()
            .unwrap()
            .iter()
            .all(|v| v.hidden == v.is_stream())
    );
    assert_eq!(db.stream_tracks(id, None).as_deref(), Some("Tamil 5.1"));
    assert_eq!(db.remember_stream(&meta, 1, wrap_fixture).unwrap(), id);
    db.0.execute("DELETE FROM stream_sizes WHERE video=?1", [id])
        .unwrap();
    assert!(db.saved_stream(id, |_| None).is_none());
    assert_eq!(
        db.items()
            .unwrap()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .stream_bytes,
        None
    );
    let (restored, slot) = db.saved_stream(id, wrap_fixture).unwrap();
    assert_eq!(restored.title(slot), Some("Rain · S1 E2"));
    assert_eq!(
        db.items()
            .unwrap()
            .iter()
            .find(|i| i.id == id)
            .unwrap()
            .stream_bytes,
        Some(500)
    );
    assert_eq!(restored.hash, meta.hash);
    for item in items.iter().filter(|v| v.is_stream()) {
        assert!(db.saved_stream(item.id, wrap_fixture).is_some());
        db.forget(item.id).unwrap();
    }
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM stream_sources", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
    assert_eq!(db.items().unwrap().len(), 1);
}

#[test]
fn direct_stream_resume_reopens_only_on_play_and_verifies_identity() {
    let origin = TcpListener::bind("127.0.0.1:0").unwrap();
    let link = format!(
        "http://{}/Rain%20S01E03.mp4?session=fixture",
        origin.local_addr().unwrap()
    );
    let server = thread::spawn(move || {
        for attempt in 0..3 {
            let (mut wire, _) = origin.accept().unwrap();
            assert!(request(&mut wire).contains("session=fixture"));
            let mut data = vec![2u8; 1024];
            data[4..8].copy_from_slice(b"ftyp");
            if attempt == 2 {
                data[88] = 3
            }
            wire.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1024\r\nConnection: close\r\n\r\n")
                .unwrap();
            wire.write_all(&data).unwrap();
        }
    });
    let original = lookup(&link).unwrap();
    assert_eq!(original.title(1), Some("Rain · S1 E3"));
    let mut db = crate::Catalog::open(std::path::Path::new(":memory:")).unwrap();
    let id = db.remember_stream(&original, 1, wrap_fixture).unwrap();
    db.progress(id, 2345, 9999, false).unwrap();
    assert!(
        !serde_json::to_string(&db.items().unwrap())
            .unwrap()
            .contains("fixture")
    );
    for attempt in 0..2 {
        let (meta, slot) = db.saved_stream(id, wrap_fixture).unwrap();
        let reader = Reader::spawn(meta, slot, Network::Loopback).unwrap();
        let mut bytes = [0; 10];
        let result = reader.read_at(900, &mut bytes);
        if attempt == 0 {
            assert_eq!(result.unwrap(), 10);
            assert_eq!(bytes, [2; 10])
        } else {
            assert!(result.is_err())
        }
        reader.0.stop();
    }
    server.join().unwrap();
}

fn asked(q: &str) -> (usize, usize) {
    let line = q
        .lines()
        .find_map(|l| l.strip_prefix("range: bytes="))
        .unwrap();
    let (a, b) = line.split_once('-').unwrap();
    (a.parse().unwrap(), b.parse().unwrap())
}

#[test]
fn capped_ranges_use_one_socket_without_a_gap_and_detect_changed_tags() {
    for change in [false, true] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let link = format!("http://{}/movie", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut wire, _) = listener.accept().unwrap();
            for idx in 0..4 {
                let q = request(&mut wire).to_lowercase();
                let (a, _) = asked(&q);
                assert_eq!(a, idx * 64);
                if idx > 0 {
                    assert!(q.contains("if-range: \"one\""))
                }
                let tag = if idx == 0 {
                    "ETag: \"one\"\r\n"
                } else if change {
                    "ETag: \"two\"\r\n"
                } else {
                    ""
                };
                write!(wire,"HTTP/1.1 206 Partial Content\r\nContent-Range: Bytes {a}-{}/256\r\n{tag}Content-Length: 64\r\n\r\n",a+63).unwrap();
                let mut chunk = [idx as u8; 64];
                chunk[4..8].copy_from_slice(b"ftyp");
                let _ = wire.write_all(&chunk);
                if change && idx == 1 {
                    break;
                }
            }
        });
        let reply = lookup(&link);
        server.join().unwrap();
        if change {
            assert!(reply.is_err())
        } else {
            let bytes = &reply.as_ref().unwrap().direct.as_ref().unwrap().first;
            assert_eq!(bytes.len(), 256);
            for idx in 0..4 {
                assert_eq!(bytes[idx * 64], idx as u8)
            }
        }
    }
}

#[test]
fn multi_file_web_seed_verifies_padding_and_nested_file_boundaries() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/root/", socket.local_addr().unwrap());
    let mut video = vec![42; SIZE * 2 + 113];
    video[4..8].copy_from_slice(b"ftyp");
    let mut storage = vec![0; PREFIX];
    storage.extend_from_slice(&video);
    storage.extend_from_slice(&[92; SUFFIX]);
    let tmp = fixture("http://tracker.example/unused", &storage);
    let at = tmp.windows(6).position(|b| b == b"4:info").unwrap();
    let mut bytes = b"d".to_vec();
    bytes.extend_from_slice(&tmp[at..tmp.len() - 1]);
    bytes.extend_from_slice(format!("8:url-listl{}:{base}ee", base.len()).as_bytes());
    let meta = Torrent::parse(&bytes).unwrap();
    assert!(meta.tracks.is_empty());
    assert!(!meta.view().to_string().contains("private"));
    let server = thread::spawn(move || {
        for _ in 0..5 {
            let (mut wire, _) = socket.accept().unwrap();
            let q = request(&mut wire).to_lowercase();
            let file = q.split_whitespace().nth(1).unwrap();
            let source = match file {
                "/root/batch/in.txt" => &storage[..PREFIX],
                "/root/batch/private/rain.s1e02.mkv" => &storage[PREFIX..storage.len() - SUFFIX],
                "/root/batch/end.txt" => &storage[storage.len() - SUFFIX..],
                _ => panic!("unexpected path"),
            };
            let (start, end) = asked(&q);
            let bytes = &source[start..=end];
            write!(wire,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",source.len(),bytes.len()).unwrap();
            wire.write_all(bytes).unwrap();
        }
    });
    let reader = Reader::spawn(meta, 1, Network::Loopback).unwrap();
    for offset in [0, 10, SIZE - 100, video.len() - 19, SIZE + 22, 1] {
        let mut buf = [0; 32];
        let n = reader.read_at(offset as u64, &mut buf).unwrap();
        assert_ne!(n, 0);
        assert_eq!(&buf[..n], &video[offset..offset + n])
    }
    assert_eq!(reader.read_at(video.len() as u64, &mut [0]).unwrap(), 0);
    reader.0.stop();
    server.join().unwrap();
}

#[test]
fn whole_file_responses_over_four_megabytes_use_a_bounded_progressive_reader() {
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/video.mp4", socket.local_addr().unwrap());
    let total = 7 * 1024 * 1024 + 13;
    let data = Arc::new({
        let mut raw: Vec<_> = (0..total).map(|i| (i % 239) as u8).collect();
        raw[4..8].copy_from_slice(b"ftyp");
        raw
    });
    let origin = data.clone();
    let server = thread::spawn(move || {
        for _ in 0..2 {
            let (mut wire, _) = socket.accept().unwrap();
            let _ = request(&mut wire);
            write!(
                wire,
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
            let _ = wire.write_all(&origin);
        }
    });
    let meta = lookup(&url).unwrap();
    assert!(meta.direct.as_ref().unwrap().first.len() < total);
    let reader = Reader::spawn(meta, 1, Network::Loopback).unwrap();
    let mut buf = [0; 13];
    for i in [0, 2 * 1024 * 1024 + 33, total - 13, 2] {
        assert_eq!(reader.read_at(i as u64, &mut buf).unwrap(), 13);
        assert_eq!(buf, data[i..i + 13])
    }
    reader.0.stop();
    server.join().unwrap();
}

#[test]
fn once_is_bound_to_one_pick_and_can_never_be_used_for_a_video_url() {
    let mut db = crate::Catalog::open(std::path::Path::new(":memory:")).unwrap();
    access::restore(&db);
    assert!(!proxy_only());
    let key = new_lookup();
    for raw in [
        "https://example.invalid/movie.mp4",
        "http://example.invalid/film.torrent",
        "file:///video.mkv",
    ] {
        assert!(resolve_magnet_once(raw, key).is_err());
    }
    cancel_lookup(key);
    let mut meta = Torrent::parse(&fixture("udp://tracker.example:80", &data())).unwrap();
    assert!(!meta.allow_once(meta.token() + 1));
    assert!(meta.allow_once(meta.token()));
    assert!(!meta.allow_once(meta.token()));
    assert!(meta.choose_route(true).is_ok());
    assert!(matches!(meta.route(), Ok(Network::TorrentOnce)));
    let old = new_lookup();
    set_proxy_only(&db, true).unwrap();
    assert!(proxy_only());
    assert!(!lookup_current(old));
    assert!(meta.route().is_err());
    assert_eq!(meta.view()["once"], false);
    let mut locked = Torrent::parse(&fixture("udp://tracker.example:80", &data())).unwrap();
    assert!(!locked.allow_once(locked.token()));
    assert!(access::begin_direct_lookup().is_err());
    let key = new_lookup();
    let result = resolve_magnet_once("magnet:?xt=urn:btih:invalid", key);
    assert_eq!(result.err(), Some(access::BLOCKED));
    cancel_lookup(key);
    let second = crate::Catalog::open(std::path::Path::new(":memory:")).unwrap();
    access::restore(&second);
    assert!(!proxy_only());
    assert!(meta.route().is_err());
    access::restore(&db);
    assert!(proxy_only());
    set_proxy_only(&db, false).unwrap();
    assert!(!proxy_only());
    assert!(meta.route().is_err());
    assert!(meta.choose_route(true).is_err());
    assert!(locked.allow_once(locked.token()));
    let guard = access::begin_direct_lookup().unwrap();
    assert!(set_proxy_only(&db, true).is_err());
    drop(guard);
    let id = db.remember_stream(&meta, 1, wrap_fixture).unwrap();
    let (restore, _) = db.saved_stream(id, wrap_fixture).unwrap();
    assert!(restore.route().is_err());
    assert_eq!(restore.view()["once"], false);
    assert_ne!(restore.token(), meta.token());
    let saved = serde_json::to_vec(&(
        "https://example.invalid/movie.mp4",
        2048,
        1024 * 1024,
        [0u8; 32],
    ))
    .unwrap();
    let mut video = links::Direct::restore(&saved).unwrap();
    assert!(!video.allow_once(video.token()));
    assert!(!video.review_slot(1));
    assert!(!matches!(video.route(), Ok(Network::TorrentOnce)));
}

pub(super) fn local_session(meta: Torrent) -> Shared {
    Shared {
        movie: meta.movies[0].clone(),
        last: meta.count().saturating_sub(1) as u32,
        meta,
        id: [1; 20],
        port: 1,
        slots: 4,
        cache: Mutex::new(Cache::default()),
        ready: Condvar::new(),
        work: Notify::new(),
        cancel: Notify::new(),
        suspend: Notify::new(),
    }
}

#[test]
fn suspended_decoder_unblocks_without_marking_eof_or_losing_verified_data() {
    let meta = Torrent::parse(&fixture("https://example.org/announce", &data())).unwrap();
    let reader = Reader(Arc::new(local_session(meta)));
    let s = &reader.0;
    let previous = reader.clone();
    let read = std::thread::spawn(move || previous.read_at(0, &mut [0u8; 8]));
    let deadline = Instant::now() + Duration::from_secs(3);
    while s.cache.lock().unwrap().waiting.is_empty() {
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    reader.background(true);
    reader.background(false);
    assert_eq!(
        read.join().unwrap().unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    assert!(!reader.read_failed());
    assert!(s.cache.lock().unwrap().waiting.is_empty());
    s.complete(0, Some(vec![42; 1024]));
    reader.background(true);
    assert_eq!(
        reader.read_at(0, &mut [0]).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    reader.background(false);
    let mut out = [0; 4];
    assert_eq!(reader.read_at(0, &mut out).unwrap(), 4);
    assert_eq!(out, [42; 4]);
    reader.background(true);
    s.stop();
    reader.background(false);
    assert_eq!(reader.foreground_epoch(), None);
}

#[test]
fn interrupted_read_is_not_a_natural_movie_end() {
    let meta = Torrent::parse(&fixture("https://example.org/announce", &data())).unwrap();
    let reader = Reader(Arc::new(local_session(meta)));
    reader.0.finish();
    assert_eq!(reader.read_at(reader.size(), &mut [0]).unwrap(), 0);
    assert!(!reader.read_failed());
    assert!(reader.interrupted_at_end(12_000, 3_600_000));
    assert!(!reader.interrupted_at_end(3_599_667, 3_600_000));
    assert!(!reader.interrupted_at_end(0, 0));
    assert!(reader.read_at(0, &mut [0]).is_err());
    assert!(reader.read_failed());
}

#[test]
fn only_one_spare_peer_rescues_a_late_foreground_piece() {
    let raw = fixture("https://example.org/announce", &data());
    let mut shared = local_session(Torrent::parse(&raw).unwrap());
    shared.last = 2;
    assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
    shared
        .cache
        .lock()
        .unwrap()
        .started
        .insert(0, Instant::now() - Duration::from_secs(2));
    assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(0));
    assert_eq!(shared.reserve(|_| true, true).unwrap(), Some(1));
    let payload = data()[..SIZE].to_vec();
    shared.complete(0, Some(payload.clone()));
    assert_eq!(shared.cache.lock().unwrap().pieces.len(), 1);
    shared.complete(0, Some(payload));
    let cache = shared.cache.lock().unwrap();
    assert_eq!(cache.pieces.len(), 1);
    assert!(cache.racing.is_empty() && !cache.busy.contains(&0));
    assert_eq!(cache.busy.len(), 1);
}
