//! Synchronous random reads for the native decoders. One short-lived Tokio
//! runtime handles a guest's HTTPS connection and independent WSS channel.
use super::{
    BATCH, Catalog, Header, Kind, Result, Sample, Shared, TIMEOUT, auth, closed, invalid,
    library::{Item, MAX_FILES},
    nearby,
};
use axum::http::{Request, StatusCode, header};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Empty, Limited};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use rustls::pki_types::{CertificateDer, ServerName};
use std::{
    net::SocketAddrV4,
    sync::{Arc, mpsc as sync},
    time::Instant,
};
use tokio::{
    net::TcpStream,
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_rustls::{TlsConnector, client::TlsStream};
use tokio_tungstenite::{
    WebSocketStream, client_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};
use zeroize::Zeroizing;

type Secure = TlsStream<TcpStream>;
type Channel = WebSocketStream<Secure>;
struct Endpoint {
    socket: SocketAddrV4,
    connector: TlsConnector,
    cert: CertificateDer<'static>,
}

impl Endpoint {
    async fn tls(&self) -> Result<Secure> {
        let tcp = TcpStream::connect(self.socket).await?;
        tcp.set_nodelay(true)?;
        let name = ServerName::try_from(auth::SERVER).map_err(|_| invalid())?;
        let stream = self.connector.connect(name, tcp).await?;
        if stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|c| c.first())
            != Some(&self.cert)
        {
            return Err(invalid());
        }
        Ok(stream)
    }
    async fn channel(&self, kind: Kind) -> Result<Channel> {
        let stream = self.tls().await?;
        let config = WebSocketConfig::default()
            .read_buffer_size(2048)
            .write_buffer_size(0)
            .max_message_size(Some(4096))
            .max_frame_size(Some(4096));
        let path = match kind {
            Kind::Party => "sync",
            Kind::Server => "session",
        };
        let (ws, _) = client_async_with_config(
            format!("wss://{}/{path}", auth::SERVER),
            stream,
            Some(config),
        )
        .await
        .map_err(|_| closed())?;
        Ok(ws)
    }
    async fn connection(&self) -> Result<Connection> {
        let stream = self.tls().await?;
        let (tx, connection) = http1::Builder::new()
            .max_buf_size(16 * 1024)
            .handshake(TokioIo::new(stream))
            .await
            .map_err(|_| closed())?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        Ok(tx)
    }
}

async fn receive<T: serde::de::DeserializeOwned>(ws: &mut Channel) -> Result<T> {
    let Some(Ok(Message::Text(data))) = ws.next().await else {
        return Err(closed());
    };
    Ok(serde_json::from_str(&data)?)
}
async fn read_catalog(ws: &mut Channel, kind: Kind) -> Result<Catalog> {
    match kind {
        Kind::Party => {
            let header: Header = receive(ws).await?;
            if !header.valid() {
                return Err(invalid());
            }
            Ok(Catalog::Party(header))
        }
        Kind::Server => {
            let (room, device_id, count): (String, u32, usize) = receive(ws).await?;
            if !nearby::valid_id(&room)
                || !(1..=i32::MAX as u32).contains(&device_id)
                || !(1..=MAX_FILES).contains(&count)
            {
                return Err(invalid());
            }
            let mut items = Vec::with_capacity(count);
            let mut last = 0;
            for _ in 0..count {
                let item: Item = receive(ws).await?;
                if !item.valid(last) || (count != 1 && item.cast_at.is_some()) {
                    return Err(invalid());
                }
                last = item.id;
                items.push(item);
            }
            Ok(Catalog::Server {
                room,
                device_id,
                items,
            })
        }
    }
}
async fn poll(ws: &mut Channel, state: &Shared, kind: Kind) -> Result<()> {
    if kind == Kind::Server {
        let (heartbeat, decoder) = state.server_heartbeat()?;
        ws.send(Message::Text(heartbeat.into()))
            .await
            .map_err(|_| closed())?;
        let Some(Ok(Message::Text(msg))) = ws.next().await else {
            return Err(closed());
        };
        return match msg.as_str() {
            "pong" => Ok(()),
            "cast-pause" | "cast-resume" => {
                state.receive_cast_pause(decoder, msg.as_str() == "cast-pause")
            }
            command if command.starts_with("cast-seek:") => {
                let position = command["cast-seek:".len()..]
                    .parse::<i64>()
                    .map_err(|_| invalid())?;
                state.receive_cast_seek(decoder, position)
            }
            "update" => {
                let current = read_catalog(ws, kind).await?;
                state.inventory()?.refresh(current)?;
                state.changed();
                Ok(())
            }
            _ => Err(invalid()),
        };
    }
    let start = Instant::now();
    ws.send(Message::Text(state.clock_request()?.into()))
        .await
        .map_err(|_| closed())?;
    let reply: super::controls::Reply = receive(ws).await?;
    state.receive_grant(&reply)?;
    let mut sample: Sample = reply.clock;
    if !sample.valid() {
        return Err(invalid());
    }
    if sample.playing {
        sample.position += (start.elapsed().as_secs_f64() * 500. * sample.rate).min(250.) as i64;
    }
    state.publish(sample);
    Ok(())
}

