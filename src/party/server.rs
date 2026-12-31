//! An authenticated, read-only HTTPS origin and a live WSS channel.
//! All socket routing occurs after the peer certificate has been validated.
use super::{
    Catalog, Kind, PAIR_TIME, Result, Shared, Source, TIMEOUT, auth, closed, invalid,
    nearby::Network,
};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{
        State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
    routing::get,
};
use hyper::server::conn::http1;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use rustls::pki_types::CertificateDer;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU8, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, watch},
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

const MAX_GUESTS: usize = 6;
const MAX_SOCKETS: usize = 2 * MAX_GUESTS + 4;
const CHUNK: u64 = 120 * 1024;
const WAITING: u8 = 0;
const ACTIVE: u8 = 1;
const ENDED: u8 = 2;

struct Peer {
    id: u32,
    controls: Mutex<super::controls::Controls>,
    revoked: watch::Sender<bool>,
    cert: CertificateDer<'static>,
    since: Instant,
    state: AtomicU8,
}
impl Peer {
    fn new(id: u32, cert: CertificateDer<'static>) -> Self {
        Self {
            id,
            cert,
            since: Instant::now(),
            state: AtomicU8::new(WAITING),
            controls: Mutex::default(),
            revoked: watch::channel(false).0,
        }
    }
    fn active(&self) -> bool {
        self.state.load(Ordering::Acquire) == ACTIVE
    }
    fn valid(&self) -> bool {
        match self.state.load(Ordering::Acquire) {
            WAITING => self.since.elapsed() < TIMEOUT * 2,
            ACTIVE => true,
            _ => false,
        }
    }
}

pub(super) struct Host {
    source: Arc<Shared>,
    identity: auth::Identity,
    pub codes: auth::Codes,
    pairing: Semaphore,
    next_device: AtomicU32,
    peers: Mutex<Vec<Arc<Peer>>>,
}

