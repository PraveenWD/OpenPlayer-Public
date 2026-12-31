//! Private, opt-in LAN rooms. Only selected open files or an explicitly
//! shared foreground stream can be read.
//! mDNS lists opaque room IDs. Pairing uses a short-lived one-use code.
//! Media and the control channel use separate mutually authenticated TLS
//! connections. No hosted service, public URL, remote file path or disk cache.
mod auth;
mod cast;
mod client;
mod controls;
mod library;
mod nearby;
mod server;
#[cfg(test)]
mod server_tests;
mod social;
#[cfg(windows)]
mod windows_audio;
pub use client::Stream;
pub use library::ServerFile;
use library::{Catalog, Inventory, Source};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io,
    net::{Ipv4Addr, SocketAddrV4, TcpListener},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::{
    runtime::Builder,
    sync::{Notify, mpsc},
};
use zeroize::Zeroizing;

pub const GUEST_ID: i64 = 2_147_483_647;
const BATCH: usize = 480 * 1024;
const TIMEOUT: Duration = Duration::from_secs(6);
const PAIR_TIME: Duration = Duration::from_secs(18);
const PULSE: Duration = Duration::from_millis(400);
type Result<T> = io::Result<T>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Party,
    Server,
}

// A paired receiver can miss several heartbeats when Wi-Fi stalls or a
// display locks. Pairing, authorization, control freshness and immediate
// Stop/Disconnect still use their own (shorter) limits.
const CONTROL_WAIT: Duration = Duration::from_secs(90);

/// Each room has its own current-thread runtime. Hold the system awake only
/// for the time that at least one paired endpoint is actually connected.
/// Never request an active display or override a deliberate sleep action.
fn serve_connected(
    rt: &tokio::runtime::Runtime,
    task: impl std::future::Future<Output = ()>,
    connected: impl Fn() -> bool,
) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Power::{
            ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        };
        rt.block_on(async {
            tokio::pin!(task);
            let mut held=false;
            let mut check=tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    _=&mut task=>break,
                    _=check.tick()=>{
                        let needed=connected();
                        if needed!=held {
                            let flags=if needed {ES_CONTINUOUS|ES_SYSTEM_REQUIRED} else {ES_CONTINUOUS};
                            if unsafe {SetThreadExecutionState(flags)}!=0 {held=needed;}
                        }
                    }
                }
            }
            if held { unsafe {SetThreadExecutionState(ES_CONTINUOUS)}; }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = connected;
        rt.block_on(task);
    }
}

/// Reject mislabeled text and check common audio/video container headers
/// before listing any file. These checks do not replace a user's review.
pub(crate) fn media_signature(b: &[u8]) -> bool {
    let n = b.len();
    if n < 12 {
        return false;
    }
    if matches!(
        &b[4..8],
        b"ftyp" | b"moov" | b"mdat" | b"styp" | b"moof" | b"wide" | b"free"
    ) || [
        b"\x1aE\xdf\xa3".as_slice(),
        b"RIFF",
        b"RF64",
        b"FORM",
        b"fLaC",
        b"OggS",
        b"FLV",
        b"ID3",
        b"\x30\x26\xb2\x75\x8e\x66\xcf\x11",
        b".RMF",
        b".ra\xfd",
        b"#!AMR",
        b"MAC ",
        b"wvpk",
        b".snd",
        b"caff",
        b"TTA1",
        b"DSD ",
        b"FRM8",
        b"DKIF",
        b"YUV4MPEG2",
        b"\x06\x0e\x2b\x34",
        b"\x7f\xfe\x80\x01",
        b"\xfe\x7f\x01\x80",
        b"\x0b\x77",
        b"\x00\x00\x01",
        b"\x00\x00\x00\x01",
    ]
    .iter()
    .any(|sig| b.starts_with(sig))
    {
        return true;
    }
    // MPEG audio / ADTS headers or three consecutive transport sync bytes.
    (b[0] == 0xff && b[1] & 0xe0 == 0xe0)
        || [(0, 188), (4, 192), (0, 204)]
            .into_iter()
            .any(|(start, step)| (0..3).all(|i| b.get(start + i * step) == Some(&0x47)))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid local session")
}
fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::ConnectionAborted, "Local session ended")
}
fn allowed(ip: Ipv4Addr) -> bool {
    ip.is_private() || (cfg!(any(test, feature = "session-tests")) && ip == Ipv4Addr::LOCALHOST)
}
fn runtime() -> Result<tokio::runtime::Runtime> {
    Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .max_blocking_threads(6)
        .build()
}

