//! Non-playing, bounded header inspection for the details screen.
//! The reader receives a byte stream. It cannot resolve adjacent media, open
//! URLs from playlists, launch the player or touch resume positions.
use super::{Event, engine};
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use open_player_core::tracks::{Choices, Descriptor, Label};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

type Handle = *mut c_void;
macro_rules! media_api {
    ($($key:ident: $name:ident($($ty:ty),*) -> $out:ty;)+) => {
        struct Reader {
            instance:Handle,
            $($key: unsafe extern "system" fn(Handle,$($ty),*) -> $out,)+
            _module:Library,
        }
        impl Reader {
            fn new()->Option<Self>{
                let path=super::runtime::metadata().ok()?;
                // SAFETY: Use only the installed library's C ABI as declared by
                // MediaInfoDLL.h. The loaded module outlives every function pointer.
                unsafe {
                    let library=Library::load_with_flags(path,
                        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR|LOAD_LIBRARY_SEARCH_DEFAULT_DIRS).ok()?;
                    let alloc=*library.get::<unsafe extern "system" fn()->Handle>(b"MediaInfo_New").ok()?;
                    $(let $key=*library.get(concat!("MediaInfo_",stringify!($name)).as_bytes()).ok()?;)+
                    let instance=alloc();
                    if instance.is_null(){return None}
                    Some(Self{instance,$($key,)+_module:library})
                }
            }
        }
    }
}
media_api! {
    init: Open_Buffer_Init(u64,u64)->usize;
    push: Open_Buffer_Continue(*const u8,usize)->usize;
    target: Open_Buffer_Continue_GoTo_Get()->u64;
    finish: Open_Buffer_Finalize()->usize;
    option: Option(*const u16,*const u16)->*const u16;
    get: Get(u32,usize,*const u16,u32,u32)->*const u16;
    count: Count_Get(u32,usize)->usize;
    close: Close()->();
    delete: Delete()->();
}
impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: This instance was allocated on this worker and has a single owner.
        unsafe {
            (self.close)(self.instance);
            (self.delete)(self.instance);
        }
    }
}
fn wide(key: &str) -> Vec<u16> {
    key.encode_utf16().chain(Some(0)).collect()
}
impl Reader {
    fn examine(&self, path: &Path, obsolete: &impl Fn() -> bool) -> Option<()> {
        let mut file = File::open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len() == 0 {
            return None;
        }
        let mut bytes = vec![0u8; 64 * 1024];
        let start = Instant::now();
        // SAFETY: The input slice and option strings live for the duration of
        // each synchronous call. File offsets are validated before seeking.
        unsafe {
            (self.option)(
                self.instance,
                wide("ParseSpeed").as_ptr(),
                wide("0.15").as_ptr(),
            );
            (self.option)(
                self.instance,
                wide("Language").as_ptr(),
                wide("raw").as_ptr(),
            );
            (self.init)(self.instance, meta.len(), 0);
            for _ in 0..64 {
                if obsolete() {
                    return None;
                }
                if start.elapsed() > Duration::from_secs(3) {
                    break;
                }
                let n = file.read(&mut bytes).ok()?;
                if n == 0 {
                    break;
                }
                if (self.push)(self.instance, bytes.as_ptr(), n) & 8 != 0 {
                    break;
                }
                let offset = (self.target)(self.instance);
                if offset != u64::MAX {
                    if offset >= meta.len() {
                        break;
                    }
                    file.seek(SeekFrom::Start(offset)).ok()?;
                    (self.init)(self.instance, meta.len(), offset);
                }
            }
            (self.finish)(self.instance);
        }
        Some(())
    }
    fn field(&self, kind: u32, index: usize, name: &str) -> String {
        // SAFETY: Get returns a NUL-terminated wide string valid until the next
        // operation. Copy a bounded prefix before making any other call.
        unsafe {
            let p = (self.get)(self.instance, kind, index, wide(name).as_ptr(), 1, 0);
            if p.is_null() {
                return String::new();
            }
            let mut len = 0usize;
            while len < 512 && *p.add(len) != 0 {
                len += 1
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
        }
    }
    fn streams(&self, audio: bool) -> Vec<Label> {
        let kind = if audio { 2 } else { 3 };
        // SAFETY: usize::MAX requests the count of streams of this kind.
        let count = unsafe { (self.count)(self.instance, kind, usize::MAX) }.min(256);
        (0..count)
            .map(|i| {
                let get = |key| self.field(kind, i, key);
                let role = get("ServiceKind").to_ascii_lowercase();
                let codec = format!(
                    "{} {} {}",
                    get("Format"),
                    get("Format_Commercial_IfAny"),
                    get("Format_AdditionalFeatures")
                );
                let channel = get("Channel(s)").parse::<i32>().unwrap_or_default();
                let layout = get("ChannelLayout");
                Descriptor {
                    language: get("Language"),
                    title: get("Title"),
                    codec,
                    channels: channel,
                    layout: if channel == 3 && layout.contains("LFE") {
                        "2.1".into()
                    } else {
                        layout
                    },
                    bitrate: get("BitRate").parse().unwrap_or_default(),
                    ad: get("VisualImpaired") == "Yes" || role.contains("visually impaired"),
                    cc: get("HearingImpaired") == "Yes" || role.contains("hearing impaired"),
                    ..Default::default()
                }
                .label(audio, i + 1)
            })
            .collect()
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Found {
    #[serde(skip)]
    seq: u64,
    id: i64,
    width: u32,
    height: u32,
    duration: i64,
    audio: Vec<Label>,
    text: Vec<Label>,
    #[serde(skip)]
    files: Vec<PathBuf>,
}
pub(super) fn remember_tracks(
    db: &open_player_core::Catalog,
    id: i64,
    status: &super::media::Playback,
) {
    let labels = |tracks: &[super::media::Track]| {
        tracks
            .iter()
            .filter(|t| t.id > 0)
            .map(|t| Label {
                name: t.name.clone(),
                language: String::new(),
                cc: t.name.contains("[CC]"),
                ad: t.name.contains("[AD]"),
                atmos: t.name.contains("Atmos"),
            })
            .collect::<Vec<_>>()
    };
    let snapshot = Found {
        id,
        width: status.width,
        height: status.height,
        duration: status.duration,
        audio: labels(&status.audio),
        text: labels(&status.subtitles),
        ..Default::default()
    };
    if (!snapshot.audio.is_empty() || !snapshot.text.is_empty())
        && let Ok(data) = serde_json::to_string(&snapshot)
    {
        db.stream_tracks(id, Some(&data));
    }
}
impl Found {
    fn inspect(
        seq: u64,
        id: i64,
        path: &Path,
        files: Vec<PathBuf>,
        cancel: &impl Fn() -> bool,
    ) -> Self {
        let mut result = Self {
            seq,
            id,
            ..Self::default()
        };
        if let Some(reader) = Reader::new()
            && reader.examine(path, cancel).is_some()
        {
            result.width = reader.field(1, 0, "Width").parse().unwrap_or(0);
            result.height = reader.field(1, 0, "Height").parse().unwrap_or(0);
            result.duration = reader.field(0, 0, "Duration").parse::<f64>().unwrap_or(0.) as i64;
            result.audio = reader.streams(true);
            result.text = reader.streams(false);
        }
        if !cancel() {
            result.files = engine::sidecars(path, files)
                .into_iter()
                .take(256)
                .collect()
        }
        result
    }
    fn as_json(&self, choices: &Choices) -> Value {
        let convert = |v: &Label, id: i32| {
            let mut value = json!(v);
            value["id"] = id.into();
            value
        };
        let list = |it: &[Label]| {
            it.iter()
                .enumerate()
                .map(|(i, v)| convert(v, i as i32 + 1))
                .collect::<Vec<_>>()
        };
        let mut subs = list(&self.text);
        for (i, path) in self.files.iter().enumerate() {
            let sub = open_player_core::Subtitle {
                name: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into(),
                location: String::new(),
            };
            let label = Descriptor {
                language: sub.language().unwrap_or_default().into(),
                title: sub.name,
                ..Default::default()
            }
            .label(false, i + 1);
            let mut entry = convert(&label, -2 - i as i32);
            entry["file"] = true.into();
            subs.push(entry)
        }
        let sub =
            choices.resolve_external(self.files.iter().map(|p| p.to_str().unwrap_or_default()));
        json!({"id":self.id,"width":self.width,"height":self.height,"duration":self.duration,
            "audio":list(&self.audio),"subtitles":subs,
            "selected":{"audio":if choices.audio>self.audio.len() as i32 {0}else{choices.audio},
                "subtitles":if sub>self.text.len() as i32 {0}else{sub}}})
    }
}
type Job = (u64, i64, PathBuf, Vec<PathBuf>);
pub(super) struct Inspector {
    sequence: Arc<AtomicU64>,
    tx: mpsc::Sender<Job>,
    last: Option<Box<Found>>,
}
impl Inspector {
    pub fn new(events: EventLoopProxy<Event>) -> Self {
        let sequence = Arc::new(AtomicU64::new(0));
        let latest = sequence.clone();
        let (tx, rx) = mpsc::channel::<Job>();
        thread::spawn(move || {
            while let Ok((seq, id, path, files)) = rx.recv() {
                let stale = || latest.load(Ordering::Relaxed) != seq;
                if stale() {
                    continue;
                }
                let found = Found::inspect(seq, id, &path, files, &stale);
                if !stale() && events.send_event(Event::Streams(Box::new(found))).is_err() {
                    break;
                }
            }
        });
        Self {
            sequence,
            tx,
            last: None,
        }
    }
    pub fn start(&mut self, id: i64, app: &super::App) {
        let seq = self.sequence.fetch_add(1, Ordering::Relaxed) + 1;
        self.last = None;
        if let Some(file) = app
            .items
            .iter()
            .find(|v| v.id == id && v.id != open_player_core::party::GUEST_ID)
        {
            let subs = app
                .db
                .subtitles(id)
                .unwrap_or_default()
                .into_iter()
                .map(|v| PathBuf::from(v.location))
                .collect();
            if file.is_stream() {
                let mut result = app
                    .db
                    .stream_tracks(id, None)
                    .and_then(|s| serde_json::from_str::<Found>(&s).ok())
                    .filter(|f| f.id == id)
                    .unwrap_or_default();
                result.id = id;
                result.seq = seq;
                result.files = subs;
                self.last = Some(Box::new(result));
                return;
            }
            let _ = self.tx.send((seq, id, PathBuf::from(&file.location), subs));
        }
    }
    pub fn saved(&self, id: i64, app: &super::App) -> Option<Value> {
        self.last
            .as_ref()
            .filter(|v| v.id == id)
            .map(|found| found.as_json(&app.db.choices(id).unwrap_or_default()))
    }
    pub fn receive(&mut self, found: Box<Found>, app: &super::App) -> Option<Value> {
        if found.seq != self.sequence.load(Ordering::Relaxed)
            || !app.items.iter().any(|v| v.id == found.id)
        {
            return None;
        }
        let value = found.as_json(&app.db.choices(found.id).unwrap_or_default());
        self.last = Some(found);
        Some(value)
    }
    pub fn select(&self, id: i64, data: &Value, app: &super::App) -> Option<Value> {
        let result = self.last.as_ref().filter(|r| r.id == id)?;
        let mut pref = app.db.choices(id).ok()?;
        let track = i32::try_from(data["track"].as_i64()?).ok()?;
        match data["kind"].as_str()? {
            "audio" if (0..=result.audio.len() as i32).contains(&track) => pref.audio = track,
            "subtitles"
                if (-1 - result.files.len() as i32..=result.text.len() as i32).contains(&track) =>
            {
                pref.subtitles = track;
                pref.external = if track < -1 {
                    Some(result.files[(-2 - track) as usize].to_str()?.to_string())
                } else {
                    None
                };
            }
            _ => return None,
        }
        app.db.set_choices(id, &pref).ok()?;
        Some(result.as_json(&pref))
    }
}
impl Drop for Inspector {
    fn drop(&mut self) {
        self.sequence.fetch_add(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the packaged metadata reader and the multilingual sample"]
    fn inspect_without_playback() {
        let path = PathBuf::from(std::env::var_os("OPEN_PLAYER_TRACKS").unwrap());
        let info = Found::inspect(1, 45, &path, vec![], &|| false);
        let value = info.as_json(&Choices::default());
        println!("{value}");
        assert!(info.width > 0 && info.height > 0 && info.duration > 0);
        assert_eq!(info.audio.len(), 4);
        assert_eq!(info.audio[0].name, "Tamil 5.1 (640kbps)");
        assert_eq!(info.audio[1].name, "Telugu 5.1 (640kbps)");
        assert_eq!(info.audio[2].name, "Hindi 5.1 (640kbps)");
        assert_eq!(info.audio[3].name, "English 5.1 (192kbps)");
        assert!(!value.to_string().contains("www."));
        assert_eq!(info.text.len(), 1);
    }
}
