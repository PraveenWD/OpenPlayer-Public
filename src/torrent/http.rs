//! One tunneled connection per worker. Never reuse across origins or proxy
//! changes. No cookies or ambient authentication.
use super::{Network, bad};
use bytes::Bytes;
use http_body_util::{BodyExt, Empty};
use hyper::{Request, Response, Uri, body::Incoming, client::conn::http1, header};
use hyper_util::rt::TokioIo;
use rustls::{ClientConfig, RootCertStore, pki_types::ServerName};
use std::{
    io,
    sync::{Arc, OnceLock},
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    task::JoinHandle,
};
use tokio_rustls::TlsConnector;

type Sender = http1::SendRequest<Empty<Bytes>>;

struct Connection {
    origin: Uri,
    net: Network,
    sender: Sender,
    task: JoinHandle<()>,
}
impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Default)]
pub(super) struct Client(Option<Connection>);

impl Client {
    pub async fn get(
        &mut self,
        uri: &Uri,
        mut request: Request<Empty<Bytes>>,
        net: Network,
    ) -> io::Result<Response<Incoming>> {
        if !matches!(uri.scheme_str(), Some("http" | "https")) {
            return Err(bad());
        }
        request.headers_mut().insert(
            header::USER_AGENT,
            header::HeaderValue::from_static(concat!("OpenPlayer/", env!("CARGO_PKG_VERSION"))),
        );
        if let Some(conn) = self.0.as_mut()
            && conn.net == net
            && conn.origin.scheme() == uri.scheme()
            && conn.origin.authority() == uri.authority()
            && conn.sender.ready().await.is_ok()
        {
            // A server can close an idle keep-alive socket at any time.
            // Only idempotent GETs are ever submitted by this client.
            if let Ok(reply) = conn.sender.send_request(request.clone()).await {
                return Ok(reply);
            }
        }
        self.0 = None;
        let mut conn = connect(uri, net).await?;
        let reply = conn.sender.send_request(request).await.map_err(|_| bad())?;
        self.0 = Some(conn);
        Ok(reply)
    }
}

pub(super) fn tls_config() -> io::Result<Arc<ClientConfig>> {
    static TLS: OnceLock<Arc<ClientConfig>> = OnceLock::new();
    if let Some(config) = TLS.get() {
        return Ok(config.clone());
    }
    let roots = RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(
        deprecated,
        reason = "Use the same ring backend as the native LAN transport"
    )]
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(|_| bad())?
            .with_root_certificates(roots)
            .with_no_client_auth();
    Ok(TLS.get_or_init(|| Arc::new(config)).clone())
}

async fn connect(uri: &Uri, net: Network) -> io::Result<Connection> {
    let host = uri.host().ok_or_else(bad)?;
    let tls = uri.scheme_str() == Some("https");
    let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
    let socket = super::proxy::socket(net, host, port).await?;
    if tls {
        let name = ServerName::try_from(host.to_owned()).map_err(|_| bad())?;
        let secure = TlsConnector::from(tls_config()?)
            .connect(name, socket)
            .await?;
        start(secure, uri, net).await
    } else {
        start(socket, uri, net).await
    }
}
async fn start<T: AsyncRead + AsyncWrite + Send + Unpin + 'static>(
    io: T,
    uri: &Uri,
    net: Network,
) -> io::Result<Connection> {
    let (sender, connection) = http1::Builder::new()
        .max_buf_size(64 * 1024)
        .handshake(TokioIo::new(io))
        .await
        .map_err(|_| bad())?;
    let task = tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(Connection {
        origin: uri.clone(),
        net,
        sender,
        task,
    })
}

pub(super) async fn collect(mut body: Incoming, limit: usize) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(frame) = body.frame().await {
        if let Ok(data) = frame.map_err(|_| bad())?.into_data() {
            if data.len() > limit - out.len() {
                return Err(bad());
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}
