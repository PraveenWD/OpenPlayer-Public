//! All video URLs and default torrent sessions use the chosen
//! HTTPS proxy locally and send the destination host inside a TLS tunnel.
//! A fresh user gesture grants a single exception to torrent peer discovery
//! and peer TCP or µTP only. It can never authorize HTTP media or web seed requests.
use super::{Network, bad, http, tracker::Tracker};
use crate::Catalog;
use data_encoding::BASE64;
use rustls::pki_types::ServerName;
use std::{
    io,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpStream, lookup_host},
    time::timeout,
};
use tokio_rustls::TlsConnector;
use url::Url;
use zeroize::Zeroizing;

const STORAGE: &str = "stream-proxy-v1";
pub const REQUIRED: &str = "Set up a trusted HTTPS proxy in Stream first.";
pub const UNAVAILABLE: &str = "Could not connect through the proxy. Check the proxy and source.";
static ROUTE: Mutex<(u64, Option<Arc<Proxy>>)> = Mutex::new((0, None));

pub(super) trait Transport: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Transport for T {}
pub(super) type Wire = Box<dyn Transport>;

struct Proxy {
    host: String,
    port: u16,
    auth: Option<Zeroizing<String>>,
}

impl Proxy {
    fn parse(address: &str, user: &str, pass: &str) -> Option<Self> {
        if address.is_empty()
            || address.len() > 500
            || address.contains(['\\', '@', '?', '#'])
            || address.chars().any(char::is_control)
            || user.len() > 256
            || pass.len() > 512
            || user.contains(':')
            || user.is_empty() && !pass.is_empty()
            || user.chars().chain(pass.chars()).any(char::is_control)
        {
            return None;
        }
        let url = Url::parse(address).ok()?;
        if url.scheme() != "https"
            || url.path() != "/"
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return None;
        }
        let uri = Tracker::parse(url.as_str().as_bytes())?.0;
        let host = uri.host()?.to_owned();
        let port = uri.port_u16().unwrap_or(443);
        if let Ok(ip) = host.parse()
            && !Network::Protected(0).permits(std::net::SocketAddrV4::new(ip, port))
        {
            return None;
        }
        let auth = if user.is_empty() {
            None
        } else {
            let pair = Zeroizing::new(format!("{user}:{pass}"));
            Some(Zeroizing::new(BASE64.encode(pair.as_bytes())))
        };
        Some(Self { host, port, auth })
    }
    async fn open(
        &self,
        net: Network,
        host: &str,
        port: u16,
        tls: TlsConnector,
    ) -> io::Result<Wire> {
        let domain = ServerName::try_from(self.host.clone()).map_err(|_| bad())?;
        // DNS and TCP are for the user's proxy alone. Never resolve 'host'.
        let candidates = lookup_host((self.host.as_str(), self.port)).await?;
        for addr in candidates
            .filter(|a| match a {
                SocketAddr::V4(ip) => net.permits(*ip),
                SocketAddr::V6(ip) => net.permits_v6(*ip),
            })
            .take(4)
        {
            let handshake = async {
                let socket = TcpStream::connect(addr).await?;
                socket.set_nodelay(true)?;
                tls.connect(domain.clone(), socket).await
            };
            if let Ok(Ok(mut socket)) = timeout(Duration::from_secs(4), handshake).await {
                // Credentials are sent after certificate and hostname verification.
                self.tunnel(&mut socket, host, port).await?;
                return Ok(Box::new(socket));
            }
        }
        Err(bad())
    }
    async fn tunnel(
        &self,
        wire: &mut (impl Transport + ?Sized),
        host: &str,
        port: u16,
    ) -> io::Result<()> {
        let mut request = Zeroizing::new(format!(
            "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n"
        ));
        if let Some(auth) = &self.auth {
            request.push_str("Proxy-Authorization: Basic ");
            request.push_str(auth);
            request.push_str("\r\n");
        }
        request.push_str("\r\n");
        wire.write_all(request.as_bytes()).await?;
        wire.flush().await?;
        // Do not consume the first bytes of the tunnel along with the head.
        let mut header = Vec::with_capacity(256);
        while header.len() < 8192 {
            header.push(wire.read_u8().await?);
            if header.ends_with(b"\r\n\r\n") {
                let line = header.split(|b| *b == b'\r').next().ok_or_else(bad)?;
                if line.starts_with(b"HTTP/1.1 200 ")
                    || line.starts_with(b"HTTP/1.0 200 ")
                    || line == b"HTTP/1.1 200"
                    || line == b"HTTP/1.0 200"
                {
                    return Ok(());
                }
                break;
            }
        }
        Err(bad())
    }
}

