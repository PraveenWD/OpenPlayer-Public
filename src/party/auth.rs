//! One-time pairing. A short code is used only in OPAQUE, never as a TLS
//! key. Noise authenticates the exchange of the two in-memory certificates
//! under the resulting high-entropy session key. Media uses mutual TLS.
use super::{Kind, Result, closed, invalid};
use ed25519_dalek::{SigningKey, pkcs8::EncodePrivateKey};
use opaque_ke::{
    CipherSuite, ClientLogin, ClientLoginFinishParameters, ClientRegistration,
    ClientRegistrationFinishParameters, CredentialFinalization, CredentialRequest,
    CredentialResponse, ServerLogin, ServerLoginParameters, ServerRegistration, ServerSetup,
    argon2::Argon2,
};
use rand::{Rng, rngs::OsRng};
use rcgen::{CertificateParams, KeyPair, PKCS_ED25519};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    crypto::ring,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer},
    server::WebPkiClientVerifier,
};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};
use zeroize::{Zeroize, Zeroizing};

pub(super) const SERVER: &str = "open-player.local";
// Reject an accidental cross-mode connection before spending a PIN attempt.
// Also authenticate the mode in both handshakes, independently of discovery
// and the cleartext prefix. Keep the original party transcript unchanged.
impl Kind {
    fn pairing_prefix(self) -> &'static [u8; 4] {
        match self {
            Self::Party => b"OPP2",
            Self::Server => b"OPS2",
        }
    }
    fn purpose(self) -> &'static [u8] {
        match self {
            Self::Party => b"open-player/room/pair/v2",
            Self::Server => b"open-player/server/pair/v2",
        }
    }
}
const CODE_LIFE: Duration = Duration::from_secs(300);
const MAX_TRIES: u8 = 5;
const MAX_PACKET: usize = 2048;

pub(super) struct Codes(Mutex<Slot>);
struct Slot {
    pin: Option<Arc<Zeroizing<String>>>,
    issued: Instant,
    tries: u8,
    changed: bool,
}

impl Slot {
    fn expire(&mut self) {
        if self.issued.elapsed() >= CODE_LIFE && self.pin.take().is_some() {
            self.changed = true;
        }
    }

    fn fresh() -> Self {
        let value = OsRng.gen_range(0..100_000_000u32);
        Self {
            pin: Some(Arc::new(Zeroizing::new(format!("{value:08}")))),
            issued: Instant::now(),
            tries: 0,
            changed: true,
        }
    }
}

impl Codes {
    pub fn new() -> Self {
        Self(Mutex::new(Slot::fresh()))
    }
    pub fn renew(&self) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Slot::fresh();
        }
    }
    pub fn cancel(&self) -> Result<()> {
        // In-flight attempts retain the old Arc. Removing it makes the
        // identity check in consume() fail, even after the next renewal.
        let mut slot = self.0.lock().map_err(|_| closed())?;
        if slot.pin.take().is_some() {
            slot.changed = true;
        }
        Ok(())
    }
    pub fn changed(&self) -> bool {
        self.0.lock().is_ok_and(|mut slot| {
            slot.expire();
            std::mem::take(&mut slot.changed)
        })
    }
    pub fn current(&self) -> Option<Arc<Zeroizing<String>>> {
        let mut slot = self.0.lock().ok()?;
        slot.expire();
        slot.pin.clone()
    }
    fn attempt(&self) -> Result<Attempt<'_>> {
        let mut slot = self.0.lock().map_err(|_| closed())?;
        slot.expire();
        let pin = slot.pin.clone().ok_or_else(invalid)?;
        if slot.tries >= MAX_TRIES {
            return Err(invalid());
        }
        slot.tries += 1;
        Ok(Attempt {
            codes: self,
            pin,
            at_limit: slot.tries == MAX_TRIES,
        })
    }
}

struct Attempt<'a> {
    codes: &'a Codes,
    pin: Arc<Zeroizing<String>>,
    at_limit: bool,
}
impl Attempt<'_> {
    fn consume(&self) -> Result<()> {
        let mut slot = self.codes.0.lock().map_err(|_| closed())?;
        slot.expire();
        if !slot.pin.as_ref().is_some_and(|p| Arc::ptr_eq(p, &self.pin)) {
            return Err(invalid());
        }
        slot.pin = None;
        slot.changed = true;
        Ok(())
    }
}
impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if self.at_limit {
            let _ = self.consume();
        }
    }
}

