//! The host publishes a new snapshot only after reviewing a complete selection.
//! Labels are display data. They are never joined to a path or used as keys.
use super::{Header, Kind, Result, invalid};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{Seek, SeekFrom},
    sync::Arc,
};

pub(super) const MAX_FILES: usize = 128;
const MAX_LABEL: usize = 180;

/// The platform picker supplies each handle and its display labels. Folder
/// names may contain relative groups separated by a slash.
pub struct ServerFile {
    pub file: File,
    pub title: String,
    pub folder: String,
    pub audio_only: bool,
}

#[derive(Clone)]
pub(super) enum Source {
    File(Arc<File>),
    Stream(Arc<crate::torrent::Relay>),
    #[cfg(windows)]
    Audio(Arc<super::windows_audio::Audio>),
}
impl From<File> for Source {
    fn from(file: File) -> Self {
        Self::File(Arc::new(file))
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct Item {
    pub id: u32,
    folder: String,
    #[serde(default, rename = "castAt", skip_serializing_if = "Option::is_none")]
    pub cast_at: Option<i64>,
    #[serde(
        default,
        rename = "castSync",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub cast_sync: bool,
    #[serde(flatten)]
    header: Header,
}

#[derive(Clone)]
pub(super) enum Catalog {
    Party(Header),
    Server {
        room: String,
        device_id: u32,
        items: Vec<Item>,
    },
}

fn visible(c: char) -> bool {
    !c.is_control()
        && !matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn title_label(value: &str) -> String {
    let name = value.rsplit(['/', '\\']).next().unwrap_or_default();
    let title: String = name
        .chars()
        .filter(|&c| visible(c))
        .take(MAX_LABEL)
        .collect();
    match title.trim() {
        "" | "." | ".." => "Untitled".into(),
        title => title.to_owned(),
    }
}

fn folder_label(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .filter(|&c| visible(c))
        .take(MAX_LABEL)
        .collect();
    let cleaned = cleaned.trim();
    // Drop the whole label on an absolute, URI, drive or traversal component.
    // Never turn a private directory into a relative label by stripping its root.
    if cleaned.starts_with(['/', '\\']) || cleaned.contains(':') {
        return String::new();
    }
    let mut labels = Vec::new();
    for part in cleaned.split(['/', '\\']).map(str::trim) {
        match part {
            "." | ".." => return String::new(),
            "" => continue,
            _ => labels.push(part),
        }
    }
    labels.join("/")
}

impl Header {
    pub(super) fn valid(&self) -> bool {
        (1..=i64::MAX as u64).contains(&self.bytes)
            && self.title.chars().count() <= MAX_LABEL
            && !self.title.chars().any(char::is_control)
    }
}

impl Item {
    pub(super) fn audio_only(&self) -> bool {
        self.header.audio_only
    }

    pub fn valid(&self, previous: u32) -> bool {
        self.id > previous
            && self.id <= i32::MAX as u32
            && self
                .cast_at
                .is_none_or(|at| self.id == 1 && (0..=604_800_000).contains(&at))
            && self.header.valid()
            && self.header.title == title_label(&self.header.title)
            && self.folder == folder_label(&self.folder)
    }
}

impl Catalog {
    pub fn prepare(kind: Kind, room: &str, files: Vec<ServerFile>) -> Result<(Self, Vec<Source>)> {
        if !(1..=MAX_FILES).contains(&files.len()) || (kind == Kind::Party && files.len() != 1) {
            return Err(invalid());
        }
        let mut handles = Vec::with_capacity(files.len());
        let mut items = Vec::with_capacity(files.len());
        for mut input in files {
            if !input.file.metadata()?.is_file() {
                return Err(invalid());
            }
            let header = Header {
                title: match kind {
                    Kind::Party => input
                        .title
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(MAX_LABEL)
                        .collect(),
                    Kind::Server => title_label(&input.title),
                },
                audio_only: input.audio_only,
                bytes: input.file.seek(SeekFrom::End(0))?,
            };
            if !header.valid() {
                return Err(invalid());
            }
            handles.push(input.file.into());
            if kind == Kind::Party {
                return Ok((Self::Party(header), handles));
            }
            items.push(Item {
                id: handles.len() as u32,
                cast_at: None,
                cast_sync: false,
                folder: folder_label(&input.folder),
                header,
            });
        }
        Ok((
            Self::Server {
                room: room.to_owned(),
                device_id: 0,
                items,
            },
            handles,
        ))
    }

    pub fn stream(
        kind: Kind,
        room: &str,
        title: &str,
        audio_only: bool,
        relay: crate::torrent::Relay,
    ) -> Result<(Self, Vec<Source>)> {
        // Display names are the only metadata a guest needs. Never pass
        // through a link, local path, query string or fragment as a label.
        let title = if title.contains(['/', '\\', ':', '?', '#', '@', '=']) {
            "Shared stream".to_owned()
        } else {
            title_label(title)
        };
        let header = Header {
            title,
            audio_only,
            bytes: relay.size(),
        };
        if !header.valid() {
            return Err(invalid());
        }
        let catalog = match kind {
            Kind::Party => Self::Party(header),
            Kind::Server => Self::Server {
                room: room.to_owned(),
                device_id: 0,
                items: vec![Item {
                    id: 1,
                    folder: "Cast".into(),
                    cast_at: None,
                    cast_sync: false,
                    header,
                }],
            },
        };
        Ok((catalog, vec![Source::Stream(Arc::new(relay))]))
    }

    #[cfg(windows)]
    pub fn audio(
        room: &str,
        title: &str,
        audio: super::windows_audio::Audio,
    ) -> Result<(Self, Vec<Source>)> {
        let header = Header {
            title: title_label(title),
            audio_only: true,
            bytes: audio.size,
        };
        if !header.valid() {
            return Err(invalid());
        }
        let catalog = Self::Server {
            room: room.to_owned(),
            device_id: 0,
            items: vec![Item {
                id: 1,
                folder: "Cast".into(),
                cast_at: None,
                cast_sync: false,
                header,
            }],
        };
        Ok((catalog, vec![Source::Audio(Arc::new(audio))]))
    }

    pub fn cast_at(&self) -> Option<i64> {
        match self {
            Self::Server { items, .. } if items.len() == 1 => items[0].cast_at,
            _ => None,
        }
    }

    pub fn kind(&self) -> Kind {
        match self {
            Self::Party(_) => Kind::Party,
            Self::Server { .. } => Kind::Server,
        }
    }

    // Zero is reserved for the original /video route. A server guest has
    // no readable media until they explicitly select a nonzero ID.
    pub fn entry(&self, id: u32) -> Option<(usize, &Header)> {
        match self {
            Self::Party(header) => (id == 0).then_some((0, header)),
            Self::Server { items, .. } => {
                let index = items.binary_search_by_key(&id, |item| item.id).ok()?;
                Some((index, &items.get(index)?.header))
            }
        }
    }
}

// The snapshot and its set of open files change under a single lock.
// Range handlers borrow one file at a time and never hold this lock over
// filesystem I/O. Guests have only the snapshot, no local file handles.
pub(super) struct Inventory {
    pub catalog: Arc<Catalog>,
    files: BTreeMap<u32, Source>,
    // Monotonic even when the last title is removed. An open decoder or
    // delayed request must never read another film through an old media ID.
    last: u32,
}

impl Inventory {
    pub fn new(catalog: Catalog, handles: Vec<Source>) -> Self {
        let (first, last) = match &catalog {
            Catalog::Party(_) => (0, 0),
            Catalog::Server { items, .. } => (1, items.last().map_or(0, |i| i.id)),
        };
        let files = handles
            .into_iter()
            .enumerate()
            .map(|(n, file)| (first + n as u32, file))
            .collect();
        Self {
            catalog: Arc::new(catalog),
            files,
            last,
        }
    }

    pub fn file(&self, id: u32) -> Result<Source> {
        self.files.get(&id).cloned().ok_or_else(invalid)
    }

    pub fn add(&mut self, batch: Catalog, handles: Vec<Source>) -> Result<()> {
        let Catalog::Server { items: extra, .. } = batch else {
            return Err(invalid());
        };
        if self.catalog.cast_at().is_some()
            || extra.iter().any(|item| item.cast_at.is_some())
            || extra.is_empty()
            || extra.len() != handles.len()
            || self.files.len() + extra.len() > MAX_FILES
            || self.last > i32::MAX as u32 - extra.len() as u32
        {
            return Err(invalid());
        }
        let Catalog::Server { items, .. } = Arc::make_mut(&mut self.catalog) else {
            return Err(invalid());
        };
        for (mut item, file) in extra.into_iter().zip(handles) {
            self.last += 1;
            item.id = self.last;
            self.files.insert(item.id, file);
            items.push(item);
        }
        Ok(())
    }

    pub fn remove(&mut self, ids: &[u32]) -> Result<()> {
        // Removing the final share is a separate, explicit stop action.
        if ids.is_empty() || ids.len() >= self.files.len() {
            return Err(invalid());
        }
        let set: BTreeSet<_> = ids.iter().copied().collect();
        if set.len() != ids.len() || ids.iter().any(|id| !self.files.contains_key(id)) {
            return Err(invalid());
        }
        let Catalog::Server { items, .. } = Arc::make_mut(&mut self.catalog) else {
            return Err(invalid());
        };
        items.retain(|item| !set.contains(&item.id));
        self.files.retain(|id, _| !set.contains(id));
        Ok(())
    }

    pub fn refresh(&mut self, catalog: Catalog) -> Result<()> {
        let (
            Catalog::Server {
                room,
                device_id,
                items: before,
            },
            Catalog::Server {
                room: new_room,
                device_id: new_device,
                items,
            },
        ) = (self.catalog.as_ref(), &catalog)
        else {
            return Err(invalid());
        };
        if catalog.cast_at() != self.catalog.cast_at()
            || new_room != room
            || new_device != device_id
            || items.is_empty()
        {
            return Err(invalid());
        }
        // The wire reader already checked ordering, uniqueness and bounds.
        // Reject reassignment or reappearance of previously issued IDs.
        for item in items.iter().take_while(|i| i.id <= self.last) {
            let index = before
                .binary_search_by_key(&item.id, |old| old.id)
                .map_err(|_| invalid())?;
            if &before[index] != item {
                return Err(invalid());
            }
        }
        self.last = self.last.max(items.last().ok_or_else(invalid)?.id);
        self.catalog = Arc::new(catalog);
        Ok(())
    }
}
