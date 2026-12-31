use super::{
    bencode::{self, Value},
    tracker::Tracker,
};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::{
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

pub const MAX_BYTES: usize = 4 * 1024 * 1024;
const BAD: &str = "Choose a valid .torrent file up to 4 MB.";
static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Serialize)]
pub(super) struct Movie {
    pub id: u32,
    pub title: String,
    #[serde(skip)]
    pub name: String,
    pub bytes: u64,
    #[serde(skip)]
    pub offset: u64,
}
pub struct Torrent {
    pub(super) tracks: Vec<Tracker>,
    pub(super) sources: super::discovery::Sources,
    pub(super) seeds: super::webseed::Seeds,
    pub(super) hash: [u8; 20],
    pub(super) alternative: Option<[u8; 20]>,
    pub(super) total: u64,
    pub(super) size: usize,
    pub(super) pieces: Vec<[u8; 20]>,
    pub(super) v2: Option<super::v2::Layout>,
    pub(super) movies: Vec<Movie>,
    pub(super) direct: Option<Box<super::links::Direct>>,
    pub(super) source: Vec<u8>,
    // An in-memory hint for the current magnet selection only. Never part
    // of the serialized metainfo, history or file picker.
    pub(super) metadata_peers: Option<(super::Network, Vec<super::discovery::Candidate>)>,
    pub(super) buffering: super::buffer::Options,
    ticket: u64,
    // Deliberately absent from serialized metainfo and stream history.
    once: Option<u64>,
}

pub(super) fn label(v: &Value<'_>) -> Option<String> {
    checked_name(std::str::from_utf8(v.bytes()?).ok()?)
}
// Old v1 generators sometimes stored names in a local code page. A label
// never becomes a filesystem path. Preserve raw info bytes for hashing,
// require strict UTF-8 for web seed URLs and never relax path validation.
fn v1_display_name(v: &Value<'_>) -> Option<String> {
    let raw = v.bytes()?;
    if raw.len() > 1024 {
        return None;
    }
    checked_name(&String::from_utf8_lossy(raw))
}
fn checked_name(name: &str) -> Option<String> {
    if name.len() > 1024
        || name.trim().is_empty()
        || matches!(name.trim(), "." | "..")
        || name.contains(['/', '\\', ':'])
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return None;
    }
    Some(name.trim().into())
}
fn add_movie(
    movies: &mut Vec<Movie>,
    total: &mut u64,
    name: &str,
    length: u64,
    skip: bool,
) -> Result<(), &'static str> {
    let offset = *total;
    *total = offset.checked_add(length).ok_or(BAD)?;
    if length > 0 && !skip && crate::is_video(Path::new(name)) {
        if movies.len() >= 512 {
            return Err("Choose a torrent with up to 512 videos.");
        }
        let (title, s, e) = crate::parse_name(name);
        let mut title = title.chars().take(140).collect::<String>();
        if title.trim().is_empty() {
            title = "Video".into()
        }
        if let (Some(season), Some(number)) = (s, e) {
            title.push_str(&format!(" · S{season} E{number}"))
        }
        movies.push(Movie {
            id: movies.len() as u32 + 1,
            title,
            name: name.to_owned(),
            bytes: length,
            offset,
        });
    }
    Ok(())
}