pub(super) fn current() -> Result<Network, &'static str> {
    let cfg = ROUTE.lock().map_err(|_| REQUIRED)?;
    cfg.1
        .as_ref()
        .map(|_| Network::Protected(cfg.0))
        .ok_or(REQUIRED)
}
pub fn proxy_ready() -> bool {
    current().is_ok()
}
fn install(value: Option<Proxy>) -> bool {
    let Ok(mut cfg) = ROUTE.lock() else {
        return false;
    };
    cfg.0 = cfg.0.wrapping_add(1);
    cfg.1 = value.map(Arc::new);
    true
}

pub fn restore_proxy(db: &Catalog, open: impl FnOnce(&[u8]) -> Option<Vec<u8>>) -> bool {
    super::access::restore(db);
    if proxy_ready() {
        return true;
    }
    let load = || -> Option<Proxy> {
        let saved = db.preferences(STORAGE).ok()?;
        if saved.is_empty() || saved.len() > 8192 {
            return None;
        }
        let raw = Zeroizing::new(open(&BASE64.decode(saved.as_bytes()).ok()?)?);
        let mut fields = std::str::from_utf8(&raw).ok()?.split('\0');
        if fields.next() != Some(STORAGE) {
            return None;
        }
        let proxy = Proxy::parse(fields.next()?, fields.next()?, fields.next()?)?;
        fields.next().is_none().then_some(proxy)
    };
    load().is_some_and(|p| install(Some(p)))
}
pub fn configure_proxy(
    db: &Catalog,
    address: &str,
    user: &str,
    pass: &str,
    seal: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
) -> Result<(), &'static str> {
    const INVALID: &str = "Enter an HTTPS proxy address and check the sign-in details.";
    const ERROR: &str = "Could not protect the proxy settings on this device.";
    if super::session::active().map_err(|_| ERROR)? {
        return Err("Close the stream first.");
    }
    if address.is_empty() && user.is_empty() && pass.is_empty() {
        if !install(None) {
            return Err(ERROR);
        }
        db.put_preferences(STORAGE, "").map_err(|_| ERROR)?;
        return Ok(());
    }
    let proxy = Proxy::parse(address, user, pass).ok_or(INVALID)?;
    let raw = Zeroizing::new(format!("{STORAGE}\0{address}\0{user}\0{pass}").into_bytes());
    let encoded = BASE64.encode(&seal(&raw).ok_or(ERROR)?);
    db.put_preferences(STORAGE, &encoded).map_err(|_| ERROR)?;
    if !install(Some(proxy)) {
        return Err(ERROR);
    }
    Ok(())
}

async fn via_proxy(net: Network, key: u64, host: &str, port: u16) -> io::Result<Wire> {
    let route = {
        let cfg = ROUTE.lock().map_err(|_| bad())?;
        if cfg.0 != key {
            return Err(bad());
        }
        cfg.1.clone().ok_or_else(bad)?
    };
    route
        .open(net, host, port, TlsConnector::from(http::tls_config()?))
        .await
}

