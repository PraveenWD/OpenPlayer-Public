//! Discovery publishes no titles, file details, or shared secrets. Optional,
//! unauthenticated Cast mode hints are cosmetic; pairing never reads them.
//! A short-lived cache maps opaque room IDs to addresses on the local subnet.
use super::{Kind, Result, allowed, closed, invalid};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    collections::BTreeMap,
    net::{Ipv4Addr, SocketAddrV4},
    sync::Mutex,
    time::{Duration, Instant},
};

const AGE: Duration = Duration::from_secs(300);
const WINDOW: Duration = Duration::from_millis(2400);

#[derive(Clone, Copy)]
pub(super) struct Network {
    pub ip: Ipv4Addr,
    mask: Ipv4Addr,
}
impl Network {
    pub fn local() -> Result<Self> {
        let mut choices = if_addrs::get_if_addrs()?
            .into_iter()
            .filter_map(|nic| {
                let if_addrs::IfAddr::V4(a) = nic.addr else {
                    return None;
                };
                if !a.ip.is_private() || a.netmask.is_unspecified() {
                    return None;
                }
                let n = nic.name.to_ascii_lowercase();
                let score = if n.contains("wi-fi") || n.starts_with("wl") || n == "en0" {
                    0
                } else if [
                    "virtual",
                    "vethernet",
                    "vpn",
                    "docker",
                    "tailscale",
                    "tunnel",
                    "wsl",
                ]
                .iter()
                .any(|name| n.contains(name))
                {
                    4
                } else if a.ip.octets()[0] == 192 {
                    1
                } else {
                    2
                };
                Some((
                    score,
                    Self {
                        ip: a.ip,
                        mask: a.netmask,
                    },
                ))
            })
            .collect::<Vec<_>>();
        choices.sort_by_key(|(score, _)| *score);
        choices
            .first()
            .map(|(_, network)| *network)
            .ok_or_else(|| std::io::Error::other("No local network"))
    }
    #[cfg(any(test, feature = "session-tests"))]
    pub fn loopback() -> Self {
        Self {
            ip: Ipv4Addr::LOCALHOST,
            mask: Ipv4Addr::BROADCAST,
        }
    }
    pub fn includes(&self, ip: Ipv4Addr) -> bool {
        allowed(ip)
            && (u32::from(ip) & u32::from(self.mask)) == (u32::from(self.ip) & u32::from(self.mask))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum CastMode {
    Audio,
    Video,
}

impl CastMode {
    fn value(self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Video => "video",
        }
    }

    fn from_txt(kind: Kind, value: Option<&str>) -> Option<Self> {
        if kind != Kind::Server {
            return None;
        }
        match value {
            Some("audio") => Some(Self::Audio),
            Some("video") => Some(Self::Video),
            _ => None,
        }
    }
}

fn properties(kind: Kind, cast: Option<CastMode>) -> Vec<(&'static str, &'static str)> {
    let mut properties = vec![("v", kind.version())];
    if kind == Kind::Server
        && let Some(mode) = cast
    {
        properties.push(("cast", mode.value()));
    }
    properties
}

#[derive(Clone)]
struct Found {
    id: String,
    address: SocketAddrV4,
    seen: Instant,
    cast: Option<CastMode>,
}
static ROOMS: Mutex<Vec<Found>> = Mutex::new(Vec::new());
static SERVERS: Mutex<Vec<Found>> = Mutex::new(Vec::new());
static SCAN: Mutex<()> = Mutex::new(());

impl Kind {
    fn service(self) -> &'static str {
        match self {
            Self::Party => "_openplayer._tcp.local.",
            Self::Server => "_op-library._tcp.local.",
        }
    }
    fn prefix(self) -> &'static str {
        match self {
            Self::Party => "OpenPlayer-",
            Self::Server => "OpenServer-",
        }
    }
    fn version(self) -> &'static str {
        match self {
            Self::Party => "2",
            Self::Server => "2",
        }
    }
    fn cache(self) -> &'static Mutex<Vec<Found>> {
        match self {
            Self::Party => &ROOMS,
            Self::Server => &SERVERS,
        }
    }
}

pub(super) fn resolve(kind: Kind, id: &str) -> Result<SocketAddrV4> {
    // The instrumentation gateway is only compiled into explicit test builds.
    #[cfg(feature = "session-tests")]
    if let Ok(addr) = id.parse::<SocketAddrV4>()
        && *addr.ip() == Ipv4Addr::LOCALHOST
        && addr.port() >= 1024
    {
        return Ok(addr);
    }
    if !valid_id(id) {
        return Err(invalid());
    }
    let rooms = kind.cache().lock().map_err(|_| closed())?;
    let found = rooms
        .iter()
        .find(|r| r.id == id && r.seen.elapsed() < AGE)
        .ok_or_else(invalid)?;
    if !Network::local()?.includes(*found.address.ip()) {
        return Err(invalid());
    }
    Ok(found.address)
}