/// Call on a worker when the Join panel opens. A scan lasts less than three
/// seconds on a working adapter and the daemon shuts down after every scan.
pub fn discover() -> serde_json::Value {
    discover_kind(Kind::Party)
}
pub fn discover_servers() -> serde_json::Value {
    discover_kind(Kind::Server)
}
fn discover_kind(kind: Kind) -> serde_json::Value {
    match nearby::scan(kind) {
        Ok((rooms, modes)) if !modes.is_empty() => {
            serde_json::json!({"rooms":rooms,"roomModes":modes})
        }
        Ok((rooms, _)) => serde_json::json!({"rooms":rooms}),
        Err(_) => serde_json::json!({"rooms":[],"unavailable":true}),
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Header {
    title: String,
    #[serde(default, rename = "audioOnly")]
    audio_only: bool,
    bytes: u64,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Sample {
    playing: bool,
    position: i64,
    rate: f64,
}
impl Sample {
    fn valid(&self) -> bool {
        (0..=604_800_000).contains(&self.position) && (0.25..=4.0).contains(&self.rate)
    }
}
struct Clock {
    value: Sample,
    updated: Instant,
}
impl Clock {
    fn now(&self) -> Sample {
        let mut s = self.value;
        if s.playing {
            s.position += (self.updated.elapsed().as_secs_f64() * 1000. * s.rate) as i64;
        }
        s
    }
}

struct Shared {
    live: AtomicBool,
    clock: Mutex<Clock>,
    controls: Mutex<controls::Controls>,
    chat: Mutex<social::Chat>,
    cast: Mutex<cast::Cast>,
    wake: Notify,
    last_correction: Mutex<Option<Instant>>,
    stop: Notify,
    kind: Kind,
    changes: AtomicU64,
    inventory: Mutex<Inventory>,
}
impl Shared {
    fn new(catalog: Catalog, handles: Vec<Source>) -> Arc<Self> {
        Arc::new(Self {
            live: AtomicBool::new(true),
            controls: Mutex::default(),
            chat: Mutex::default(),
            cast: Mutex::default(),
            wake: Notify::new(),
            clock: Mutex::new(Clock {
                value: Sample {
                    playing: false,
                    position: 0,
                    rate: 1.,
                },
                updated: Instant::now(),
            }),
            last_correction: Mutex::new(None),
            stop: Notify::new(),
            kind: catalog.kind(),
            changes: AtomicU64::new(0),
            inventory: Mutex::new(Inventory::new(catalog, handles)),
        })
    }
    fn alive(&self) -> bool {
        self.live.load(Ordering::Acquire)
    }
    fn inventory(&self) -> Result<MutexGuard<'_, Inventory>> {
        self.inventory.lock().map_err(|_| closed())
    }
    fn catalog(&self) -> Result<Arc<Catalog>> {
        Ok(self.inventory()?.catalog.clone())
    }
    fn has_media(&self, id: u32) -> bool {
        self.alive()
            && self
                .inventory()
                .is_ok_and(|v| v.catalog.entry(id).is_some())
    }
    fn changed(&self) {
        self.changes.fetch_add(1, Ordering::AcqRel);
    }
    fn publish(&self, s: Sample) {
        if s.valid()
            && let Ok(mut clock) = self.clock.lock()
        {
            *clock = Clock {
                value: s,
                updated: Instant::now(),
            };
        }
    }
}

enum Mode {
    Host {
        id: String,
        server: Arc<server::Host>,
        #[cfg(any(test, feature = "session-tests"))]
        socket: SocketAddrV4,
    },
    Guest(mpsc::Sender<client::ReadRequest>),
}

pub struct Room {
    mode: Mode,
    selected: AtomicU32,
    state: Arc<Shared>,
}
impl Drop for Room {
    fn drop(&mut self) {
        self.state.live.store(false, Ordering::Release);
        self.state.stop.notify_one();
    }
}
#[derive(Serialize, Default, Debug, PartialEq)]
pub struct Adjustment {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seek: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pause: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed: Option<f64>,
}

impl Room {
    pub fn host(file: File, title: &str) -> Result<Self> {
        Self::host_media(file, title, false)
    }
    pub fn host_media(file: File, title: &str, audio_only: bool) -> Result<Self> {
        Self::on(file, title, audio_only, nearby::Network::local()?)
    }
    pub fn host_server(files: Vec<ServerFile>) -> Result<Self> {
        Self::start(Kind::Server, files, nearby::Network::local()?)
    }
    #[cfg(any(test, feature = "session-tests"))]
    pub fn loopback(file: File, title: &str) -> Result<Self> {
        Self::on(file, title, false, nearby::Network::loopback())
    }
    #[cfg(any(test, feature = "session-tests"))]
    pub fn loopback_server(files: Vec<ServerFile>) -> Result<Self> {
        Self::start(Kind::Server, files, nearby::Network::loopback())
    }
    #[cfg(all(debug_assertions, feature = "session-tests"))]
    pub fn loopback_stream(key: u64, title: &str, at: Option<i64>) -> Result<Self> {
        Self::stream_on(key, title, at, false, nearby::Network::loopback())
    }
    fn on(file: File, title: &str, audio_only: bool, network: nearby::Network) -> Result<Self> {
        Self::start(
            Kind::Party,
            vec![ServerFile {
                file,
                title: title.into(),
                folder: String::new(),
                audio_only,
            }],
            network,
        )
    }
    /// Publish just the current title. The sender and each receiver own
    /// independent readers. Following a receiver is always opt-in.
    pub fn host_cast(file: File, title: &str, at: i64) -> Result<Self> {
        Self::host_cast_media(file, title, at, false)
    }

    pub fn host_cast_media(file: File, title: &str, at: i64, audio_only: bool) -> Result<Self> {
        Self::cast_on(file, title, at, audio_only, nearby::Network::local()?)
    }

    /// Publish a virtual WAV, never the original movie, to the paired device.
    #[cfg(windows)]
    pub fn host_audio_cast(path: std::path::PathBuf, title: &str, at: i64) -> Result<Self> {
        let audio = windows_audio::Audio::open(path)?;
        Self::publish(Kind::Server, nearby::Network::local()?, Some(at), |room| {
            Catalog::audio(room, title, audio)
        })
    }

    /// Retain the already authorized playback selection for this room only.
    /// A starting position indicates independent Cast, otherwise Watch Party.
    pub fn host_stream(
        key: u64,
        title: &str,
        cast_at: Option<i64>,
        audio_only: bool,
    ) -> Result<Self> {
        Self::stream_on(key, title, cast_at, audio_only, nearby::Network::local()?)
    }

    fn stream_on(
        key: u64,
        title: &str,
        cast_at: Option<i64>,
        audio_only: bool,
        network: nearby::Network,
    ) -> Result<Self> {
        let kind = if cast_at.is_some() {
            Kind::Server
        } else {
            Kind::Party
        };
        Self::publish(kind, network, cast_at, |id| {
            Catalog::stream(
                kind,
                id,
                title,
                audio_only,
                crate::torrent::Relay::open(key)?,
            )
        })
    }

    fn cast_on(
        file: File,
        title: &str,
        at: i64,
        audio_only: bool,
        network: nearby::Network,
    ) -> Result<Self> {
        let media = ServerFile {
            file,
            title: title.into(),
            folder: "Cast".into(),
            audio_only,
        };
        Self::start_at(Kind::Server, vec![media], network, Some(at))
    }

    pub fn cast_position(&self) -> Option<i64> {
        self.state.catalog().ok()?.cast_at()
    }

    fn start(kind: Kind, files: Vec<ServerFile>, network: nearby::Network) -> Result<Self> {
        Self::start_at(kind, files, network, None)
    }
    fn start_at(
        kind: Kind,
        files: Vec<ServerFile>,
        network: nearby::Network,
        cast_at: Option<i64>,
    ) -> Result<Self> {
        Self::publish(kind, network, cast_at, |id| {
            Catalog::prepare(kind, id, files)
        })
    }
    fn publish(
        kind: Kind,
        network: nearby::Network,
        cast_at: Option<i64>,
        prepare: impl FnOnce(&str) -> Result<(Catalog, Vec<Source>)>,
    ) -> Result<Self> {
        if !allowed(network.ip) {
            return Err(invalid());
        }
        let id = nearby::random_id()?;
        let (mut catalog, handles) = prepare(&id)?;
        let mut cast_mode = None;
        if let Some(at) = cast_at {
            let Catalog::Server { items, .. } = &mut catalog else {
                return Err(invalid());
            };
            if items.len() != 1 {
                return Err(invalid());
            }
            items[0].cast_at = Some(at);
            items[0].cast_sync = true;
            if !items[0].valid(0) {
                return Err(invalid());
            }
            cast_mode = Some(if items[0].audio_only() {
                nearby::CastMode::Audio
            } else {
                nearby::CastMode::Video
            });
        }
        let listener = TcpListener::bind((network.ip, 0))?;
        listener.set_nonblocking(true)?;
        let socket = SocketAddrV4::new(network.ip, listener.local_addr()?.port());
        let registration = if network.ip.is_loopback() {
            None
        } else {
            Some(nearby::Registration::advertise(
                kind,
                network,
                socket.port(),
                &id,
                cast_mode,
            )?)
        };
        let state = Shared::new(catalog, handles);
        let rt = runtime()?;
        let server = server::Host::new(state.clone())?;
        let service = server.clone();
        let worker = state.clone();
        let listener = {
            let _guard = rt.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        thread::Builder::new()
            .name("local-host".into())
            .spawn(move || {
                let _registration = registration;
                serve_connected(&rt, service.clone().serve(listener, network), || {
                    !service.devices().is_empty()
                });
                worker.live.store(false, Ordering::Release);
                rt.shutdown_timeout(Duration::from_millis(500));
            })?;
        Ok(Self {
            selected: AtomicU32::new(0),
            state,
            mode: Mode::Host {
                id,
                server,
                #[cfg(any(test, feature = "session-tests"))]
                socket,
            },
        })
    }

    pub fn join(value: &str) -> Result<Self> {
        Self::join_kind(Kind::Party, value)
    }
    pub fn join_server(value: &str) -> Result<Self> {
        Self::join_kind(Kind::Server, value)
    }
    fn join_kind(kind: Kind, value: &str) -> Result<Self> {
        let (id, code) = value.split_once('/').ok_or_else(invalid)?;
        if code.len() != 8 || !code.bytes().all(|b| b.is_ascii_digit()) {
            return Err(invalid());
        }
        let socket = nearby::resolve(kind, id)?;
        let guest = Self::connect(kind, socket, Zeroizing::new(code.into()))?;
        if let Catalog::Server { room, .. } = guest.state.catalog()?.as_ref()
            && !socket.ip().is_loopback()
            && room != id
        {
            return Err(invalid());
        }
        Ok(guest)
    }
    fn connect(kind: Kind, socket: SocketAddrV4, code: Zeroizing<String>) -> Result<Self> {
        if !allowed(*socket.ip()) || socket.port() < 1024 {
            return Err(invalid());
        }
        let (sender, requests) = mpsc::channel(4);
        let rt = runtime()?;
        let (state, client) = rt.block_on(async {
            tokio::time::timeout(
                PAIR_TIME + TIMEOUT,
                client::Guest::connect(kind, socket, code),
            )
            .await
            .map_err(|_| closed())?
        })?;
        let worker = state.clone();
        thread::Builder::new()
            .name("local-guest".into())
            .spawn(move || {
                serve_connected(&rt, client.run(worker.clone(), requests), || worker.alive());
                worker.live.store(false, Ordering::Release);
                rt.shutdown_timeout(Duration::from_millis(500));
            })?;
        Ok(Self {
            selected: AtomicU32::new(0),
            state,
            mode: Mode::Guest(sender),
        })
    }

    #[cfg(any(test, feature = "session-tests"))]
    pub fn test_endpoint(&self) -> Option<SocketAddrV4> {
        if let Mode::Host { socket, .. } = self.mode {
            Some(socket)
        } else {
            None
        }
    }
    pub fn title(&self) -> String {
        self.state
            .catalog()
            .ok()
            .and_then(|catalog| {
                catalog
                    .entry(self.selected.load(Ordering::Acquire))
                    .map(|(_, header)| header.title.clone())
            })
            .unwrap_or_default()
    }
    pub fn audio_only(&self) -> bool {
        self.state.catalog().is_ok_and(|catalog| {
            catalog
                .entry(self.selected.load(Ordering::Acquire))
                .is_some_and(|(_, header)| header.audio_only)
        })
    }
    pub fn is_server(&self) -> bool {
        self.state.kind == Kind::Server
    }
    pub fn has_media(&self, id: u32) -> bool {
        self.is_server() && self.state.has_media(id)
    }
    /// Read this counter before the status snapshot to avoid missing a change
    /// concurrent with serialization. Expiring codes have a separate signal.
    pub fn changes(&self) -> u64 {
        self.state.changes.load(Ordering::Acquire)
    }
    fn server_host(&self) -> Result<&server::Host> {
        match &self.mode {
            Mode::Host { server, .. } if self.alive() && self.is_server() => Ok(server),
            _ => Err(invalid()),
        }
    }
    pub fn disconnect_device(&self, id: u32) -> Result<()> {
        self.server_host()?.disconnect(id)
    }
    pub fn cancel_code(&self) -> Result<()> {
        self.server_host()?.codes.cancel()
    }
    pub fn add_media(&self, files: Vec<ServerFile>) -> Result<()> {
        self.server_host()?;
        // Check every file before taking the inventory lock. A failed review
        // leaves all existing entries and transfers untouched.
        let (batch, handles) = Catalog::prepare(Kind::Server, "", files)?;
        let mut inventory = self.state.inventory()?;
        inventory.add(batch, handles)?;
        self.state.changed();
        Ok(())
    }
    pub fn remove_media(&self, ids: &[u32]) -> Result<()> {
        if self.cast_position().is_some() {
            return Err(invalid());
        }
        self.server_host()?;
        let mut inventory = self.state.inventory()?;
        inventory.remove(ids)?;
        self.state.changed();
        Ok(())
    }
    /// Only future readers change. Existing decoders retain the media ID and
    /// byte length captured when their stream was opened.
    pub fn select_media(&self, id: u32) -> Result<()> {
        self.select_media_for_playback(id, false)
    }
    /// Audio-only can also be selected on the receiving screen. Scope that
    /// choice to this Cast decoder, without changing the shared catalogue.
    pub fn select_media_for_playback(&self, id: u32, listen_only: bool) -> Result<()> {
        if !self.is_guest() || !self.has_media(id) {
            return Err(invalid());
        }
        if !self.alive() {
            return Err(closed());
        }
        // Even a replay of the same Cast item creates a fresh decoder.
        // Existing byte readers keep their own selection and the room stays up.
        if self.cast_position().is_some() {
            self.state.reset_cast_decoder(listen_only)?;
        }
        self.selected.store(id, Ordering::Release);
        Ok(())
    }
    pub fn is_guest(&self) -> bool {
        matches!(self.mode, Mode::Guest(_))
    }
    pub fn alive(&self) -> bool {
        self.state.alive()
    }
    pub fn members(&self) -> usize {
        match &self.mode {
            Mode::Host { server, .. } => server.devices().len(),
            Mode::Guest(_) => 0,
        }
    }
    pub fn renew_code(&self) {
        if let Mode::Host { server, .. } = &self.mode {
            server.codes.renew()
        }
    }
    pub fn code_changed(&self) -> bool {
        matches!(&self.mode,Mode::Host{server,..} if server.codes.changed())
    }
    pub fn status(&self) -> serde_json::Value {
        let changes = self.changes();
        let Ok(catalog) = self.state.catalog() else {
            return serde_json::Value::Null;
        };
        if let Catalog::Server {
            room,
            device_id,
            items,
        } = catalog.as_ref()
        {
            let mut status = serde_json::json!({
                "server":true, "room":room, "items":items, "changes":changes,
                "role":if self.is_guest() { "guest" } else { "host" }
            });
            if let Mode::Host { server, .. } = &self.mode {
                let pin = server.codes.current();
                let devices = server.devices();
                status["code"] = serde_json::json!(pin.as_ref().map(|s| s.as_str()));
                status["members"] = devices.len().into();
                if catalog.cast_at().is_some() {
                    self.state.cast_status(&mut status, &devices);
                }
                status["devices"] = devices.into();
            } else {
                status["deviceId"] = (*device_id).into();
            }
            return status;
        }
        let mut status = match &self.mode {
            Mode::Guest(_) => {
                let (device, can_control) = self.state.guest_status();
                serde_json::json!({"role":"guest","title":self.title(),"audioOnly":self.audio_only(),
                    "changes":changes,"deviceId":device,"canControl":can_control})
            }
            Mode::Host { server, id, .. } => {
                let pin = server.codes.current();
                let devices = server.controls();
                serde_json::json!({"role":"host","title":self.title(),"audioOnly":self.audio_only(),"room":id,
                    "changes":changes,"devices":devices,"code":pin.as_ref().map(|s|s.as_str()),"members":devices.len()})
            }
        };
        self.state.chat_status(&mut status);
        status
    }
    /// Called by the native player clock, including with controls hidden.
    pub fn sync(&self, position: i64, playing: bool, rate: f64) -> Adjustment {
        let mut change = Adjustment::default();
        if self.is_server() {
            return change;
        }
        if let Mode::Host { server, .. } = &self.mode {
            server.apply_controls(position, &mut change);
            self.state.publish(Sample {
                position: change.seek.unwrap_or(position),
                playing: change.pause.map_or(playing, |paused| !paused),
                rate,
            });
        } else if self.alive()
            && let Ok(c) = self.state.clock.lock()
        {
            return self.correct_clock(c.now(), position, playing, rate);
        }
        change
    }
    fn correct_clock(&self, target: Sample, position: i64, playing: bool, rate: f64) -> Adjustment {
        let mut change = Adjustment::default();
        if target.playing != playing {
            change.pause = Some(!target.playing);
        }
        // A seek flushes the decoder and may be followed by a few seconds
        // of buffering. Repeated small corrections can keep slow devices
        // permanently stuck in that cycle. Explicit jumps and pauses win.
        let drift = target.position.abs_diff(position);
        let tolerance = if target.playing { 850 } else { 140 };
        if drift > tolerance
            && let Ok(mut last) = self.state.last_correction.lock()
            && (!target.playing
                || drift >= 4_000
                || last.is_none_or(|tick| tick.elapsed() >= Duration::from_secs(5)))
        {
            change.seek = Some(target.position);
            *last = target.playing.then(Instant::now);
        }
        if (target.rate - rate).abs() > 0.01 {
            change.speed = Some(target.rate);
        }
        change
    }

    pub fn reader(&self) -> Result<Stream> {
        let Mode::Guest(sender) = &self.mode else {
            return Err(closed());
        };
        if !self.alive() {
            return Err(closed());
        }
        let id = self.selected.load(Ordering::Acquire);
        let catalog = self.state.catalog()?;
        let (_, header) = catalog.entry(id).ok_or_else(invalid)?;
        Ok(Stream::new(
            self.state.clone(),
            sender.clone(),
            id,
            header.bytes,
        ))
    }
}
static ROOM: Mutex<Option<Room>> = Mutex::new(None);
pub fn replace(room: Option<Room>) {
    if let Ok(mut active) = ROOM.lock() {
        *active = room;
    }
}
pub fn with_room<T>(op: impl FnOnce(&Room) -> T) -> Option<T> {
    ROOM.lock().ok()?.as_ref().map(op)
}
pub fn open_stream() -> Result<Stream> {
    with_room(Room::reader).ok_or_else(closed)?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    fn fixture() -> (File, Vec<u8>) {
        let mut file = tempfile::tempfile().unwrap();
        let bytes = (0..(BATCH * 2 + 47))
            .map(|i| ((i * 19 + 17) % 251) as u8)
            .collect::<Vec<_>>();
        file.write_all(&bytes).unwrap();
        (file, bytes)
    }

    #[test]
    fn no_user_urls_or_legacy_tokens() {
        for raw in [
            "https://example.invalid/12345678",
            "8.8.8.8:4444/11111111",
            "192.168.1.7:9000/12345678",
            "FFFFFF/xyz",
            "ABCDEF/1234",
            "ABCDEF/123456789",
            "ABCDEF/１２３４５６７８",
        ] {
            assert!(Room::join(raw).is_err());
            assert!(Room::join_server(raw).is_err());
        }
    }
    fn current_code(room: &Room) -> Zeroizing<String> {
        Zeroizing::new(room.status()["code"].as_str().unwrap().into())
    }
    pub(super) fn assert_plaintext_rejected(socket: SocketAddrV4, route: &str) {
        let mut raw = std::net::TcpStream::connect_timeout(&socket.into(), TIMEOUT).unwrap();
        raw.set_read_timeout(Some(TIMEOUT)).unwrap();
        raw.set_write_timeout(Some(TIMEOUT)).unwrap();
        // The host closes on the first plaintext byte. Send the whole request
        // at once, since a Windows reset can race subsequent formatted writes.
        let request = format!("GET {route} HTTP/1.1\r\nHost: localhost\r\n\r\n");
        let result = raw
            .write_all(request.as_bytes())
            .and_then(|()| raw.read(&mut [0; 64]));
        match result {
            Ok(0) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::BrokenPipe
                ) => {}
            // In particular, a timeout or any response byte is a failure.
            other => panic!("unexpected plaintext response on {route}: {other:?}"),
        }
    }
    #[test]
    fn offline_group_exchanges_messages_without_transport_privileges() {
        use serde_json::json;
        let wait = |condition: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(5);
            while !condition() {
                assert!(Instant::now() < until, "chat update timed out");
                thread::sleep(Duration::from_millis(20));
            }
        };
        let say = |kind: &str, text: &str| json!({"action":"partyMessage","content":{"kind":kind,"text":text}});
        let (file, _) = fixture();
        let host = Room::on(file, "Local", false, nearby::Network::loopback()).unwrap();
        let endpoint = host.test_endpoint().unwrap();
        let first = Room::connect(Kind::Party, endpoint, current_code(&host)).unwrap();
        assert!(first.enable_chat().is_err());
        assert!(first.transport(&say("text", "test")).is_err());
        assert!(host.transport(&say("text", "test")).is_err());
        host.enable_chat().unwrap();
        host.renew_code();
        let other = Room::connect(Kind::Party, endpoint, current_code(&host)).unwrap();
        wait(&|| first.status()["chat"] == true && other.status()["chat"] == true);
        host.transport(&say("text", "வணக்கம்")).unwrap();
        first.transport(&say("emoji", "🔥")).unwrap();
        other.transport(&say("gif", "cheer")).unwrap();
        wait(&|| {
            first.status()["messages"]
                .as_array()
                .is_some_and(|m| m.len() == 3)
                && first.status()["messages"] == other.status()["messages"]
        });
        let messages = host.status()["messages"].clone();
        assert_eq!(messages, first.status()["messages"]);
        assert_eq!(messages[0]["device"], 0);
        assert!(
            messages
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["device"] == first.status()["deviceId"] && m["text"] == "🔥")
        );
        assert_eq!(other.status()["canControl"], false);
        assert!(first.transport(&json!({"action":"partyMessage","content":{"kind":"gif","text":"love","device":0}})).is_err());
        assert_eq!(host.sync(1200, true, 1.), Adjustment::default());
    }

    #[test]
    fn two_guests_only_the_granted_peer_can_change_the_host_clock() {
        use serde_json::json;
        fn eventually(mut predicate: impl FnMut() -> bool) {
            let until = Instant::now() + Duration::from_secs(5);
            while !predicate() {
                assert!(Instant::now() < until, "clock update timed out");
                thread::sleep(Duration::from_millis(25));
            }
        }
        let (file, _) = fixture();
        let host = Room::on(file, "Local", false, nearby::Network::loopback()).unwrap();
        let endpoint = host.test_endpoint().unwrap();
        let first = Room::connect(Kind::Party, endpoint, current_code(&host)).unwrap();
        host.renew_code();
        let second = Room::connect(Kind::Party, endpoint, current_code(&host)).unwrap();
        let room = host.status()["room"].clone();
        let id = first.status()["deviceId"].clone();
        let other = second.status()["deviceId"].clone();
        assert_ne!(id, other);
        let grant = |allowed: bool| json!({"action":"shareControl","device":id,"room":room,"allowed":allowed});
        let request = |device: &serde_json::Value| json!({"action":"partyControl","device":device,"operation":"seek","value":56_000});
        assert!(first.transport(&request(&id)).is_err());
        assert!(second.transport(&grant(true)).is_err());
        assert!(host.transport(&request(&id)).is_err());
        host.transport(&grant(true)).unwrap();
        eventually(|| first.status()["canControl"] == true);
        assert_eq!(host.status()["devices"][0]["allowed"], true);
        assert_eq!(second.status()["canControl"], false);
        assert!(second.transport(&request(&other)).is_err());
        assert!(second.transport(&request(&id)).is_err());
        assert!(
            first
                .transport(
                    &json!({"action":"partyControl","device":id,"operation":"rate","value":2})
                )
                .is_err()
        );
        first.transport(&request(&id)).unwrap();
        eventually(|| host.sync(2000, false, 1.).seek == Some(56000));
        first
            .transport(&json!({"action":"partyControl","device":id,"operation":"pause","value":0}))
            .unwrap();
        eventually(|| host.sync(56000, false, 1.).pause == Some(false));
        first.transport(&request(&id)).unwrap();
        host.transport(&grant(false)).unwrap();
        eventually(|| first.status()["canControl"] == false);
        assert_eq!(host.sync(1000, true, 1.), Adjustment::default());
        assert!(first.transport(&request(&id)).is_err());
        assert_eq!(host.members(), 2);
        drop(first);
        eventually(|| host.members() == 1);
        assert!(host.transport(&grant(true)).is_err());
        assert!(second.alive());
    }
    #[test]
    fn loopback_code_mtls_ranges_clock_and_disconnect() {
        let (file, bytes) = fixture();
        let host = Room::on(file, "பயணம்", true, nearby::Network::loopback()).unwrap();
        let socket = host.test_endpoint().unwrap();
        // Neither ordinary HTTP nor old bearer invitations have a media path.
        assert_plaintext_rejected(socket, "/video");
        let pin = current_code(&host);
        assert!(!host.is_server());
        assert!(Room::connect(Kind::Server, socket, pin.clone()).is_err());
        assert_eq!(current_code(&host).as_str(), pin.as_str());
        let wrong = if pin.as_str() == "00000000" {
            "11111111"
        } else {
            "00000000"
        };
        assert!(Room::connect(Kind::Party, socket, Zeroizing::new(wrong.into())).is_err());
        assert_eq!(host.members(), 0);
        host.sync(4500, false, 1.5);
        let guest = Room::connect(Kind::Party, socket, pin.clone()).unwrap();
        assert!(!guest.is_server());
        assert!(guest.select_media(1).is_err());
        assert!(guest.status().get("server").is_none());
        assert!(host.status()["code"].is_null());
        assert!(Room::connect(Kind::Party, socket, pin).is_err());
        assert!(guest.status().get("code").is_none());
        assert!(guest.status().get("address").is_none());
        assert_eq!(guest.title(), "பயணம்");
        assert!(guest.audio_only());
        assert_eq!(guest.status()["audioOnly"], true);
        let legacy: Header = serde_json::from_str(r#"{"title":"Pilot","bytes":4}"#).unwrap();
        assert!(!legacy.audio_only);
        assert_eq!(
            guest.sync(0, true, 1.),
            Adjustment {
                pause: Some(true),
                seek: Some(4500),
                speed: Some(1.5)
            }
        );
        assert_eq!(host.members(), 1);
        let mut stream = guest.reader().unwrap();
        assert_eq!(stream.size(), bytes.len() as u64);
        let mut buf = vec![0; 65536];
        for pos in [0, 1432, BATCH * 2 + 15, 68, BATCH + 567, bytes.len()] {
            let n = stream.read_at(pos as u64, &mut buf).unwrap();
            assert_eq!(n, buf.len().min(bytes.len() - pos));
            assert_eq!(&buf[..n], &bytes[pos..pos + n]);
        }
        host.sync(1000, true, 1.);
        let limit = Instant::now() + Duration::from_secs(4);
        while guest.sync(0, false, 1.).pause.is_none() && Instant::now() < limit {
            thread::sleep(Duration::from_millis(30))
        }
        assert_eq!(guest.sync(0, false, 1.).pause, Some(false));
        // A second small drift during decoder startup shouldn't cause another seek.
        assert_eq!(guest.sync(0, true, 1.).seek, None);
        assert!(guest.sync(10_000, true, 1.).seek.is_some());
        let limit = Instant::now() + Duration::from_secs(4);
        drop(host);
        while guest.alive() && Instant::now() < limit {
            thread::sleep(Duration::from_millis(30))
        }
        assert!(!guest.alive());
        assert!(stream.read_at(0, &mut buf).is_err());
    }
}