impl Torrent {
    /// Inspect metadata without contacting any trackers, peers, or image services.
    pub fn parse(raw: &[u8]) -> Result<Self, &'static str> {
        if raw.len() > MAX_BYTES {
            return Err(BAD);
        }
        let root = bencode::parse(raw).ok_or(BAD)?;
        let info = root.get(b"info").ok_or(BAD)?;
        let Value::Dict(original, _) = info else {
            return Err(BAD);
        };
        let newer = match info.get(b"meta version").map(Value::uint) {
            Some(Some(2)) => true,
            None => false,
            _ => return Err("This torrent format version is not supported."),
        };
        let private = match info.get(b"private").map(Value::uint) {
            None | Some(Some(0)) => false,
            Some(Some(1)) => true,
            _ => return Err(BAD),
        };
        let size = info
            .get(b"piece length")
            .and_then(Value::uint)
            .filter(|n| (16_384..=16_777_216).contains(n))
            .ok_or("Choose a torrent with pieces between 16 KB and 16 MB.")?
            as usize;
        // Prefer v1 for hybrids. Add a second swarm only after matching both
        // file layouts and verifying the piece layers against the file roots.
        let use_v2 = newer
            && (info.get(b"pieces").is_none()
                || root.get(b"op-use-v2").and_then(Value::uint) == Some(1));
        let mut movies = Vec::new();
        let mut total = 0;
        let (mut v2, hash, pieces) = if use_v2 {
            let layout = super::v2::Layout::parse(&root, info, size)?;
            for file in &layout.files {
                total = file.first as u64 * size as u64;
                add_movie(
                    &mut movies,
                    &mut total,
                    file.path.last().ok_or(BAD)?,
                    file.len,
                    false,
                )?;
            }
            (
                Some(layout),
                sha2::Sha256::digest(original)[..20]
                    .try_into()
                    .map_err(|_| BAD)?,
                Vec::new(),
            )
        } else {
            let hashes = info
                .get(b"pieces")
                .and_then(Value::bytes)
                .ok_or("A v1 torrent with piece hashes is required.")?;
            match (info.get(b"files"), info.get(b"length")) {
                (None, Some(length)) => {
                    let name = v1_display_name(
                        info.get(b"name.utf-8")
                            .or_else(|| info.get(b"name"))
                            .ok_or(BAD)?,
                    )
                    .ok_or(BAD)?;
                    add_movie(
                        &mut movies,
                        &mut total,
                        &name,
                        length.uint().ok_or(BAD)?,
                        false,
                    )?;
                }
                (Some(files), None) => {
                    for file in files.list().filter(|l| l.len() <= 4096).ok_or(BAD)? {
                        let path = file
                            .get(b"path.utf-8")
                            .or_else(|| file.get(b"path"))
                            .and_then(Value::list)
                            .filter(|l| !l.is_empty() && l.len() <= 64)
                            .ok_or(BAD)?;
                        let mut name = String::new();
                        for entry in path {
                            name = v1_display_name(entry).ok_or(BAD)?
                        }
                        let attr = file.get(b"attr").and_then(Value::bytes).unwrap_or_default();
                        let length = file.get(b"length").and_then(Value::uint).ok_or(BAD)?;
                        add_movie(
                            &mut movies,
                            &mut total,
                            &name,
                            length,
                            attr.contains(&b'p') || attr.contains(&b'l'),
                        )?;
                    }
                }
                _ => return Err(BAD),
            }
            if hashes.is_empty()
                || !hashes.len().is_multiple_of(20)
                || total.div_ceil(size as u64) != (hashes.len() / 20) as u64
            {
                return Err(BAD);
            }
            (
                None,
                Sha1::digest(original).into(),
                hashes.as_chunks::<20>().0.to_vec(),
            )
        };
        if movies.is_empty() {
            return Err("This torrent contains no supported video files.");
        }
        let mut alternative = None;
        if newer && !private && !use_v2 {
            let layout = super::v2::Layout::parse(&root, info, size)?;
            if layout.count == pieces.len() && layout.matches_v1(info) {
                alternative = Some(
                    sha2::Sha256::digest(original)[..20]
                        .try_into()
                        .map_err(|_| BAD)?,
                );
                v2 = Some(layout);
            }
        }
        let mut tracks = Vec::new();
        let mut consider = |value: &Value<'_>| {
            if tracks.len() < super::tracker::MAX_TRACKERS
                && let Some(t) = value.bytes().and_then(Tracker::parse)
                && !tracks.contains(&t)
            {
                tracks.push(t)
            }
        };
        if let Some(first) = root.get(b"announce") {
            consider(first)
        }
        if let Some(tiers) = root.get(b"announce-list").and_then(Value::list) {
            for value in tiers
                .iter()
                .flat_map(|v| v.list().unwrap_or(std::slice::from_ref(v)))
                .take(256)
            {
                consider(value)
            }
        }
        // BEP 27: no DHT, PEX, external seeds, or mixed tracker pools for a private torrent.
        let seeds = if private {
            if tracks.is_empty() {
                return Err("This private torrent requires its own tracker.");
            }
            tracks.truncate(1);
            Default::default()
        } else {
            super::webseed::Seeds::parse(&root, info, v2.as_ref().filter(|_| use_v2))
                .unwrap_or_default()
        };
        Ok(Self {
            size,
            pieces,
            movies,
            tracks,
            sources: super::discovery::Sources::from_file(&root, private),
            seeds,
            hash,
            alternative,
            v2,
            total,
            direct: None,
            source: raw.to_vec(),
            buffering: Default::default(),
            metadata_peers: None,
            ticket: NEXT.fetch_add(1, Ordering::Relaxed),
            once: None,
        })
    }
    pub(super) fn linked(origin: super::links::Direct, total: u64, size: usize) -> Self {
        // The only candidate for a label is a validated media basename.
        let name = origin.name();
        let (mut title, s, e) = crate::parse_name(&name);
        if let (Some(season), Some(episode)) = (s, e) {
            title.push_str(&format!(" · S{season} E{episode}"))
        }
        Self {
            source: Vec::new(),
            direct: Some(Box::new(origin)),
            tracks: Vec::new(),
            sources: Default::default(),
            seeds: Default::default(),
            pieces: Vec::new(),
            v2: None,
            hash: [0; 20],
            alternative: None,
            movies: vec![Movie {
                id: 1,
                name,
                title,
                bytes: total,
                offset: 0,
            }],
            total,
            size,
            buffering: Default::default(),
            metadata_peers: None,
            ticket: NEXT.fetch_add(1, Ordering::Relaxed),
            once: None,
        }
    }
    /// Playback policy is supplied by the host for this opening only.
    pub fn buffering(mut self, ram: bool, compact: bool, disk: Option<std::path::PathBuf>) -> Self {
        self.buffering = super::buffer::Options { ram, compact, disk };
        self
    }

    pub fn token(&self) -> u64 {
        self.ticket
    }
    pub fn view(&self) -> serde_json::Value {
        serde_json::json!({"token":self.ticket,"files":self.movies,"trackers":self.tracks.len(),
            "peerOption":self.can_use_peers(),"once":self.once.is_some_and(|v|Some(v)==super::access::permission()),"proxyCompatible":self.proxy_compatible()})
    }
    pub fn can_use_peers(&self) -> bool {
        self.direct.is_none()
    }
    fn proxy_compatible(&self) -> bool {
        self.direct.is_some()
            || !self.seeds.bases.is_empty()
            || self.tracks.iter().any(Tracker::tcp)
            || !self.sources.peers.is_empty()
            || self.metadata_peers.as_ref().is_some_and(|(r, peers)| {
                !peers.is_empty() && matches!(r, super::Network::Protected(_))
            })
    }
    pub fn allow_once(&mut self, ticket: u64) -> bool {
        if self.once.is_some() || ticket != self.ticket || !self.can_use_peers() {
            return false;
        }
        self.once = super::access::permission();
        self.once.is_some()
    }
    pub(super) fn route(&self) -> Result<super::Network, &'static str> {
        if let Some(grant) = self.once {
            if !self.can_use_peers() || super::access::permission() != Some(grant) {
                return Err("Stream privacy changed. Choose the video again.");
            }
            return Ok(super::Network::TorrentOnce);
        }
        if !self.proxy_compatible() {
            return Err(
                "No proxy-compatible source. Review direct torrent access or choose another source.",
            );
        }
        super::proxy::current()
    }
    /// The playback decision is explicit, even after direct metadata lookup.
    /// Do not carry a previous direct grant into a proxy-selected playback.
    pub fn choose_route(&mut self, direct: bool) -> Result<(), &'static str> {
        let previous = self.once;
        self.once = if direct {
            if !self.can_use_peers() {
                return Err(super::PROXY_REQUIRED);
            }
            let grant = super::access::permission().ok_or(super::PROXY_REQUIRED)?;
            if previous.is_some_and(|prior| prior != grant) {
                return Err("Stream privacy changed. Choose the video again.");
            }
            Some(grant)
        } else {
            None
        };
        let result = self.check_route();
        if result.is_err() {
            self.once = previous;
        }
        result
    }
    pub fn check_route(&self) -> Result<(), &'static str> {
        self.route().map(|_| ())
    }
    /// Re-authorize a single saved title without exposing sibling files.
    pub fn review_slot(&mut self, slot: u32) -> bool {
        if (!self.can_use_peers() && !super::proxy_ready()) || self.title(slot).is_none() {
            return false;
        }
        self.movies.retain(|m| m.id == slot);
        true
    }
    pub fn title(&self, id: u32) -> Option<&str> {
        self.movies
            .iter()
            .find(|v| v.id == id)
            .map(|v| v.title.as_str())
    }
    pub(super) fn count(&self) -> usize {
        self.v2
            .as_ref()
            .map_or(self.pieces.len(), |layout| layout.count)
    }
    pub(super) fn verify(&self, index: u32, bytes: &[u8]) -> bool {
        if index as usize >= self.count() || bytes.len() != self.length(index) {
            return false;
        }
        if let Some(layout) = &self.v2 {
            let actual = layout.length(index);
            let Some((content, tail)) = bytes.split_at_checked(actual) else {
                return false;
            };
            // Legacy hybrid peers provide v1 digests. Also verify Merkle
            // hashes whenever available. A v2 wire requests any missing proof
            // before requesting data.
            let check_tree = self.pieces.is_empty() || layout.request(index).is_none();
            if !tail.iter().all(|&b| b == 0) || check_tree && !layout.verify(index, content) {
                return false;
            }
            if self.pieces.is_empty() {
                return true;
            }
        }
        self.pieces
            .get(index as usize)
            .is_some_and(|expected| Sha1::digest(bytes).as_slice() == expected)
    }
    pub(super) fn length(&self, num: u32) -> usize {
        if self.pieces.is_empty()
            && let Some(layout) = &self.v2
        {
            return layout.length(num);
        }
        (self.total - u64::from(num) * self.size as u64).min(self.size as u64) as usize
    }
}