pub(super) fn valid_id(s: &str) -> bool {
    s.len() == 6 && s.bytes().all(|v| v.is_ascii_hexdigit())
}
fn alias(kind: Kind, fullname: &str) -> Option<String> {
    let (name, service) = fullname.split_once('.')?;
    if !service.eq_ignore_ascii_case(kind.service()) {
        return None;
    }
    let id = name.strip_prefix(kind.prefix())?;
    valid_id(id).then(|| id.to_ascii_uppercase())
}

pub(super) fn random_id() -> Result<String> {
    let mut id = [0u8; 3];
    getrandom::fill(&mut id).map_err(|_| closed())?;
    Ok(format!("{:02X}{:02X}{:02X}", id[0], id[1], id[2]))
}

pub(super) struct Registration {
    daemon: ServiceDaemon,
    name: Option<String>,
}
impl Drop for Registration {
    fn drop(&mut self) {
        if let Some(name) = &self.name {
            let _ = self.daemon.unregister(name);
        }
        let _ = self.daemon.shutdown();
    }
}
impl Registration {
    fn scoped(network: Network, port: u16) -> Result<Self> {
        let guard = Self {
            daemon: ServiceDaemon::new_with_port(port).map_err(|_| closed())?,
            name: None,
        };
        guard
            .daemon
            .disable_interface(IfKind::All)
            .map_err(|_| closed())?;
        guard
            .daemon
            .enable_interface(IfKind::Addr(network.ip.into()))
            .map_err(|_| closed())?;
        Ok(guard)
    }
    pub fn advertise(
        kind: Kind,
        network: Network,
        port: u16,
        id: &str,
        cast: Option<CastMode>,
    ) -> Result<Self> {
        Self::publish(kind, network, port, id, 5353, cast)
    }
    fn publish(
        kind: Kind,
        network: Network,
        port: u16,
        id: &str,
        mdns: u16,
        cast: Option<CastMode>,
    ) -> Result<Self> {
        let mut registration = Self::scoped(network, mdns)?;
        let properties = properties(kind, cast);
        let mut service = ServiceInfo::new(
            kind.service(),
            &format!("{}{id}", kind.prefix()),
            &format!("op-{id}.local."),
            std::net::IpAddr::V4(network.ip),
            port,
            properties.as_slice(),
        )
        .map_err(|_| invalid())?;
        service.set_interfaces(vec![IfKind::Addr(network.ip.into())]);
        service.set_host_ttl(15).map_err(|_| invalid())?;
        service.set_other_ttl(15).map_err(|_| invalid())?;
        registration.name = Some(service.get_fullname().to_owned());
        registration
            .daemon
            .register(service)
            .map_err(|_| closed())?;
        Ok(registration)
    }
}

fn browse(kind: Kind, network: Network, mdns: u16) -> Result<Vec<Found>> {
    let guard = Registration::scoped(network, mdns)?;
    let receiver = guard.daemon.browse(kind.service()).map_err(|_| closed())?;
    let until = Instant::now() + WINDOW;
    let mut seen = Vec::<Found>::new();
    while Instant::now() < until {
        let Ok(event) = receiver.recv_timeout(until.saturating_duration_since(Instant::now()))
        else {
            break;
        };
        match event {
            ServiceEvent::ServiceResolved(svc)
                if svc.get_property_val_str("v") == Some(kind.version())
                    && svc.get_port() >= 1024 =>
            {
                let Some(id) = alias(kind, svc.get_fullname()) else {
                    continue;
                };
                let Some(ip) = svc
                    .get_addresses_v4()
                    .into_iter()
                    .find(|ip| network.includes(*ip))
                else {
                    continue;
                };
                if seen.len() < 16 && !seen.iter().any(|other| other.id == id) {
                    seen.push(Found {
                        id,
                        address: SocketAddrV4::new(ip, svc.get_port()),
                        seen: Instant::now(),
                        cast: CastMode::from_txt(kind, svc.get_property_val_str("cast")),
                    });
                }
            }
            ServiceEvent::ServiceRemoved(_, name) => {
                if let Some(id) = alias(kind, &name) {
                    seen.retain(|f| f.id != id)
                }
            }
            _ => {}
        }
    }
    let _ = guard.daemon.stop_browse(kind.service());
    seen.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    Ok(seen)
}