// Tracker responses contain literal socket addresses, never a DNS name.
// Validate the address before either path and bracket IPv6 for CONNECT.
pub(super) async fn peer_socket(net: Network, addr: SocketAddr) -> io::Result<Wire> {
    if !net.permits_peer(addr) {
        return Err(bad());
    }
    if let Network::Protected(key) = net {
        let host = match addr {
            SocketAddr::V4(ip) => ip.ip().to_string(),
            SocketAddr::V6(ip) => format!("[{}]", ip.ip()),
        };
        return via_proxy(net, key, &host, addr.port()).await;
    }
    let wire = timeout(Duration::from_secs(3), TcpStream::connect(addr))
        .await
        .map_err(|_| bad())??;
    wire.set_nodelay(true)?;
    Ok(Box::new(wire))
}

pub(super) async fn socket(net: Network, host: &str, port: u16) -> io::Result<Wire> {
    if port == 0
        || host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.'))
    {
        return Err(bad());
    }
    let ip = host.parse::<std::net::Ipv4Addr>().ok();
    if let Some(ip) = ip {
        if !net.permits(std::net::SocketAddrV4::new(ip, port)) {
            return Err(bad());
        }
    } else if !host.contains('.')
        || host.split('.').any(|s| s.is_empty() || s.len() > 63)
        || host
            .rsplit('.')
            .next()
            .is_none_or(|s| !s.bytes().any(|c| c.is_ascii_alphabetic()))
        || [
            ".internal",
            ".home",
            ".local",
            ".localhost",
            ".arpa",
            ".onion",
        ]
        .iter()
        .any(|s| host.to_ascii_lowercase().ends_with(s))
    {
        return Err(bad());
    }
    match net {
        Network::Protected(key) => via_proxy(net, key, host, port).await,
        Network::TorrentOnce => {
            for addr in lookup_host((host, port))
                .await?
                .filter(|a| match a {
                    SocketAddr::V4(ip) => net.permits(*ip),
                    SocketAddr::V6(ip) => net.permits_v6(*ip),
                })
                .take(4)
            {
                if let Ok(Ok(wire)) =
                    timeout(Duration::from_secs(3), TcpStream::connect(addr)).await
                {
                    wire.set_nodelay(true)?;
                    return Ok(Box::new(wire));
                }
            }
            Err(bad())
        }
        #[cfg(any(test, all(debug_assertions, feature = "session-tests")))]
        Network::Loopback => {
            let ip = ip.filter(|ip| ip.is_loopback()).ok_or_else(bad)?;
            let wire = TcpStream::connect((ip, port)).await?;
            wire.set_nodelay(true)?;
            Ok(Box::new(wire))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::tracker::Tracker;

    #[test]
    fn accepts_only_an_explicit_https_endpoint() {
        for input in [
            "http://proxy.example",
            "https://example@proxy.example/",
            "https://:example@proxy.example/",
            "https://proxy.example/pac",
            "https://proxy.example/?token=token",
            "https://127.0.0.1",
            "https://proxy.local",
            "https://[::1]",
        ] {
            assert!(Proxy::parse(input, "", "").is_none())
        }
        assert!(Proxy::parse("https://proxy.example:8443", "user", "pass").is_some());
        assert!(Proxy::parse("https://proxy.example:8443", "", "pass").is_none());
        assert!(Proxy::parse("https://proxy.example:8443", "a\nb", "").is_none());
        assert!(Tracker::parse(b"https://name@video.example").is_none());
    }

    #[test]
    fn a_missing_profile_cannot_contact_a_destination_or_use_stale_tunnels() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            for host in [
                "media.example",
                "127.0.0.1",
                "localhost",
                "localhost.",
                "docs.local",
                "127.1",
                "127.0.0.1\r\nX: bad",
            ] {
                assert!(
                    socket(Network::Protected(u64::MAX), host, 443)
                        .await
                        .is_err()
                );
            }
        });
        let net = Network::Protected(1);
        for addr in [
            "[::1]:443",
            "[fc00::1]:443",
            "[fe80::1]:443",
            "[2001:db8::1]:443",
            "[::ffff:127.0.0.1]:443",
        ] {
            assert!(!net.permits_v6(addr.parse().unwrap()))
        }
    }

    #[test]
    fn verifies_the_proxy_before_sending_a_connect_request() {
        use rustls::{RootCertStore, ServerConfig, pki_types::PrivatePkcs8KeyDer};
        use tokio_rustls::TlsAcceptor;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let address = listener.local_addr().unwrap();
            let key = rcgen::KeyPair::generate().unwrap();
            let params = rcgen::CertificateParams::new(vec![address.ip().to_string()]).unwrap();
            let cert = params.self_signed(&key).unwrap().der().clone();
            let mut roots = RootCertStore::empty();
            roots.add(cert.clone()).unwrap();
            #[allow(deprecated, reason = "Use the same provider as the player")]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let server = ServerConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(
                    vec![cert],
                    PrivatePkcs8KeyDer::from(key.serialize_der()).into(),
                )
                .unwrap();
            let conf = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_root_certificates(roots)
                .with_no_client_auth();
            let accept = TlsAcceptor::from(Arc::new(server));
            let job = tokio::spawn(async move {
                let (tcp, _) = listener.accept().await.unwrap();
                assert!(accept.accept(tcp).await.is_err());
                let (tcp, _) = listener.accept().await.unwrap();
                let mut wire = accept.accept(tcp).await.unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") && head.len() < 512 {
                    head.push(wire.read_u8().await.unwrap());
                }
                assert!(head.starts_with(b"CONNECT destination.invalid:443 HTTP/1.1\r\n"));
                wire.write_all(b"HTTP/1.1 200 OK\r\n\r\nvideo")
                    .await
                    .unwrap();
                wire.flush().await.unwrap();
            });
            let route = Proxy {
                host: address.ip().to_string(),
                port: address.port(),
                auth: None,
            };
            // The regular trust store must reject a locally generated certificate.
            let denied = route
                .open(
                    Network::Loopback,
                    "destination.invalid",
                    443,
                    TlsConnector::from(http::tls_config().unwrap()),
                )
                .await;
            assert!(denied.is_err());
            let mut ok = route
                .open(
                    Network::Loopback,
                    "destination.invalid",
                    443,
                    TlsConnector::from(Arc::new(conf)),
                )
                .await
                .unwrap();
            let mut buf = [0; 5];
            ok.read_exact(&mut buf).await.unwrap();
            assert_eq!(&buf, b"video");
            job.await.unwrap();
        });
    }

    #[test]
    fn a_rejected_tunnel_never_accepts_a_redirect_or_exposes_a_url() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let gateway = Proxy::parse("https://proxy.example", "user", "pass").unwrap();
            for status in [
                "200 OK",
                "407 Proxy Authentication Required",
                "302 Found",
                "2000 Invalid",
            ] {
                let (mut client, mut server) = tokio::io::duplex(1024);
                let respond = async {
                    let mut head = Vec::new();
                    while !head.ends_with(b"\r\n\r\n") {
                        head.push(server.read_u8().await.unwrap());
                    }
                    let header = String::from_utf8(head).unwrap();
                    assert!(header.starts_with(
                        "CONNECT media.example:443 HTTP/1.1\r\nHost: media.example:443\r\n"
                    ));
                    assert!(header.contains("Proxy-Authorization: Basic "));
                    assert!(
                        !header.contains("pass")
                            && !header.contains("user")
                            && !header.contains("Forwarded")
                    );
                    server
                        .write_all(format!("HTTP/1.1 {status}\r\n\r\nVIDEO").as_bytes())
                        .await
                        .unwrap();
                };
                let (result, ()) =
                    tokio::join!(gateway.tunnel(&mut client, "media.example", 443), respond);
                assert_eq!(result.is_ok(), status == "200 OK");
                if result.is_ok() {
                    let mut buf = [0; 5];
                    client.read_exact(&mut buf).await.unwrap();
                    assert_eq!(&buf, b"VIDEO");
                }
            }
        });
    }
}