pub(super) struct Guest {
    endpoint: Endpoint,
    kind: Kind,
    channel: Channel,
}
impl Guest {
    pub async fn connect(
        kind: Kind,
        socket: SocketAddrV4,
        code: Zeroizing<String>,
    ) -> Result<(Arc<Shared>, Self)> {
        let mut tcp = TcpStream::connect(socket).await?;
        tcp.set_nodelay(true)?;
        let identity = auth::Identity::new()?;
        let cert = auth::connect(kind, &mut tcp, code, &identity).await?;
        drop(tcp);
        let connector = TlsConnector::from(identity.client(&cert)?);
        let endpoint = Endpoint {
            socket,
            connector,
            cert,
        };
        let mut channel = endpoint.channel(kind).await?;
        let catalog = read_catalog(&mut channel, kind).await?;
        let state = Shared::new(catalog, Vec::new());
        poll(&mut channel, &state, kind).await?;
        Ok((
            state,
            Self {
                endpoint,
                kind,
                channel,
            },
        ))
    }

    pub async fn run(mut self, state: Arc<Shared>, requests: mpsc::Receiver<ReadRequest>) {
        let control = async {
            while state.alive() {
                // Do not wait for the next scheduled heartbeat to notice a
                // host closing this device's authenticated control socket.
                tokio::select! {
                    _=self.channel.next()=>break,
                    _=sleep(state.control_interval())=>{}
                    _=state.wake.notified()=>{}
                }
                if !matches!(
                    timeout(
                        super::CONTROL_WAIT,
                        poll(&mut self.channel, &state, self.kind)
                    )
                    .await,
                    Ok(Ok(()))
                ) {
                    break;
                }
            }
        };
        tokio::select! {
            _=state.stop.notified()=>{},
            _=media(self.endpoint, requests)=>{},
            _=control=>{},
        }
    }
}

#[derive(Clone, Copy)]
struct Media {
    id: u32,
    bytes: u64,
}
pub(super) struct ReadRequest {
    media: Media,
    position: u64,
    reply: sync::SyncSender<Result<Bytes>>,
    cancelled: tokio::sync::oneshot::Receiver<()>,
}

// At most one range ahead per decoder. Dropping this handle interrupts an
// obsolete read when the user seeks or switches to a different shared file.
struct PendingRead {
    position: u64,
    receive: sync::Receiver<Result<Bytes>>,
    _lifetime: tokio::sync::oneshot::Sender<()>,
}

type Connection = http1::SendRequest<Empty<Bytes>>;