pub(super) fn scan(kind: Kind) -> Result<(Vec<String>, BTreeMap<String, CastMode>)> {
    let _lock = SCAN.try_lock().map_err(|_| closed())?;
    let list = browse(kind, Network::local()?, 5353)?;
    let names = list.iter().map(|s| s.id.clone()).collect();
    let modes = list
        .iter()
        .filter_map(|found| Some((found.id.clone(), found.cast?)))
        .collect();
    *kind.cache().lock().map_err(|_| closed())? = list;
    Ok((names, modes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_opaque_and_restricted_to_the_local_network() {
        assert_eq!(
            alias(Kind::Party, "OpenPlayer-123ABC._openplayer._tcp.local.").as_deref(),
            Some("123ABC")
        );
        assert!(alias(Kind::Party, "OpenPlayer-FILM-name._openplayer._tcp.local.").is_none());
        assert!(alias(Kind::Party, "OpenPlayer-123ABC._http._tcp.local.").is_none());
        let server = "OpenServer-123ABC._op-library._tcp.local.";
        assert_eq!(alias(Kind::Server, server).as_deref(), Some("123ABC"));
        assert!(alias(Kind::Party, server).is_none());
        assert!(alias(Kind::Server, "OpenPlayer-123ABC._openplayer._tcp.local.").is_none());
        assert!(alias(Kind::Server, "OpenServer-123ABC._openplayer._tcp.local.").is_none());
        assert!(alias(Kind::Server, "OpenServer-ABC1234._op-library._tcp.local.").is_none());
        assert!(!std::ptr::eq(Kind::Party.cache(), Kind::Server.cache()));
        let local = Network {
            ip: Ipv4Addr::new(192, 168, 0, 25),
            mask: Ipv4Addr::new(255, 255, 255, 0),
        };
        assert!(local.includes(Ipv4Addr::new(192, 168, 0, 17)));
        assert!(!local.includes(Ipv4Addr::new(192, 168, 1, 17)));
        assert!(!local.includes(Ipv4Addr::new(8, 8, 8, 8)));
        for kind in [Kind::Party, Kind::Server] {
            assert!(resolve(kind, "192.168.0.22:9000").is_err());
        }
    }
    #[test]
    fn cast_discovery_modes_are_optional_and_bounded() {
        for (mode, value) in [(CastMode::Audio, "audio"), (CastMode::Video, "video")] {
            assert_eq!(
                properties(Kind::Server, Some(mode)),
                [("v", Kind::Server.version()), ("cast", value)]
            );
            assert_eq!(CastMode::from_txt(Kind::Server, Some(value)), Some(mode));
            assert_eq!(serde_json::to_value(mode).unwrap(), value);
            assert_eq!(CastMode::from_txt(Kind::Party, Some(value)), None);
            assert_eq!(properties(Kind::Party, Some(mode)), [("v", Kind::Party.version())]);
        }
        assert_eq!(properties(Kind::Server, None), [("v", Kind::Server.version())]);
        for absent_or_unrecognized in [None, Some(""), Some("AUDIO"), Some("video/title")] {
            assert_eq!(CastMode::from_txt(Kind::Server, absent_or_unrecognized), None);
        }
    }

    #[test]
    #[ignore = "requires local multicast support"]
    fn loopback_dns_sd() {
        let port = std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let network = Network::loopback();
        let id = random_id().unwrap();
        let _host = Registration::publish(Kind::Party, network, 31000, &id, port, None).unwrap();
        let _server =
            Registration::publish(Kind::Server, network, 31001, &id, port, None).unwrap();
        let _audio = Registration::publish(
            Kind::Server,
            network,
            31002,
            "A0D100",
            port,
            Some(CastMode::Audio),
        )
        .unwrap();
        let _video = Registration::publish(
            Kind::Server,
            network,
            31003,
            "A0D200",
            port,
            Some(CastMode::Video),
        )
        .unwrap();
        let party = browse(Kind::Party, network, port).unwrap();
        assert_eq!(party.len(), 1);
        assert_eq!(party[0].id, id);
        assert_eq!(party[0].address, SocketAddrV4::new(Ipv4Addr::LOCALHOST, 31000));
        assert_eq!(party[0].cast, None);
        let servers = browse(Kind::Server, network, port).unwrap();
        assert_eq!(servers.len(), 3);
        for (room, expected, mode) in [
            (id.as_str(), 31001, None),
            ("A0D100", 31002, Some(CastMode::Audio)),
            ("A0D200", 31003, Some(CastMode::Video)),
        ] {
            let found = servers.iter().find(|found| found.id == room).unwrap();
            assert_eq!(found.address, SocketAddrV4::new(Ipv4Addr::LOCALHOST, expected));
            assert_eq!(found.cast, mode);
        }
    }
}