impl Host {
    pub fn new(source: Arc<Shared>) -> Result<Arc<Self>> {
        Ok(Arc::new(Self {
            source,
            identity: auth::Identity::new()?,
            codes: auth::Codes::new(),
            pairing: Semaphore::new(1),
            next_device: AtomicU32::new(1),
            peers: Mutex::new(Vec::new()),
        }))
    }
    pub fn devices(&self) -> Vec<u32> {
        self.peers()
            .map(|all| all.iter().filter(|p| p.active()).map(|p| p.id).collect())
            .unwrap_or_default()
    }
    pub fn grant(&self, id: u32, allowed: bool) -> Result<()> {
        let peers = self.peers()?;
        let peer = peers
            .iter()
            .find(|p| p.id == id && p.active())
            .ok_or_else(invalid)?;
        peer.controls
            .lock()
            .map_err(|_| closed())?
            .permit(allowed)?;
        self.source.changed();
        Ok(())
    }
    pub fn controls(&self) -> Vec<serde_json::Value> {
        self.peers()
            .map(|peers| {
                peers
                    .iter()
                    .filter(|p| p.active())
                    .map(|peer| {
                        let allowed = peer.controls.lock().is_ok_and(|v| v.allowed());
                        serde_json::json!({"id":peer.id,"allowed":allowed})
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
    pub fn apply_controls(&self, position: i64, adjustment: &mut super::Adjustment) {
        let Ok(peers) = self.peers() else { return };
        let mut actions = Vec::new();
        for peer in peers.iter().filter(|v| v.active()) {
            if let Ok(mut state) = peer.controls.lock()
                && let Some(request) = state.take()
            {
                actions.push(request)
            }
        }
        actions.sort_unstable_by_key(|(at, _)| *at);
        for (_, action) in actions {
            action.apply(adjustment, position)
        }
    }
    pub fn disconnect(&self, id: u32) -> Result<()> {
        let peers = self.peers()?;
        let peer = peers.iter().find(|p| p.id == id).ok_or_else(invalid)?;
        peer.state
            .compare_exchange(ACTIVE, ENDED, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| closed())?;
        // Revoke the leaf before notifying the control channel or any ranges.
        // Subscribers are per connection, including idle HTTP keep-alives.
        peer.revoked.send_replace(true);
        self.source.changed();
        Ok(())
    }
    pub async fn serve(self: Arc<Self>, listener: TcpListener, network: Network) {
        let capacity = Arc::new(Semaphore::new(MAX_SOCKETS));
        while self.source.alive() {
            tokio::select! {
                _=self.source.stop.notified()=>break,
                result=listener.accept()=>{
                    let (tcp, addr) = match result {
                        Ok((tcp, std::net::SocketAddr::V4(addr))) => (tcp, addr),
                        Ok(_) => continue,
                        // An incoming connection can be reset before accept.
                        // Existing receivers must keep their independent sockets.
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::Interrupted
                            | std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => continue,
                        Err(_) => break,
                    };
                    if !network.includes(*addr.ip()){continue}
                    let Ok(slot)=capacity.clone().try_acquire_owned()else{continue};
                    let host=self.clone();
                    tokio::spawn(async move{
                        let _slot=slot;
                        let _=host.handle(tcp).await;
                    });
                }
            }
        }
    }
    fn peers(&self) -> Result<std::sync::MutexGuard<'_, Vec<Arc<Peer>>>> {
        let mut list = self.peers.lock().map_err(|_| closed())?;
        list.retain(|p| p.valid());
        Ok(list)
    }
    async fn pair(&self, mut socket: TcpStream) -> Result<()> {
        let _entry = self.pairing.try_acquire().map_err(|_| closed())?;
        if self.peers()?.len() >= MAX_GUESTS {
            return Err(closed());
        }
        let (cert, reply) =
            auth::accept(self.source.kind, &mut socket, &self.codes, &self.identity).await?;
        {
            let mut peers = self.peers()?;
            if peers.iter().any(|p| p.cert == cert) || !self.source.alive() {
                return Err(invalid());
            }
            let id = self
                .next_device
                .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                    (n <= i32::MAX as u32).then_some(n + 1)
                })
                .map_err(|_| closed())?;
            peers.push(Arc::new(Peer::new(id, cert)));
        }
        auth::finish(&mut socket, &reply).await
    }
    async fn handle(self: Arc<Self>, socket: TcpStream) -> Result<()> {
        socket.set_nodelay(true)?;
        let mut lead = [0];
        if timeout(TIMEOUT, socket.peek(&mut lead))
            .await
            .map_err(|_| closed())??
            != 1
        {
            return Err(closed());
        }
        match lead[0] {
            // The only non-TLS operation is the bounded pairing exchange.
            b'O' => {
                return timeout(PAIR_TIME, self.pair(socket))
                    .await
                    .map_err(|_| closed())?;
            }
            0x16 => {}
            _ => return Err(invalid()),
        }
        let config = self
            .identity
            .server(self.peers()?.iter().map(|p| p.cert.clone()))?;
        let tls = timeout(TIMEOUT, TlsAcceptor::from(config).accept(socket))
            .await
            .map_err(|_| closed())??;
        let cert = tls
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|certs| certs.first())
            .ok_or_else(invalid)?;
        // Trust roots are session-local. Also require the exact leaf obtained
        // through pairing and reject an identity removed during the handshake.
        let peer = self
            .peers()?
            .iter()
            .find(|p| p.cert == *cert)
            .cloned()
            .ok_or_else(invalid)?;
        let mut revoked = peer.revoked.subscribe();
        let access = Access {
            peer,
            source: self.source.clone(),
        };
        let routes = match self.source.kind {
            Kind::Party => Router::new()
                .route("/video", get(video))
                .route("/sync", get(control)),
            Kind::Server => Router::new()
                .route("/media/{id}", get(media))
                .route("/session", get(control)),
        };
        let router = routes.with_state(access);
        let mut builder = http1::Builder::new();
        let connection = builder
            .timer(TokioTimer::new())
            .header_read_timeout(TIMEOUT * 2)
            .max_headers(24)
            .max_buf_size(16 * 1024)
            .serve_connection(TokioIo::new(tls), TowerToHyperService::new(router))
            .with_upgrades();
        tokio::select! {
            biased;
            _=revoked.wait_for(|v|*v)=>Err(closed()),
            result=connection=>result.map_err(|_|closed())
        }
    }
}

#[derive(Clone)]
struct Access {
    peer: Arc<Peer>,
    source: Arc<Shared>,
}
impl Access {
    fn active(&self) -> bool {
        self.source.alive() && self.peer.active()
    }
}

struct Connected(Access);
impl Drop for Connected {
    fn drop(&mut self) {
        let _ = self.0.source.receive_clock(self.0.peer.id, None);
        if self.0.peer.state.swap(ENDED, Ordering::AcqRel) == ACTIVE {
            self.0.source.changed();
        }
    }
}
async fn control(ws: WebSocketUpgrade, State(access): State<Access>) -> Response {
    // One live control channel per certificate, separate from range reads.
    ws.max_frame_size(1024)
        .max_message_size(1024)
        .read_buffer_size(2048)
        .write_buffer_size(0)
        .on_upgrade(move |socket| async move {
            let _ = session(access, socket).await;
        })
}
async fn send_json(ws: &mut WebSocket, value: &impl serde::Serialize) -> Result<()> {
    ws.send(Message::Text(serde_json::to_string(value)?.into()))
        .await
        .map_err(|_| closed())
}
async fn welcome(catalog: &Catalog, device: u32, ws: &mut WebSocket) -> Result<()> {
    match catalog {
        Catalog::Party(header) => send_json(ws, header).await?,
        Catalog::Server { room, items, .. } => {
            // Keep the original small message bounds even at 128 entries.
            send_json(ws, &(room, device, items.len())).await?;
            for item in items {
                send_json(ws, item).await?;
            }
        }
    }
    Ok(())
}
async fn session(access: Access, mut ws: WebSocket) -> Result<()> {
    if !access.source.alive()
        || !access.peer.valid()
        || access
            .peer
            .state
            .compare_exchange(WAITING, ACTIVE, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    {
        return Err(invalid());
    }
    access.source.changed();
    // Keep the socket in this scope. Retire its peer before dropping
    // the socket so a guest observing EOF cannot still use a range link.
    let _connection = Connected(access.clone());
    let mut revoked = access.peer.revoked.subscribe();
    tokio::select! {
        biased;
        _=revoked.wait_for(|v|*v)=>Err(closed()),
        result=control_loop(access,&mut ws)=>result,
    }
}

async fn control_loop(access: Access, ws: &mut WebSocket) -> Result<()> {
    let source = &access.source;
    let mut catalog = source.catalog()?;
    timeout(TIMEOUT, welcome(&catalog, access.peer.id, ws))
        .await
        .map_err(|_| closed())??;
    let (mut cursor, mut last_message) = (0, None);
    let deadline = super::CONTROL_WAIT;
    while access.active() {
        let Some(Ok(Message::Text(request))) =
            timeout(deadline, ws.recv()).await.map_err(|_| closed())?
        else {
            break;
        };
        timeout(deadline, async {
            match (source.kind, request.as_str()) {
                (Kind::Party, message) => {
                    let sample = source.clock.lock().map_err(|_| closed())?.now();
                    let incoming = message.strip_prefix("chat:");
                    let mut reply = {
                        let mut grant = access.peer.controls.lock().map_err(|_| closed())?;
                        if message != "clock" && incoming.is_none() {
                            let action = serde_json::from_str(message)?;
                            // A late packet after revocation receives a view-only
                            // clock, without disconnecting the paired device.
                            let _ = grant.queue(action);
                        }
                        grant.reply(access.peer.id, sample)
                    };
                    source.chat_tick(
                        access.peer.id,
                        incoming,
                        &mut cursor,
                        &mut last_message,
                        &mut reply,
                    )?;
                    send_json(ws, &reply).await?;
                }
                (Kind::Server, message) => {
                    let reply = if catalog.cast_at().is_some() {
                        if message == "ping" {
                            source.cast_idle(access.peer.id)?
                        } else {
                            let sample = serde_json::from_str(
                                message.strip_prefix("cast:").ok_or_else(invalid)?,
                            )?;
                            source.receive_clock(access.peer.id, Some(sample))?
                        }
                    } else if message != "ping" {
                        return Err(invalid());
                    } else {
                        "pong".into()
                    };
                    let current = source.catalog()?;
                    if Arc::ptr_eq(&current, &catalog) {
                        ws.send(Message::Text(reply.into()))
                            .await
                            .map_err(|_| closed())?;
                    } else {
                        // Send the latest reviewed snapshot only. No per-guest
                        // backlog grows when a device is slow or disconnected.
                        ws.send(Message::Text("update".into()))
                            .await
                            .map_err(|_| closed())?;
                        welcome(&current, access.peer.id, ws).await?;
                        catalog = current;
                    }
                }
            }
            Ok(())
        })
        .await
        .map_err(|_| closed())??;
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    Ok(())
}

// Parse a single byte range using an exclusive upper bound internally.
// Reject multiple, malformed and unsatisfiable ranges without touching disk.
fn range(value: &str, bytes: u64) -> Option<(u64, u64)> {
    fn number(s: &str) -> Option<u64> {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    }
    if bytes == 0 {
        return None;
    }
    let (unit, spec) = value.trim().split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (start, end) = spec.split_once('-')?;
    if start.is_empty() {
        let suffix = number(end)?;
        return (suffix > 0).then_some((bytes.saturating_sub(suffix), bytes));
    }
    let start = number(start)?;
    let end = if end.is_empty() {
        bytes
    } else {
        number(end)?.saturating_add(1).min(bytes)
    };
    (start < end).then_some((start, end))
}

async fn video(State(access): State<Access>, method: Method, headers: HeaderMap) -> Response {
    serve_media(access, 0, method, headers)
}

fn media_id(uri: &Uri) -> Option<u32> {
    if uri.scheme().is_some() || uri.authority().is_some() || uri.query().is_some() {
        return None;
    }
    let id = uri.path().strip_prefix("/media/")?;
    if id.starts_with('0') || !id.bytes().all(|v| v.is_ascii_digit()) {
        return None;
    }
    id.parse().ok()
}

async fn media(
    State(access): State<Access>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    let Some(id) = media_id(&uri) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    serve_media(access, id, method, headers)
}

#[cfg(unix)]
fn read_range_at(file: &std::fs::File, out: &mut [u8], pos: u64) -> Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(out, pos)
}

#[cfg(windows)]
fn read_range_at(file: &std::fs::File, mut out: &mut [u8], mut pos: u64) -> Result<()> {
    use std::os::windows::fs::FileExt;
    while !out.is_empty() {
        match file.seek_read(out, pos) {
            Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                out = &mut out[n..];
                pos += n as u64;
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

fn serve_media(access: Access, id: u32, method: Method, headers: HeaderMap) -> Response {
    if !access.active() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(size) = access
        .source
        .catalog()
        .ok()
        .and_then(|c| c.entry(id).map(|(_, h)| h.bytes))
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mut response = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CACHE_CONTROL, "private, no-store");
    let (begin, end) = if method == Method::GET && headers.contains_key(header::RANGE) {
        let requested = headers
            .get(header::RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| range(v, size))
            .filter(|_| headers.get_all(header::RANGE).iter().count() == 1);
        let Some((begin, end)) = requested else {
            return response
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{size}"))
                .body(Body::empty())
                .unwrap();
        };
        response = response.status(StatusCode::PARTIAL_CONTENT).header(
            header::CONTENT_RANGE,
            format!("bytes {begin}-{}/{size}", end - 1),
        );
        (begin, end)
    } else {
        (0, size)
    };
    // rustls owns the socket. A raw file-to-socket send would bypass TLS.
    // Read a bounded chunk only when the encrypted response is ready for it.
    let content = if method == Method::HEAD {
        Body::empty()
    } else {
        let stream =
            futures_util::stream::try_unfold((begin, access), move |(pos, access)| async move {
                if pos >= end {
                    return Ok::<_, std::io::Error>(None);
                }
                if !access.active() {
                    return Err(closed());
                }
                let n = (end - pos).min(CHUNK) as usize;
                let read = access.clone();
                // The receiver is dropped if a seek cancels the response.
                // Stop waiting for distant pieces even if the room stays live.
                let (cancelled, cancel) = tokio::sync::oneshot::channel::<()>();
                let data = tokio::task::spawn_blocking(move || {
                    // Acquire the current handle by ID for each chunk. An old
                    // request cannot keep a withdrawn file open while idle.
                    let handle = read.source.inventory()?.file(id)?;
                    if !read.active() || !read.source.has_media(id) {
                        return Err(closed());
                    }
                    let mut data = vec![0; n];
                    match handle {
                        Source::File(file) => {
                            // One receiver seeking must never move another
                            // receiver's read offset. No shared seek cursor.
                            read_range_at(&file, &mut data, pos)?;
                        }
                        #[cfg(windows)]
                        Source::Audio(audio) => audio.read(pos, &mut data)?,
                        Source::Stream(relay) => {
                            relay.read_exact(pos, &mut data, || {
                                read.active() && !cancelled.is_closed()
                            })?;
                        }
                    }
                    Ok::<_, std::io::Error>(Bytes::from(data))
                })
                .await
                .map_err(|_| closed())??;
                drop(cancel);
                if !access.active() || !access.source.has_media(id) {
                    return Err(closed());
                }
                Ok(Some((data, (pos + n as u64, access))))
            });
        Body::from_stream(stream)
    };
    response
        .header(header::CONTENT_LENGTH, end - begin)
        .body(content)
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::Header;
    #[tokio::test(flavor = "current_thread")]
    async fn media_requires_live_clock_and_returns_exact_http_ranges() {
        use std::io::Write;
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"0123456789").unwrap();
        let source = Shared::new(
            Catalog::Party(Header {
                title: "Test".into(),
                audio_only: false,
                bytes: 10,
            }),
            vec![file.into()],
        );
        let peer = Arc::new(Peer::new(1, auth::Identity::new().unwrap().cert));
        let access = Access {
            peer: peer.clone(),
            source,
        };
        let mut headers = HeaderMap::new();
        headers.insert(header::RANGE, "bytes=3-6".parse().unwrap());
        assert_eq!(
            video(State(access.clone()), Method::GET, headers.clone())
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
        peer.state.store(ACTIVE, Ordering::Release);
        let metadata = video(State(access.clone()), Method::HEAD, headers.clone()).await;
        assert_eq!(metadata.status(), StatusCode::OK);
        assert_eq!(metadata.headers()[header::CONTENT_LENGTH], "10");
        assert!(
            axum::body::to_bytes(metadata.into_body(), 10)
                .await
                .unwrap()
                .is_empty()
        );
        let response = video(State(access.clone()), Method::GET, headers.clone()).await;
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.headers()[header::CONTENT_RANGE], "bytes 3-6/10");
        assert_eq!(response.headers()[header::CONTENT_LENGTH], "4");
        assert_eq!(
            axum::body::to_bytes(response.into_body(), 4)
                .await
                .unwrap()
                .as_ref(),
            b"3456"
        );
        headers.insert(header::RANGE, "bytes=10-".parse().unwrap());
        let invalid = video(State(access.clone()), Method::GET, headers).await;
        assert_eq!(invalid.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(invalid.headers()[header::CONTENT_RANGE], "bytes */10");
        let in_flight = video(State(access.clone()), Method::GET, HeaderMap::new()).await;
        peer.state.store(ENDED, Ordering::Release);
        assert!(
            axum::body::to_bytes(in_flight.into_body(), 10)
                .await
                .is_err()
        );
        assert_eq!(
            video(State(access), Method::GET, HeaderMap::new())
                .await
                .status(),
            StatusCode::FORBIDDEN
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn live_server_revokes_an_inflight_response_between_chunks() {
        use http_body_util::BodyExt;
        use std::io::Write;
        let files = (1..=3)
            .map(|n| {
                let mut file = tempfile::tempfile().unwrap();
                file.write_all(&vec![n; CHUNK as usize * 2]).unwrap();
                crate::party::ServerFile {
                    file,
                    title: format!("Test {n}"),
                    folder: "Folder".into(),
                    audio_only: false,
                }
            })
            .collect();
        let (catalog, handles) = Catalog::prepare(Kind::Server, "ABC123", files).unwrap();
        let source = Shared::new(catalog, handles);
        let host = Host::new(source.clone()).unwrap();
        let session = |id| {
            let peer = Arc::new(Peer::new(id, auth::Identity::new().unwrap().cert));
            peer.state.store(ACTIVE, Ordering::Release);
            host.peers().unwrap().push(peer.clone());
            Access {
                peer,
                source: source.clone(),
            }
        };
        let first = session(1);
        let second = session(2);
        let download =
            |client: Access, id| serve_media(client, id, Method::GET, HeaderMap::new()).into_body();
        let mut revoked = download(first.clone(), 2);
        let mut removed = download(second.clone(), 1);
        let mut kept = download(second.clone(), 2);
        for (body, expected) in [(&mut revoked, 2), (&mut removed, 1), (&mut kept, 2)] {
            let chunk = body.frame().await.unwrap().unwrap().into_data().unwrap();
            assert_eq!(chunk.len(), CHUNK as usize);
            assert!(chunk.iter().all(|v| *v == expected));
        }
        host.disconnect(1).unwrap();
        source.inventory().unwrap().remove(&[1]).unwrap();
        assert!(revoked.frame().await.unwrap().is_err());
        assert!(removed.frame().await.unwrap().is_err());
        let rest = kept.frame().await.unwrap().unwrap().into_data().unwrap();
        assert!(rest.iter().all(|v| *v == 2));
        assert!(kept.frame().await.is_none());
        assert_eq!(
            serve_media(first, 2, Method::HEAD, HeaderMap::new()).status(),
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            serve_media(second, 1, Method::GET, HeaderMap::new()).status(),
            StatusCode::NOT_FOUND
        );
    }

    #[test]
    fn byte_range_boundaries() {
        for (s, v) in [
            ("bytes=0-0", (0, 1)),
            ("bytes=1-3", (1, 4)),
            ("bytes=-4", (6, 10)),
            ("bytes=8-", (8, 10)),
            ("bytes=-50", (0, 10)),
            ("bytes=8-99", (8, 10)),
            ("Bytes=9-9", (9, 10)),
            ("bytes=3-18446744073709551615", (3, 10)),
        ] {
            assert_eq!(range(s, 10), Some(v));
        }
        for s in [
            "bytes=10-10",
            "bytes=-0",
            "bytes=-",
            "bytes=2-1",
            "bytes=0-2,4-6",
            "seconds=2-5",
            "bytes=+1-2",
            "bytes=1-2-3",
            "bytes=18446744073709551616-",
        ] {
            assert!(range(s, 10).is_none(), "{s}");
        }
    }
}