type Cert = CertificateDer<'static>;
pub(super) struct Identity {
    pub cert: Cert,
    key: Zeroizing<Vec<u8>>,
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    // This protocol selects classical X25519 on every supported ABI.
    // Keep the small ring backend shared with certificate generation.
    #[allow(
        deprecated,
        reason = "rustls deprecates this provider for lack of post-quantum groups"
    )]
    let mut provider = ring::default_provider();
    provider.cipher_suites = vec![ring::cipher_suite::TLS13_CHACHA20_POLY1305_SHA256];
    provider.kx_groups = vec![ring::kx_group::X25519];
    Arc::new(provider)
}

impl Identity {
    pub fn new() -> Result<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut seed[..]).map_err(|_| closed())?;
        let signing = SigningKey::from_bytes(&seed);
        let der = signing.to_pkcs8_der().map_err(|_| invalid())?;
        let kp = KeyPair::from_pkcs8_der_and_sign_algo(
            &PrivatePkcs8KeyDer::from(der.as_bytes()),
            &PKCS_ED25519,
        )
        .map_err(|_| invalid())?;
        let params = CertificateParams::new(vec![SERVER.into()]).map_err(|_| invalid())?;
        let cert = params
            .self_signed(&kp)
            .map_err(|_| invalid())?
            .der()
            .clone();
        Ok(Self {
            cert,
            key: Zeroizing::new(der.as_bytes().to_vec()),
        })
    }
    fn private(&self) -> PrivateKeyDer<'static> {
        PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key.to_vec()))
    }
    pub fn server(&self, clients: impl Iterator<Item = Cert>) -> Result<Arc<ServerConfig>> {
        let mut trusted = RootCertStore::empty();
        for client in clients {
            trusted.add(client).map_err(|_| invalid())?;
        }
        let verify = WebPkiClientVerifier::builder_with_provider(Arc::new(trusted), provider())
            .build()
            .map_err(|_| invalid())?;
        let mut config = ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| invalid())?
            .with_client_cert_verifier(verify)
            .with_single_cert(vec![self.cert.clone()], self.private())
            .map_err(|_| invalid())?;
        config.send_tls13_tickets = 0;
        Ok(Arc::new(config))
    }
    pub fn client(&self, server: &Cert) -> Result<Arc<ClientConfig>> {
        let mut roots = RootCertStore::empty();
        roots.add(server.clone()).map_err(|_| invalid())?;
        let mut config = ClientConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| invalid())?
            .with_root_certificates(roots)
            .with_client_auth_cert(vec![self.cert.clone()], self.private())
            .map_err(|_| invalid())?;
        config.resumption = rustls::client::Resumption::disabled();
        Ok(Arc::new(config))
    }
}

struct Suite;
impl CipherSuite for Suite {
    type OprfCs = opaque_ke::Ristretto255;
    type KeyExchange = opaque_ke::TripleDh<opaque_ke::Ristretto255, sha2::Sha512>;
    type Ksf = Argon2<'static>;
}

async fn send(tcp: &mut TcpStream, body: &[u8]) -> Result<()> {
    if body.is_empty() || body.len() > MAX_PACKET {
        return Err(invalid());
    }
    tcp.write_u16(body.len() as u16).await?;
    tcp.write_all(body).await
}
async fn receive(tcp: &mut TcpStream) -> Result<Vec<u8>> {
    let n = tcp.read_u16().await? as usize;
    if n == 0 || n > MAX_PACKET {
        return Err(invalid());
    }
    let mut data = vec![0; n];
    tcp.read_exact(&mut data).await?;
    Ok(data)
}

fn options(kind: Kind) -> ServerLoginParameters<'static, 'static> {
    ServerLoginParameters {
        context: Some(kind.purpose()),
        ..Default::default()
    }
}