async fn request(
    endpoint: &Endpoint,
    link: &mut Option<Connection>,
    media: Media,
    pos: u64,
) -> Result<Bytes> {
    let size = media.bytes;
    let n = (size.checked_sub(pos).ok_or_else(invalid)?).min(BATCH as u64);
    if n == 0 {
        return Err(invalid());
    }
    if link.is_none() {
        *link = Some(endpoint.connection().await?);
    }
    let end = pos + n - 1;
    let path = match media.id {
        0 => "/video".to_owned(),
        id => format!("/media/{id}"),
    };
    let req = Request::get(path)
        .header(header::HOST, auth::SERVER)
        .header(header::RANGE, format!("bytes={pos}-{end}"))
        .body(Empty::new())
        .map_err(|_| invalid())?;
    let response = link
        .as_mut()
        .ok_or_else(closed)?
        .send_request(req)
        .await
        .map_err(|_| closed())?;
    if response.status() != StatusCode::PARTIAL_CONTENT
        || response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
            != Some(n)
        || response
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            != Some(format!("bytes {pos}-{end}/{size}").as_str())
    {
        return Err(invalid());
    }
    let data = Limited::new(response.into_body(), n as usize)
        .collect()
        .await
        .map_err(|_| invalid())?
        .to_bytes();
    if data.len() != n as usize {
        return Err(invalid());
    }
    Ok(data)
}

async fn media(endpoint: Endpoint, mut requests: mpsc::Receiver<ReadRequest>) {
    let mut link = None;
    'requests: while let Some(mut work) = requests.recv().await {
        if !matches!(
            work.cancelled.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ) {
            continue;
        }
        // An established, authenticated control channel outlives a transient
        // range failure. Retry the same offset with bounded backoff. A seek,
        // Stop or revocation cancels the wait and drops the partial response.
        let mut attempts = [6, 10, 15, 22].into_iter();
        let outcome = loop {
            let Some(seconds) = attempts.next() else {
                break Err(closed());
            };
            let limit = std::time::Duration::from_secs(seconds);
            let response = tokio::select! {
                _ = &mut work.cancelled => {
                    // A partially consumed HTTP/1 response must not be reused.
                    link = None;
                    continue 'requests;
                }
                result = timeout(limit, request(&endpoint, &mut link, work.media, work.position)) => result,
            };
            match response {
                Ok(Ok(data)) => break Ok(data),
                result => {
                    link = None;
                    if let Ok(Err(error)) = result
                        && error.kind() == std::io::ErrorKind::InvalidData
                    {
                        break Err(error);
                    }
                    if attempts.len() > 0 {
                        let delay =
                            std::time::Duration::from_millis(180 * (4 - attempts.len()) as u64);
                        tokio::select! {
                            _=&mut work.cancelled=>continue 'requests,
                            _=sleep(delay)=>{}
                        }
                    }
                }
            }
        };
        let _ = work.reply.send(outcome);
    }
}