// Registration stays inside this host process. The password file is never
// sent, persisted or reused. Stretching runs on a bounded blocking worker.
fn challenge(kind: Kind, pin: &str, request: &[u8]) -> Result<(ServerLogin<Suite>, Vec<u8>)> {
    let request = CredentialRequest::<Suite>::deserialize(request).map_err(|_| invalid())?;
    let mut rng = OsRng;
    let setup = ServerSetup::<Suite>::new(&mut rng);
    let start =
        ClientRegistration::<Suite>::start(&mut rng, pin.as_bytes()).map_err(|_| invalid())?;
    let challenge =
        ServerRegistration::start(&setup, start.message, kind.purpose()).map_err(|_| invalid())?;
    let mut proof = start
        .state
        .finish(
            &mut rng,
            pin.as_bytes(),
            challenge.message,
            ClientRegistrationFinishParameters::default(),
        )
        .map_err(|_| invalid())?;
    proof.export_key.as_mut_slice().zeroize();
    let account = ServerRegistration::finish(proof.message);
    let login = ServerLogin::start(
        &mut rng,
        &setup,
        Some(account),
        request,
        kind.purpose(),
        options(kind),
    )
    .map_err(|_| invalid())?;
    Ok((login.state, login.message.serialize().to_vec()))
}

// Only fresh OPAQUE session keys enter Noise. No short code, certificate,
// host address, media title or file data is sent as an mDNS property.
fn handshake(kind: Kind, key: &mut [u8], guest: bool) -> Result<snow::HandshakeState> {
    let psk: &[u8; 32] = key
        .get(..32)
        .ok_or_else(invalid)?
        .try_into()
        .map_err(|_| invalid())?;
    let builder = snow::Builder::new(
        "Noise_NNpsk0_25519_ChaChaPoly_SHA256"
            .parse()
            .map_err(|_| invalid())?,
    )
    .prologue(kind.purpose())
    .map_err(|_| invalid())?
    .psk(0, psk)
    .map_err(|_| invalid())?;
    let result = if guest {
        builder.build_initiator()
    } else {
        builder.build_responder()
    };
    key.zeroize();
    result.map_err(|_| invalid())
}

fn encrypt(state: &mut snow::HandshakeState, cert: &Cert) -> Result<Vec<u8>> {
    let mut out = vec![0; MAX_PACKET];
    let length = state
        .write_message(cert.as_ref(), &mut out)
        .map_err(|_| invalid())?;
    out.truncate(length);
    Ok(out)
}
fn decrypt(state: &mut snow::HandshakeState, packet: &[u8]) -> Result<Cert> {
    let mut cert = vec![0; MAX_PACKET];
    let length = state
        .read_message(packet, &mut cert)
        .map_err(|_| invalid())?;
    cert.truncate(length);
    let cert = Cert::from(cert);
    // Parse before allowing this certificate to occupy a peer slot.
    RootCertStore::empty()
        .add(cert.clone())
        .map_err(|_| invalid())?;
    Ok(cert)
}

/// The caller installs client trust before sending the final encrypted response.
pub(super) async fn accept(
    kind: Kind,
    tcp: &mut TcpStream,
    codes: &Codes,
    id: &Identity,
) -> Result<(Cert, Vec<u8>)> {
    let mut tag = [0; 4];
    tcp.read_exact(&mut tag).await?;
    if &tag != kind.pairing_prefix() {
        return Err(invalid());
    }
    let request = receive(tcp).await?;
    let attempt = codes.attempt()?;
    let pin = attempt.pin.clone();
    let (state, response) = tokio::task::spawn_blocking(move || challenge(kind, &pin, &request))
        .await
        .map_err(|_| closed())??;
    send(tcp, &response).await?;
    let response = receive(tcp).await?;
    let mut result = state
        .finish(
            CredentialFinalization::deserialize(&response).map_err(|_| invalid())?,
            options(kind),
        )
        .map_err(|_| invalid())?;
    let mut hs = handshake(kind, result.session_key.as_mut_slice(), false)?;
    let cert = decrypt(&mut hs, &receive(tcp).await?)?;
    let reply = encrypt(&mut hs, &id.cert)?;
    attempt.consume()?;
    Ok((cert, reply))
}

pub(super) async fn finish(tcp: &mut TcpStream, reply: &[u8]) -> Result<()> {
    send(tcp, reply).await
}

pub(super) async fn connect(
    kind: Kind,
    tcp: &mut TcpStream,
    code: Zeroizing<String>,
    id: &Identity,
) -> Result<Cert> {
    let login = ClientLogin::<Suite>::start(&mut OsRng, code.as_bytes()).map_err(|_| invalid())?;
    tcp.write_all(kind.pairing_prefix()).await?;
    send(tcp, &login.message.serialize()).await?;
    let reply = receive(tcp).await?;
    let (mut hs, proof) = tokio::task::spawn_blocking(move || {
        let mut result = login
            .state
            .finish(
                &mut OsRng,
                code.as_bytes(),
                CredentialResponse::deserialize(&reply).map_err(|_| invalid())?,
                ClientLoginFinishParameters {
                    context: Some(kind.purpose()),
                    ..Default::default()
                },
            )
            .map_err(|_| invalid())?;
        result.export_key.as_mut_slice().zeroize();
        let hs = handshake(kind, result.session_key.as_mut_slice(), true)?;
        Ok::<_, std::io::Error>((hs, result.message.serialize().to_vec()))
    })
    .await
    .map_err(|_| closed())??;
    send(tcp, &proof).await?;
    send(tcp, &encrypt(&mut hs, &id.cert)?).await?;
    decrypt(&mut hs, &receive(tcp).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test(flavor = "current_thread")]
    async fn mutual_tls_requires_the_paired_client_certificate() {
        use rustls::pki_types::ServerName;
        use tokio::net::TcpListener;
        use tokio_rustls::{TlsAcceptor, TlsConnector};
        let server = Identity::new().unwrap();
        let allowed = Identity::new().unwrap();
        let stranger = Identity::new().unwrap();
        let accept = TlsAcceptor::from(server.server([allowed.cert.clone()].into_iter()).unwrap());
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let address = listener.local_addr().unwrap();
        for (identity, permitted) in [(&stranger, false), (&allowed, true)] {
            // Both clients know the genuine server certificate. Only one
            // client was authorized by the pairing exchange.
            let connector = TlsConnector::from(identity.client(&server.cert).unwrap());
            let host = async {
                let (socket, _) = listener.accept().await.unwrap();
                let Ok(mut tls) = accept.accept(socket).await else {
                    return false;
                };
                assert_eq!(
                    tls.get_ref().1.protocol_version(),
                    Some(rustls::ProtocolVersion::TLSv1_3)
                );
                assert_eq!(
                    tls.get_ref().1.negotiated_cipher_suite().unwrap().suite(),
                    rustls::CipherSuite::TLS13_CHACHA20_POLY1305_SHA256
                );
                tls.read_u8().await.is_ok_and(|n| n == 7)
            };
            let peer = async {
                let tcp = TcpStream::connect(address).await.unwrap();
                let Ok(mut tls) = connector
                    .connect(ServerName::try_from(SERVER).unwrap(), tcp)
                    .await
                else {
                    return;
                };
                let _ = tls.write_u8(7).await;
                let _ = tls.flush().await;
            };
            let (ok, ()) = tokio::join!(host, peer);
            assert_eq!(ok, permitted);
        }
    }

    #[test]
    fn cancelled_code_rejects_in_flight_attempts() {
        let codes = Codes::new();
        let pending = codes.attempt().unwrap();
        assert!(codes.changed());
        codes.cancel().unwrap();
        assert!(codes.current().is_none());
        assert!(codes.changed());
        assert!(codes.attempt().is_err());
        codes.renew();
        assert!(pending.consume().is_err());
        assert!(codes.attempt().unwrap().consume().is_ok());
    }
    #[test]
    fn code_use_expiry_lockout_and_renewal() {
        let codes = Codes::new();
        let old = codes.attempt().unwrap();
        codes.renew();
        assert!(old.consume().is_err());
        let step = codes.attempt().unwrap();
        assert!(step.consume().is_ok());
        assert!(step.consume().is_err());
        assert!(codes.attempt().is_err());
        codes.renew();
        for _ in 0..MAX_TRIES {
            drop(codes.attempt().unwrap())
        }
        assert!(codes.current().is_none());
        codes.renew();
        codes.0.lock().unwrap().issued = Instant::now() - CODE_LIFE;
        assert!(codes.attempt().is_err());
        assert!(codes.changed());
    }
}