pub struct Stream {
    state: Arc<Shared>,
    requests: mpsc::Sender<ReadRequest>,
    media: Media,
    cache: Bytes,
    base: u64,
    ahead: Option<PendingRead>,
}
impl Stream {
    pub(super) fn new(
        state: Arc<Shared>,
        requests: mpsc::Sender<ReadRequest>,
        id: u32,
        bytes: u64,
    ) -> Self {
        Self {
            state,
            requests,
            media: Media { id, bytes },
            cache: Bytes::new(),
            base: 0,
            ahead: None,
        }
    }
    pub fn size(&self) -> u64 {
        self.media.bytes
    }
    fn enqueue(&self, position: u64) -> Result<PendingRead> {
        let (reply, receive) = sync::sync_channel(1);
        let (lifetime, cancelled) = tokio::sync::oneshot::channel();
        self.requests
            .try_send(ReadRequest {
                media: self.media,
                position,
                reply,
                cancelled,
            })
            .map_err(|_| closed())?;
        Ok(PendingRead {
            position,
            receive,
            _lifetime: lifetime,
        })
    }
    pub fn read_at(&mut self, pos: u64, out: &mut [u8]) -> Result<usize> {
        if !self.state.has_media(self.media.id) {
            self.ahead = None;
            return Err(closed());
        }
        if pos >= self.media.bytes || out.is_empty() {
            return Ok(0);
        }
        if pos < self.base || pos >= self.base + self.cache.len() as u64 {
            self.cache = Bytes::new();
            let pending = self
                .ahead
                .take()
                .filter(|p| pos >= p.position && pos - p.position < BATCH as u64);
            let speculative = pending.is_some();
            let read = match pending {
                Some(p) => p,
                None => self.enqueue(pos)?,
            };
            self.base = read.position;
            let data = read.receive.recv_timeout(TIMEOUT * 10);
            drop(read);
            self.cache = match data {
                Ok(Ok(bytes)) => bytes,
                // A connection may have expired while the video was paused.
                // A failed speculative request must not poison a real read.
                _ if speculative && self.state.has_media(self.media.id) => {
                    self.base = pos;
                    self.enqueue(pos)?
                        .receive
                        .recv_timeout(TIMEOUT * 10)
                        .map_err(|_| closed())??
                }
                Ok(Err(e)) => return Err(e),
                Err(_) => return Err(closed()),
            };
        }
        if !self.state.has_media(self.media.id) {
            return Err(closed());
        }
        let data = &self.cache[(pos - self.base) as usize..];
        let n = data.len().min(out.len());
        out[..n].copy_from_slice(&data[..n]);
        // Overlap the next transfer with decoding. Do not prefetch for a small
        // metadata probe or fill the shared queue ahead of an interactive seek.
        let end = self.base + self.cache.len() as u64;
        if self.ahead.is_none()
            && pos - self.base + n as u64 >= (BATCH / 4) as u64
            && end < self.media.bytes
            && self.requests.capacity() > 1
        {
            self.ahead = self.enqueue(end).ok();
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::{Room, ServerFile};
    use std::io::Write;

    #[test]
    fn lookahead_is_bounded_and_cancelled_on_seek_and_revocation() {
        let bytes = (BATCH * 5) as u64;
        let state = Shared::new(
            Catalog::Party(Header {
                title: "Test".into(),
                audio_only: false,
                bytes,
            }),
            vec![],
        );
        let (tx, mut rx) = mpsc::channel(4);
        let mut stream = Stream::new(state.clone(), tx, 0, bytes);
        let worker = std::thread::spawn(move || {
            let first = rx.blocking_recv().unwrap();
            assert_eq!(first.position, 0);
            first.reply.send(Ok(Bytes::from(vec![11; BATCH]))).unwrap();
            let second = rx.blocking_recv().unwrap();
            assert_eq!(second.position, BATCH as u64);
            second.reply.send(Ok(Bytes::from(vec![22; BATCH]))).unwrap();
            let mut obsolete = rx.blocking_recv().unwrap();
            assert_eq!(obsolete.position, (2 * BATCH) as u64);
            let seek = rx.blocking_recv().unwrap();
            assert!(matches!(
                obsolete.cancelled.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Closed)
            ));
            assert_eq!(seek.position, (3 * BATCH + 13) as u64);
            seek.reply.send(Ok(Bytes::from(vec![33; BATCH]))).unwrap();
            let last = rx.blocking_recv().unwrap();
            assert_eq!(last.position, (4 * BATCH + 13) as u64);
            assert!(last.cancelled.blocking_recv().is_err());
        });
        let mut output = vec![0; BATCH / 3];
        stream.read_at(0, &mut output[..32]).unwrap();
        assert!(stream.ahead.is_none());
        stream.read_at(32, &mut output).unwrap();
        assert!(stream.ahead.is_some());
        assert!(output.iter().all(|&b| b == 11));
        stream.read_at((BATCH + 7) as u64, &mut output).unwrap();
        assert!(output.iter().all(|&b| b == 22));
        stream
            .read_at((3 * BATCH + 13) as u64, &mut output)
            .unwrap();
        assert!(output.iter().all(|&b| b == 33));
        state
            .live
            .store(false, std::sync::atomic::Ordering::Release);
        assert!(
            stream
                .read_at((3 * BATCH + 20) as u64, &mut output)
                .is_err()
        );
        assert!(stream.ahead.is_none());
        worker.join().unwrap();
    }

    async fn get(
        link: &mut Connection,
        method: &str,
        path: &str,
        range: &str,
    ) -> (StatusCode, Bytes) {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header(header::HOST, auth::SERVER)
            .header(header::RANGE, range)
            .body(Empty::new())
            .unwrap();
        let response = link.send_request(req).await.unwrap();
        let status = response.status();
        let body = response.into_body().collect().await.unwrap().to_bytes();
        (status, body)
    }

    #[tokio::test(flavor = "current_thread")]
    async fn loopback_server_requires_pinned_tls_live_heartbeat_and_canonical_ids() {
        let mut file = tempfile::tempfile().unwrap();
        file.write_all(b"0123456789").unwrap();
        let host = Room::loopback_server(vec![ServerFile {
            file,
            title: "Clip".into(),
            folder: "Movies".into(),
            audio_only: false,
        }])
        .unwrap();
        let socket = host.test_endpoint().unwrap();
        let pin = Zeroizing::new(host.status()["code"].as_str().unwrap().to_owned());
        let mut tcp = TcpStream::connect(socket).await.unwrap();
        let id = auth::Identity::new().unwrap();
        let cert = auth::connect(Kind::Server, &mut tcp, pin, &id)
            .await
            .unwrap();
        drop(tcp);
        let endpoint = Endpoint {
            socket,
            connector: TlsConnector::from(id.client(&cert).unwrap()),
            cert: cert.clone(),
        };
        let stranger = Endpoint {
            socket,
            connector: TlsConnector::from(auth::Identity::new().unwrap().client(&cert).unwrap()),
            cert,
        };
        assert!(stranger.channel(Kind::Server).await.is_err());
        assert!(endpoint.channel(Kind::Party).await.is_err());
        let mut link = endpoint.connection().await.unwrap();
        let (status, body) = get(&mut link, "GET", "/media/1", "bytes=1-3").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.is_empty());
        let mut channel = endpoint.channel(Kind::Server).await.unwrap();
        let catalog = read_catalog(&mut channel, Kind::Server).await.unwrap();
        assert_eq!(catalog.entry(1).unwrap().1.bytes, 10);
        poll(
            &mut channel,
            &Shared::new(catalog, Vec::new()),
            Kind::Server,
        )
        .await
        .unwrap();
        let (status, body) = get(&mut link, "GET", "/media/1", "bytes=1-3").await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body.as_ref(), b"123");
        for path in [
            "/video",
            "/media/0",
            "/media/2",
            "/media/129",
            "/media/4294967296",
            "/media/+1",
            "/media/01",
            "/media/%31",
            "/media/1?path=anything",
            "/media/..",
            "/media/../1",
            "/media/1/subtitle",
        ] {
            let (status, body) = get(&mut link, "GET", path, "bytes=0-").await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert!(body.is_empty());
        }
        for verb in ["PUT", "POST", "DELETE"] {
            assert_eq!(
                get(&mut link, verb, "/media/1", "bytes=0-").await.0,
                StatusCode::METHOD_NOT_ALLOWED
            );
        }
        for range in ["bytes=10-", "bytes=2-1", "bytes=1-3,4-5"] {
            assert_eq!(
                get(&mut link, "GET", "/media/1", range).await.0,
                StatusCode::RANGE_NOT_SATISFIABLE
            );
        }
        // The server rejects clock traffic. Even a previously established
        // mutual TLS range connection loses access as soon as control ends.
        channel.send(Message::Text("clock".into())).await.unwrap();
        assert!(!matches!(
            timeout(TIMEOUT, channel.next()).await.unwrap(),
            Some(Ok(Message::Text(_)))
        ));
        assert_eq!(host.members(), 0);
        let (status, body) = get(&mut link, "GET", "/media/1", "bytes=1-3").await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.is_empty());
        assert!(endpoint.channel(Kind::Server).await.is_err());
    }
}
