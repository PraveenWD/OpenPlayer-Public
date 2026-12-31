//! Packaged controls. Only an opaque catalog ID reaches the artwork service.
//! The Windows video surface belongs to the native decoder, not the UI process.
use super::{
    Action, App, Command, Event, covers,
    online::TitleRoute,
    render::Pixels,
    settings::{GROUPS, Setting},
    thumbnail,
};
use open_player_core::{Item, facts::valid_id, party};
use serde_json::{Value, json};
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tao::{event_loop::EventLoopProxy, window::Window};
use wry::{
    RequestAsyncResponder, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    http::Response,
};

const HOME: &str = "openplayer://localhost/index.html";
const ORIGIN: &str = "https://openplayer.localhost/index.html";
type Files = Arc<RwLock<HashMap<i64, (PathBuf, Option<i64>)>>>;

fn screen_cast_notice(shell_result: isize) -> &'static str {
    if shell_result <= 32 {
        "Press Windows + K to choose a wireless display."
    } else {
        // The shell accepted the handoff. It does not report whether Windows
        // displayed the chooser or whether the user connected to a device.
        "Choose a wireless display in Windows. If the chooser doesn't appear, press Windows + K."
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Artwork {
    Card,
    Hero,
    Logo,
    Portrait,
    Scene,
    Seek(i64),
}

fn respond(reply: RequestAsyncResponder, mime: &str, bytes: Option<Cow<'static, [u8]>>) {
    let response = Response::builder()
        .status(if bytes.is_some() { 200 } else { 404 })
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(bytes.unwrap_or_default())
        .expect("fixed response headers");
    reply.respond(response);
}
fn art_request(path: &str) -> Option<(i64, Artwork)> {
    let (id, kind) = path.strip_prefix("/art/")?.split_once('/')?;
    let id = id.parse().ok().filter(|&id| id > 0)?;
    let art = match kind {
        "hero" => Artwork::Hero,
        "card" => Artwork::Card,
        "logo" => Artwork::Logo,
        "scene" => Artwork::Scene,
        "portrait" => Artwork::Portrait,
        _ => Artwork::Seek(
            kind.strip_prefix("at-")?
                .parse()
                .ok()
                .filter(|t| (0..=604_800_000).contains(t))?,
        ),
    };
    Some((id, art))
}
fn picture(
    path: &Path,
    scene: Option<i64>,
    art: Artwork,
    low: bool,
    playing: &AtomicBool,
) -> Option<Vec<u8>> {
    let image = match art {
        Artwork::Logo => None,
        Artwork::Seek(ms) if !low => thumbnail::keyframe(path, ms),
        Artwork::Seek(_) => None,
        Artwork::Portrait => thumbnail::portrait(path, low).map(thumbnail::trim_bars),
        Artwork::Scene => thumbnail::scene(path, scene?, low).map(thumbnail::trim_bars),
        Artwork::Hero => thumbnail::backdrop(path, low)
            .or_else(|| thumbnail::read(path))
            .or_else(|| super::media::still::decode(path, true, low, playing))
            .map(thumbnail::trim_bars),
        Artwork::Card => thumbnail::card(path, low, playing)
            .or_else(|| {
                if playing.load(Ordering::Relaxed) {
                    None
                } else {
                    super::media::still::decode(path, false, low, playing)
                }
            })
            .map(thumbnail::trim_bars),
    }?;
    to_png(image)
}

pub(super) fn to_png(
    Pixels {
        width,
        height,
        mut bgra,
    }: Pixels,
) -> Option<Vec<u8>> {
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let mut result = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut result, width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fastest);
        enc.write_header().ok()?.write_image_data(&bgra).ok()?;
    }
    Some(result)
}

enum CoverTask {
    SaveStream(i64, String),
    Read(i64, Artwork, RequestAsyncResponder),
    Forget(Option<i64>),
}
type Picture = (&'static str, Vec<u8>);
#[derive(Clone)]
struct MatchedTitle {
    route: TitleRoute,
    item: i64,
    title: String,
    faces: Vec<(String, String)>,
}
// The shelf can ask only for a poster. The current details screen is the
// only source of backdrop, title-logo and credited face grants.
#[derive(Default)]
struct Grants {
    focus: Option<MatchedTitle>,
    posters: VecDeque<MatchedTitle>,
    paused: bool,
    allow_cached: bool,
}
impl Grants {
    fn revoke(&mut self, changed: &HashSet<i64>) {
        self.posters.retain(|m| !changed.contains(&m.item));
        if self
            .focus
            .as_ref()
            .is_some_and(|m| changed.contains(&m.item))
        {
            self.focus = None;
        }
    }
    fn remember(&mut self, id: i64, imdb: &str, route: TitleRoute) {
        self.posters.retain(|m| m.item != id);
        if self.posters.len() >= 64 {
            self.posters.pop_front();
        }
        self.posters.push_back(MatchedTitle {
            item: id,
            title: imdb.to_owned(),
            route,
            faces: vec![],
        });
    }
    fn select(&self, id: i64, role: &str) -> Option<MatchedTitle> {
        if self.paused {
            return None;
        }
        if let Some(title) = self.focus.as_ref().filter(|m| m.item == id) {
            if role.starts_with("face-") && !title.faces.iter().any(|(label, _)| label == role) {
                return None;
            }
            return Some(title.clone());
        }
        if role != "poster" {
            return None;
        }
        self.posters.iter().find(|m| m.item == id).cloned()
    }
    fn current(&self, item: i64, title: &str, role: &str, route: TitleRoute) -> bool {
        if self.paused {
            return false;
        }
        if let Some(focus) = self.focus.as_ref().filter(|v| v.item == item) {
            return focus.route == route
                && focus.title == title
                && (!role.starts_with("face-") || focus.faces.iter().any(|(key, _)| key == role));
        }
        role == "poster"
            && self
                .posters
                .iter()
                .any(|m| m.item == item && m.title == title && m.route == route)
    }
}
type Match = Arc<RwLock<Grants>>;
type OnlineArt = (i64, String, RequestAsyncResponder);

// A separate queue keeps a slow network from blocking local thumbnails.
// Artwork URLs and hosts come exclusively from the verified native results.
fn matched_worker(allowed: Match, path: Option<PathBuf>) -> mpsc::SyncSender<OnlineArt> {
    let (tx, rx) = mpsc::sync_channel::<OnlineArt>(32);
    thread::spawn(move || {
        let db = path
            .filter(|p| p.is_file())
            .and_then(|p| open_player_core::Catalog::open(&p).ok());
        let mut images = VecDeque::<(String, String, Picture)>::new();
        while let Ok((id, role, reply)) = rx.recv() {
            // Disk hits need no network grant. The database joins the numeric
            // library ID to its current verified match, including offline.
            let cached_ok = || allowed.read().is_ok_and(|g| g.allow_cached && !g.paused);
            if cached_ok()
                && let Some((mime, bytes)) = db.as_ref().and_then(|c| c.shelf_image(id, &role))
                && cached_ok()
            {
                respond(reply, mime, Some(Cow::Owned(bytes)));
                continue;
            }
            let selected = allowed.read().ok().and_then(|m| m.select(id, &role));
            let Some(selected) = selected else {
                respond(reply, "image/png", None);
                continue;
            };
            let title = selected.title;
            let current = || {
                allowed
                    .read()
                    .is_ok_and(|m| m.current(id, &title, &role, selected.route))
            };
            let face = selected.faces.iter().find(|(name, _)| name == &role);
            let key = face.map_or(&role, |(_, url)| url);
            let cached = images
                .iter()
                .find(|(name, k, _)| *name == title && k == key)
                .map(|(_, _, p)| p.clone());
            let image = cached.or_else(|| {
                let loaded = if let Some((_, url)) = face {
                    super::online::face(selected.route, url, &current)?
                } else {
                    super::online::artwork(selected.route, &title, &role, &current)?
                };
                if face.is_none()
                    && current()
                    && let Some(c) = db.as_ref()
                {
                    let _ = c.store_shelf_image(id, &title, &role, &loaded.1);
                }
                if images.len() >= 6 {
                    images.pop_front();
                }
                images.push_back((title.clone(), key.clone(), loaded.clone()));
                Some(loaded)
            });
            match image {
                Some((mime, bytes)) if current() => respond(reply, mime, Some(Cow::Owned(bytes))),
                _ => respond(reply, "image/png", None),
            }
        }
    });
    tx
}
fn local_art(
    root: &Path,
    id: i64,
    path: &Path,
    scene: Option<i64>,
    art: Artwork,
    low: bool,
    playing: &AtomicBool,
) -> Option<Picture> {
    // Sidecars are already compressed. A new file is picked up on the next
    // visit even if the matching video hasn't changed.
    let role = match art {
        Artwork::Hero => Some("backdrop"),
        Artwork::Card | Artwork::Portrait => Some("poster"),
        Artwork::Logo => return covers::adjacent(path, "logo"),
        _ => None,
    };
    if let Some(image) = role.and_then(|kind| covers::adjacent(path, kind)) {
        return Some(image);
    }
    let key = match art {
        Artwork::Portrait => covers::key(root, id, path, "portrait-v2", low),
        Artwork::Card => covers::key(root, id, path, "card-v3", low),
        Artwork::Hero => covers::key(root, id, path, "hero-v2", low),
        _ => None,
    };
    if let Some(image) = key.as_deref().and_then(covers::read) {
        return Some(image);
    }
    if matches!(art, Artwork::Card | Artwork::Portrait)
        && !playing.load(Ordering::Relaxed)
        && let Some(image) = covers::embedded_poster(path)
    {
        if let Some(key) = key {
            let _ = covers::save(&key, &image.1, low);
        }
        return Some(image);
    }
    // Cached Explorer cards are available during playback without starting a second decoder.
    if playing.load(Ordering::Relaxed) && !matches!(art, Artwork::Seek(_) | Artwork::Card) {
        return None;
    }
    let png = picture(path, scene, art, low, playing)?;
    if let Some(key) = key
        && !playing.load(Ordering::Relaxed)
    {
        let _ = covers::save(&key, &png, low);
    }
    Some(("image/png", png))
}

// Host review stills stay in memory. A revoked grant also cancels a queued
// request. This worker cannot read the catalog by name or publish to peers.
fn review_worker(
    allowed: super::local_server::Reviews,
    playing: Arc<AtomicBool>,
) -> mpsc::SyncSender<(u32, RequestAsyncResponder)> {
    let (tx, rx) = mpsc::sync_channel::<(u32, RequestAsyncResponder)>(16);
    thread::spawn(move || {
        for (id, reply) in rx {
            let get = || {
                if playing.load(Ordering::Relaxed) {
                    return None;
                }
                let file = allowed.read().ok()?.get(&id)?.try_clone().ok()?;
                let image = open_player_core::local_list::sharing::preview(&file, |path| {
                    picture(path, None, Artwork::Card, true, &playing)
                })?;
                allowed
                    .read()
                    .ok()?
                    .contains_key(&id)
                    .then_some(Cow::Owned(image))
            };
            respond(reply, "image/png", get())
        }
    });
    tx
}

fn artwork_worker(
    root: PathBuf,
    lookup: Files,
    low: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    home: Option<&App>,
    db_path: Arc<std::sync::OnceLock<PathBuf>>,
) -> mpsc::SyncSender<CoverTask> {
    // Use WebView startup time for the first visible images. Never prefetch
    // when opening a movie directly. The first real request ends speculation.
    let first: Vec<_> = home
        .into_iter()
        .flat_map(|app| {
            let limit = if app.prefs.enabled(Setting::Low) {
                1
            } else {
                5
            };
            app.rows
                .iter()
                .take(limit)
                .enumerate()
                .filter_map(|(i, row)| {
                    let item = app.items.get(row.current)?;
                    let path = PathBuf::from(&item.location);
                    if !path.is_absolute() || item.location.starts_with(r"\\") {
                        return None;
                    }
                    Some((
                        item.id,
                        path,
                        if i == 0 { Artwork::Hero } else { Artwork::Card },
                    ))
                })
        })
        .collect();
    let (tx, rx) = mpsc::sync_channel::<CoverTask>(64);
    thread::spawn(move || {
        // Covers use the existing worker. Never open a stream URL from
        // library browsing or block the playback thread on DPAPI or SQLite.
        let catalog = std::sync::OnceLock::new();
        let stream_db = || {
            let path = db_path.get().filter(|p| p.is_file())?;
            catalog
                .get_or_init(|| open_player_core::Catalog::open(path).ok())
                .as_ref()
        };
        let mut pending = VecDeque::new();
        for (id, path, art) in first {
            match rx.try_recv() {
                Ok(job) => {
                    pending.push_back(job);
                    break;
                }
                Err(mpsc::TryRecvError::Disconnected) => return,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            if playing.load(Ordering::Relaxed) {
                break;
            }
            let _ = local_art(
                &root,
                id,
                &path,
                None,
                art,
                low.load(Ordering::Relaxed),
                &playing,
            );
        }
        loop {
            if pending.is_empty() {
                let Ok(job) = rx.recv() else { break };
                pending.push_back(job);
            }
            // The current title and the scrub frame outrank background cards.
            pending.extend(rx.try_iter().take(64 - pending.len()));
            let first = pending
                .iter()
                .position(|job| !matches!(job, CoverTask::Read(_, Artwork::Card, _)))
                .unwrap_or(0);
            match pending.remove(first).unwrap() {
                CoverTask::Forget(id) => covers::clear(&root, id),
                CoverTask::SaveStream(id, encoded) => {
                    if let Some(db) = stream_db()
                        && let Ok(image) = data_encoding::BASE64.decode(encoded.as_bytes())
                    {
                        db.save_stream_cover(id, &image, |v| {
                            super::torrent_picker::protect(v, true)
                        });
                    }
                }
                CoverTask::Read(id, art, reply) => {
                    let file = lookup.read().ok().and_then(|map| map.get(&id).cloned());
                    let found = file.and_then(|(path, t)| {
                        if path
                            .as_os_str()
                            .as_encoded_bytes()
                            .starts_with(b"opstream:")
                        {
                            if art != Artwork::Card {
                                return None;
                            }
                            return stream_db()?
                                .stream_card(id, |v| super::torrent_picker::protect(v, false));
                        }
                        local_art(
                            &root,
                            id,
                            &path,
                            t,
                            art,
                            low.load(Ordering::Relaxed),
                            &playing,
                        )
                    });
                    match found {
                        Some((mime, data)) => respond(reply, mime, Some(Cow::Owned(data))),
                        None => respond(reply, "image/png", None),
                    }
                }
            }
        }
    });
    tx
}

fn settings(app: &App) -> Value {
    Value::Array(GROUPS.iter().map(|(name,options)|{
        let values:Vec<_>=options.iter().filter(|v|v.available()).map(|&v|json!({
            "key":v.key(),"label":v.label(),"values":if v == Setting::Accent {json!(["Red",app.prefs.accent().unwrap_or_else(||"Custom".to_string())])}else{json!(v.values())},"index":app.prefs.get(v),"hint":v.hint()
        })).collect();
        json!({"name":name,"settings":values})
    }).collect())
}

fn local_video(item: &Item) -> bool {
    item.id > 0 && item.id != party::GUEST_ID && !item.audio_only
}

// Library updates deliberately omit file names, paths and session endpoints.
fn library_item(item: &Item) -> Value {
    let mut entry = json!({
        "id":item.id,"title":item.title,"season":item.season,"episode":item.episode,
        "position":item.position,"duration":item.duration,"finished":item.finished,
        "hidden":item.hidden,"audioOnly":item.audio_only,"stream":item.is_stream()
    });
    if item.is_stream()
        && let Some(bytes) = item.stream_bytes
    {
        entry["streamBytes"] = bytes.into();
    }
    if item.is_stream() && item.played > 0 {
        entry["streamed"] = true.into()
    }
    if local_video(item)
        && let Some(id) = item.metadata_id.as_deref().filter(|id| valid_id(id))
    {
        entry["metadataId"] = id.into();
    }
    entry
}

fn change_metadata(
    data: &Value,
    db: &open_player_core::Catalog,
    items: &mut [Item],
    rows: &[open_player_core::Row],
    online: bool,
    busy: bool,
) -> Result<HashSet<i64>, &'static str> {
    if busy {
        return Err("Close playback or the sharing session before changing the match.");
    }
    const INVALID: &str = "Invalid title match.";
    if data["action"] != "setMetadataId" || data.as_object().is_none_or(|o| o.len() != 3) {
        return Err(INVALID);
    }
    // Only an explicit null may clear the saved correction, including offline.
    let value = match data.get("value") {
        Some(Value::Null) => None,
        Some(Value::String(id)) if valid_id(id) => {
            if !online {
                return Err("Enable online title details to set a match.");
            }
            Some(id.as_str())
        }
        _ => return Err(INVALID),
    };
    let id = data["id"].as_i64().ok_or(INVALID)?;
    let index = items
        .iter()
        .position(|v| v.id == id && local_video(v))
        .ok_or(INVALID)?;
    let row = rows
        .iter()
        .find(|r| r.entries.contains(&index))
        .ok_or(INVALID)?;
    if !row
        .entries
        .iter()
        .all(|&i| items.get(i).is_some_and(local_video))
    {
        return Err(INVALID);
    }
    db.set_metadata_id(id, value)
        .map_err(|_| "Could not save the title match.")?;
    // The database uses the same series grouping. Update this snapshot in
    // place so progress, row order and the selected episode stay unchanged.
    let mut changed = HashSet::with_capacity(row.entries.len());
    for &i in &row.entries {
        items[i].metadata_id = value.map(str::to_owned);
        changed.insert(items[i].id);
    }
    Ok(changed)
}

#[derive(Debug, PartialEq)]
enum PlaybackTool {
    RepeatRange(Option<[i64; 2]>),
    Marks(Option<(i64, bool)>),
}

// Missing both endpoints means clear. A missing single endpoint, null,
// non-integer or extra argument must never cancel an existing selection.
fn playback_tool(
    data: &Value,
    active: Option<i64>,
    status: &super::media::Playback,
    sample: bool,
    in_room: bool,
) -> Option<PlaybackTool> {
    let id = data.get("id")?.as_i64()?;
    if id <= 0
        || id == party::GUEST_ID
        || active != Some(id)
        || sample
        || in_room
        || !status.seekable
        || status.duration <= 0
        || !matches!(status.state, "playing" | "paused")
    {
        return None;
    }
    match (data.get("action")?.as_str()?, data.as_object()?.len()) {
        ("repeatRange", 2) => Some(PlaybackTool::RepeatRange(None)),
        ("repeatRange", 4) => {
            let range = [data.get("start")?.as_i64()?, data.get("end")?.as_i64()?];
            super::media::valid_repeat_range(range, status.duration)
                .then_some(PlaybackTool::RepeatRange(Some(range)))
        }
        ("marks", 2) => Some(PlaybackTool::Marks(None)),
        ("marks", 4) => {
            let position = data.get("position")?.as_i64()?;
            let keep = data.get("keep")?.as_bool()?;
            (0..=status.duration.min(604_800_000))
                .contains(&position)
                .then_some(PlaybackTool::Marks(Some((position, keep))))
        }
        _ => None,
    }
}

fn marker_response(
    db: &open_player_core::Catalog,
    id: i64,
    change: Option<(i64, bool)>,
) -> Option<Value> {
    if let Some((position, keep)) = change {
        db.set_bookmark(id, position, keep).ok()?;
    }
    let times = db.bookmarks(id).ok()?;
    Some(json!({"marks":{"id":id,"times":times}}))
}

// Only a Watch Party has a shared playback clock. Local Server guests
// have the same playback controls as a local file. Both use GUEST_ID.
fn playback_message(data: &mut Value, session: Option<i64>, media: Option<u32>) -> bool {
    let Some(object) = data.as_object_mut() else {
        return false;
    };
    // Strip the optional origin only after validating it. The action-specific
    // parsers below retain their normal strict payload size and shape checks.
    if let Some(origin) = object.remove("mediaId")
        && !media.is_some_and(|current| origin.as_u64() == Some(u64::from(current)))
    {
        return false;
    }
    let Some(action) = data["action"].as_str() else {
        return false;
    };
    if session == Some(party::GUEST_ID)
        && matches!(
            action,
            "pause" | "mediaPlaying" | "seek" | "seekBy" | "rate" | "boost" | "frame" | "sleep"
        )
    {
        return false;
    }
    // A different file needs an explicit exit from Watch Party or an
    // authenticated serverPlay. A stale local button must not end a room.
    if (session.is_some() || media.is_some())
        && matches!(
            action,
            "play"
                | "restart"
                | "playList"
                | "nextEpisode"
                | "queueMovie"
                | "playNextMovie"
                | "preview"
                | "open"
                | "folder"
                | "scan"
        )
    {
        return false;
    }
    !((session == Some(party::GUEST_ID) || media.is_some()) && action == "subtitle")
}

fn track_command(
    data: &Value,
    active: Option<i64>,
    status: &super::media::Playback,
    sample: bool,
) -> Option<Command> {
    let item = active.filter(|id| *id > 0)?;
    if sample || !matches!(status.state, "playing" | "paused") || data.as_object()?.len() != 3 {
        return None;
    }
    let track = i32::try_from(data.get("id")?.as_i64()?).ok()?;
    match data.get("action")?.as_str()? {
        "videoTrack" if data.get("item")?.as_i64()? == item && track > 0 => status
            .video
            .iter()
            .any(|v| v.id == track)
            .then_some(Command::VideoTrack { item, track }),
        "track" => {
            let (audio, list) = match data.get("kind")?.as_str()? {
                "audio" => (true, &status.audio),
                "subtitles" => (false, &status.subtitles),
                _ => return None,
            };
            list.iter()
                .any(|t| t.id == track)
                .then_some(Command::Track(audio, track))
        }
        _ => None,
    }
}

fn video(app: &App, in_room: bool) -> Value {
    let Some(id) = app.active else {
        return Value::Null;
    };
    let s = &app.status;
    if app.sample {
        return json!({"id":id,"sample":true,"state":s.state});
    }
    let mut body = json!(s);
    body["id"] = json!(id);
    body["volumeLimit"] = json!(app.volume_limit());
    body["lightAvailable"] = json!(s.light_available);
    if in_room {
        // A status event queued just before sharing must not resurrect a loop.
        body["repeatRange"] = Value::Null;
    }
    if id == party::GUEST_ID {
        body["sharedTitle"] = json!(app.items.get(app.selected).map(|v| &v.title));
        body["audioOnly"] = json!(app.items.get(app.selected).is_some_and(|v| v.audio_only));
    }
    body["sample"] = json!(app.sample);
    if let Some(list) = &app.playlist {
        body["listId"] = json!(list.id);
    }
    body["pictureSize"] = json!(app.fit);
    body["rate"] = json!(app.speed);
    body["sleepSeconds"] = json!(app.sleep_seconds());
    body["boost"] = json!(app.boost);
    body["fps"] = json!(s.source_fps);
    body["info"] = json!([
        [
            "Video",
            format!("{} × {}  ·  {:.2} fps", s.width, s.height, s.source_fps)
        ],
        ["Decoder", s.decoder],
        [
            "Display",
            if s.display_fps > 0. {
                format!("{:.2} Hz", s.display_fps)
            } else {
                String::new()
            }
        ],
        ["Frame timing", s.frame_timing],
        [
            "Measured speed",
            s.measured_speed
                .map(|speed| format!("{speed:.2}×"))
                .unwrap_or_default()
        ],
        ["Decoded format", s.pixel_format],
        ["Source transfer", s.transfer],
        ["Renderer target", s.target_transfer],
        ["Picture filter", s.picture_filter],
        [
            "Dropped frames",
            match (s.lost, s.decoder_drops, s.renderer_drops) {
                (Some(total), Some(decoder), Some(renderer)) =>
                    format!("{total}  ·  {decoder} decoder, {renderer} renderer"),
                _ if s.width > 0 => "Unavailable".to_owned(),
                _ => String::new(),
            }
        ],
        [
            "A/V clock difference",
            s.av_sync_ms
                .map(|ms| if ms != 0. && ms.abs() < 0.01 {
                    "Under 0.01 ms".to_string()
                } else {
                    format!("{ms:+.2} ms")
                })
                .unwrap_or_default()
        ],
        ["Audio source", s.audio_source],
        ["Audio output", s.audio_output],
        ["Audio driver", s.audio_driver],
        ["Spatial audio", s.spatial]
    ]);
    body
}
pub(super) struct Interface {
    pub(super) view: WebView,
    files: Files,
    covers: mpsc::SyncSender<CoverTask>,
    matched: Match,
    shelf_path: Arc<std::sync::OnceLock<PathBuf>>,
    inspector: super::probe::Inspector,
    inspecting: Option<i64>,
    low: Arc<AtomicBool>,
    playing: Arc<AtomicBool>,
    deadline: Option<Instant>,
    library_dirty: bool,
    last_video: Value,
    last_facts: Value,
    last_notice: Option<Instant>,
    scanning_library: bool,
    events: EventLoopProxy<Event>,
    connection: u64,
    connecting: bool,
    // A room started in the player must stay tied to that local file.
    pending_moment: Option<(i64, i64)>,
    scanning_rooms: bool,
    refreshing_library: bool,
    session_id: Option<i64>,
    server: super::local_server::Server,
    torrents: super::torrent_picker::Picker,
    session_changes: u64,
    sync_at: Instant,
    dirty: bool,
}
impl Interface {
    pub(super) fn new(
        window: &Window,
        proxy: EventLoopProxy<Event>,
        dir: PathBuf,
        home: Option<&App>,
    ) -> wry::Result<Self> {
        let files = Files::default();
        let lookup = files.clone();
        let low = Arc::new(AtomicBool::new(
            home.is_some_and(|app| app.prefs.enabled(Setting::Low)),
        ));
        let low_memory = low.clone();
        let playing = Arc::new(AtomicBool::new(false));
        let in_player = playing.clone();
        let shelf_path = Arc::new(std::sync::OnceLock::<PathBuf>::new());
        let covers = artwork_worker(
            dir.join("Posters-v1"),
            lookup,
            low_memory,
            in_player,
            home,
            shelf_path.clone(),
        );
        let tx = covers.clone();
        let matched = Match::default();
        let allowed = matched.clone();
        let persisted = shelf_path.clone();
        let server = super::local_server::Server::default();
        let authorized = server.reviews.clone();
        let reviewing = playing.clone();
        let review_queue = std::sync::OnceLock::new();
        let network = std::sync::OnceLock::new();
        let actors = std::sync::OnceLock::new();
        let posters = std::sync::OnceLock::new();
        let events = proxy.clone();
        let mut context = WebContext::new(Some(dir));
        let view = WebViewBuilder::new_with_web_context(&mut context)
            .with_transparent(true)
            .with_incognito(true)
            .with_https_scheme(true)
            .with_devtools(false)
            .with_hotkeys_zoom(false)
            .with_browser_accelerator_keys(false)
            .with_default_context_menus(false)
            .with_general_autofill_enabled(false)
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_navigation_handler(|url| url == HOME || url == ORIGIN)
            .with_asynchronous_custom_protocol("openplayer".into(), move |_, request, reply| {
                let uri = request.uri();
                if request.method() != "GET" || uri.host() != Some("localhost") {
                    return respond(reply, "text/plain", None);
                }
                let (mime, body): (&str, &'static [u8]) = match uri.path() {
                    "/index.html" => (
                        "text/html; charset=utf-8",
                        include_bytes!("../../Ui/build/index.html"),
                    ),
                    "/focus.js" => (
                        "text/javascript; charset=utf-8",
                        include_bytes!("../../Ui/build/focus.js"),
                    ),
                    "/licences.js" => (
                        "text/javascript; charset=utf-8",
                        include_bytes!("../../Ui/build/licences.js"),
                    ),
                    "/app.js" => (
                        "text/javascript; charset=utf-8",
                        include_bytes!("../../Ui/build/app.js"),
                    ),
                    "/app.css" => (
                        "text/css; charset=utf-8",
                        include_bytes!("../../Ui/build/app.css"),
                    ),
                    "/open-player.png" => (
                        "image/png",
                        include_bytes!("../../Ui/assets/open-player.png"),
                    ),
                    path => {
                        if let Some((id, role)) = path
                            .strip_prefix("/matched/")
                            .and_then(|s| s.split_once('/'))
                            && let Ok(id) = id.parse::<i64>()
                            && (matches!(role, "logo" | "poster" | "backdrop")
                                || role.strip_prefix("face-").is_some_and(|n| {
                                    n.len() == 1 && n.as_bytes()[0].is_ascii_digit()
                                }))
                        {
                            let queue = if role == "poster" {
                                &posters
                            } else if role.starts_with("face-") {
                                &actors
                            } else {
                                &network
                            };
                            let tx = queue.get_or_init(|| {
                                matched_worker(
                                    allowed.clone(),
                                    (!role.starts_with("face-"))
                                        .then(|| persisted.get().cloned())
                                        .flatten(),
                                )
                            });
                            if let Err(
                                mpsc::TrySendError::Full((_, _, reply))
                                | mpsc::TrySendError::Disconnected((_, _, reply)),
                            ) = tx.try_send((id, role.to_owned(), reply))
                            {
                                respond(reply, "image/png", None);
                            }
                            return;
                        }
                        if let Some(id) = path
                            .strip_prefix("/review/")
                            .and_then(|n| n.parse::<u32>().ok())
                            .filter(|id| *id > 0)
                        {
                            let queue = review_queue.get_or_init(|| {
                                review_worker(authorized.clone(), reviewing.clone())
                            });
                            if let Err(
                                mpsc::TrySendError::Full((_, reply))
                                | mpsc::TrySendError::Disconnected((_, reply)),
                            ) = queue.try_send((id, reply))
                            {
                                respond(reply, "image/png", None)
                            }
                            return;
                        }
                        if let Some((id, art)) = art_request(path) {
                            if let Err(
                                mpsc::TrySendError::Full(CoverTask::Read(_, _, reply))
                                | mpsc::TrySendError::Disconnected(CoverTask::Read(_, _, reply)),
                            ) = tx.try_send(CoverTask::Read(id, art, reply))
                            {
                                respond(reply, "image/png", None);
                            }
                            return;
                        }
                        return respond(reply, "text/plain", None);
                    }
                };
                respond(reply, mime, Some(Cow::Borrowed(body)));
            })
            .with_ipc_handler(move |req| {
                if (req.body().len() <= 4096
                    || (req.body().len() <= open_player_core::torrent::MAX_LINK + 256
                        && [r#"{"action":"magnetOnce","#, r#"{"action":"streamLink","#]
                            .iter()
                            .any(|prefix| req.body().starts_with(prefix))))
                    && matches!(req.uri().to_string().as_str(), HOME | ORIGIN)
                {
                    let _ = proxy.send_event(Event::Interface(req.into_body()));
                }
            })
            .with_url(HOME)
            .build(window)?;
        Ok(Self {
            view,
            files,
            covers,
            matched,
            shelf_path,
            inspector: super::probe::Inspector::new(events.clone()),
            inspecting: None,
            low,
            playing,
            deadline: Some(Instant::now() + Duration::from_secs(12)),
            library_dirty: true,
            last_video: Value::Null,
            last_facts: Value::Null,
            last_notice: None,
            scanning_library: false,
            events,
            connection: 0,
            connecting: false,
            pending_moment: None,
            scanning_rooms: false,
            refreshing_library: false,
            session_id: None,
            server,
            torrents: Default::default(),
            session_changes: 0,
            sync_at: Instant::now(),
            dirty: true,
        })
    }

    pub(super) fn torrent_selected(&mut self, serial: u64, result: super::torrent_picker::Picked) {
        if let Some(data) = self.torrents.selected(serial, result) {
            self.emit(&json!({"torrent":data}));
        }
    }

    pub(super) fn refresh_languages(&mut self, id: i64, app: &App) {
        if self.inspecting == Some(id) {
            self.inspector.start(id, app);
            self.emit(&json!({"streams":null}));
        }
    }
    pub(super) fn streams(&mut self, found: Box<super::probe::Found>, app: &App) {
        if let Some(value) = self.inspector.receive(found, app) {
            self.emit(&json!({"streams":value}))
        }
    }
    pub(super) fn poster_result(&mut self, result: super::online::PosterResult, app: &mut App) {
        let Some((id, summary)) = app.online.poster_result(result, &app.items) else {
            return;
        };
        let imdb = &summary.id;
        if !app.prefs.enabled(Setting::Online)
            || app.online.offline
            || (app.active.is_some() && !app.sample)
        {
            return;
        }
        if let Ok(mut grants) = self.matched.write() {
            if grants.paused
                || grants
                    .focus
                    .as_ref()
                    .is_some_and(|f| f.item == id && &f.title != imdb)
            {
                return;
            }
            let Some(video) = app.items.iter().find(|v| v.id == id) else {
                return;
            };
            grants.remember(id, imdb, TitleRoute::for_item(video));
        } else {
            return;
        }
        let _ = app.db.remember_shelf(
            id,
            imdb,
            &summary.genres,
            &summary.year,
            &summary.release_date,
            false,
        );
        self.emit(
            &json!({"posterMatch":{"id":id,"imdb":imdb,"genres":summary.genres,
            "year":summary.year,"releaseDate":summary.release_date}}),
        );
    }

    fn poster_batch(&mut self, data: &Value, app: &mut App) {
        if !app.prefs.enabled(Setting::Online)
            || app.online.offline
            || (app.active.is_some() && !app.sample)
        {
            return;
        }
        let Some(ids) = data
            .get("ids")
            .and_then(Value::as_array)
            .filter(|ids| !ids.is_empty() && ids.len() <= 16)
        else {
            return;
        };
        if data.as_object().is_none_or(|o| o.len() != 2) {
            return;
        }
        for id in ids.iter().filter_map(Value::as_i64) {
            if id <= 0 || id == party::GUEST_ID {
                continue;
            }
            let Some(item) = app.items.iter().find(|v| v.id == id && !v.audio_only) else {
                continue;
            };
            if let Some(imdb) = item.metadata_id.as_deref().filter(|s| valid_id(s)) {
                if let Ok(mut grants) = self.matched.write() {
                    grants.remember(id, imdb, TitleRoute::for_item(item));
                }
                let _ = app.db.remember_shelf(id, imdb, "", "", "", false);
                self.emit(&json!({"posterMatch":{"id":id,"imdb":imdb}}));
                // A manual art grant contains no genre. Complete its labels
                // using only the corrected public ID on the shelf worker.
                app.online.queue_poster(item, &self.events);
                continue;
            }
            let cached = self
                .matched
                .read()
                .ok()
                .and_then(|g| g.select(id, "poster"));
            if let Some(m) = cached {
                self.emit(&json!({"posterMatch":{"id":id,"imdb":m.title}}));
            }
            app.online.queue_poster(item, &self.events);
        }
    }

    fn send_server_state(&self, app: &mut App, state: Value) {
        app.cast_audio(
            state["castSourceId"]
                .as_i64()
                .filter(|&id| id > 0 && state["role"] == "host" && state["senderMuted"] == true),
        );
        self.emit(&json!({"server":state}));
    }

    pub(super) fn server_reply(
        &mut self,
        ticket: u64,
        reply: super::local_server::Reply,
        app: &mut App,
    ) {
        let starting = matches!(&reply, super::local_server::Reply::Connected(Ok(_)));
        if self.server.finish(ticket, reply) {
            let state = self.server.snapshot();
            if starting
                && state["role"] == "host"
                && !app.sample
                && app.status.state == "playing"
                && state["castSourceId"]
                    .as_i64()
                    .is_some_and(|id| app.active == Some(id))
            {
                app.send(Command::Pause(true));
            }
            self.send_server_state(app, state);
        }
    }

    pub(super) fn nearby(&mut self, rooms: Value) {
        self.scanning_rooms = false;
        if !self.connecting && self.session_id.is_none() {
            self.emit(&json!({"nearby":rooms}));
        }
    }

    fn scan_rooms(&mut self) {
        if self.scanning_rooms || self.connecting || self.session_id.is_some() {
            return;
        }
        self.scanning_rooms = true;
        self.emit(&json!({"nearby":{"rooms":[],"scanning":true}}));
        let proxy = self.events.clone();
        thread::spawn(move || {
            let _ = proxy.send_event(Event::Nearby(party::discover()));
        });
    }

    fn end_room(&mut self) {
        self.connection = self.connection.wrapping_add(1);
        self.session_id = None;
        self.connecting = false;
        self.pending_moment = None;
        party::replace(None);
        self.emit(&json!({"party":{"role":"off"}}));
    }

    fn can_share(app: &App, id: i64, at: i64) -> bool {
        id > 0
            && id != party::GUEST_ID
            && app.active == Some(id)
            && !app.sample
            && app.status.seekable
            && matches!(app.status.state, "paused" | "playing")
            && (0..app.status.duration).contains(&at)
    }

    fn share_at(&mut self, app: &mut App, at: i64) {
        // Publish the frozen clock before revealing the code. Do not reopen
        // the file, lose track choices, or advance while guests pair.
        app.repeat_range(None);
        app.send(Command::Pause(true));
        app.seek(at);
        party::with_room(|room| room.sync(at, false, app.speed));
        self.sync_at = Instant::now() + Duration::from_millis(400);
        self.dirty = true;
    }

    fn request_room(&mut self, role: &str, id: i64, data: &Value, app: &mut App) {
        if self.connecting {
            return;
        }
        let moment = if role == "shareMoment" {
            let Some(at) = data["position"]
                .as_i64()
                .filter(|&t| Self::can_share(app, id, t))
            else {
                return;
            };
            if self.session_id == Some(id) {
                self.share_at(app, at);
                return;
            }
            Some((id, at))
        } else {
            None
        };
        if self.session_id.is_some() || (moment.is_none() && app.active.is_some()) {
            return;
        }
        let stream = super::stream::current_ticket();
        if stream.is_some() && moment.is_none() {
            return;
        }
        let selected = app
            .items
            .iter()
            .find(|v| v.id == id && v.is_stream() == stream.is_some())
            .map(|v| (v.location.clone(), v.title.clone(), v.audio_only));
        let host = role == "host" || moment.is_some();
        let group = host && data["chat"] == true;
        if host && selected.is_none() {
            return;
        }
        let room = data["room"].as_str().unwrap_or_default();
        let code = data["code"].as_str().unwrap_or_default();
        if !host && (room.len() != 6 || code.len() != 8) {
            return;
        }
        if moment.is_some() {
            // Stop a loop immediately, including while the room is starting.
            app.repeat_range(None);
        }
        let invitation = zeroize::Zeroizing::new(format!("{room}/{code}"));
        self.connection = self.connection.wrapping_add(1);
        let seq = self.connection;
        self.connecting = true;
        self.pending_moment = moment;
        self.emit(&json!({"party":{"role":"off","connecting":true}}));
        let proxy = self.events.clone();
        thread::spawn(move || {
            let result = if host {
                let (path, title, audio_only) = selected.expect("selected host file");
                match stream {
                    Some(key) => party::Room::host_stream(key, &title, None, audio_only),
                    None => std::fs::File::open(path)
                        .and_then(|f| party::Room::host_media(f, &title, audio_only)),
                }
                .and_then(|room| {
                    if group {
                        room.enable_chat()?;
                    }
                    Ok(room)
                })
                .map_err(|_| {
                    "Check that the video is ready and connect to Wi-Fi first.".to_string()
                })
            } else {
                party::Room::join(&invitation).map_err(|_| {
                    "Could not join. Check the code or ask the host for a new one.".to_string()
                })
            };
            let _ = proxy.send_event(Event::Room(seq, id, result.map(Box::new)));
        });
    }
    pub(super) fn room_ready(
        &mut self,
        seq: u64,
        id: i64,
        result: Result<Box<party::Room>, String>,
        app: &mut App,
        window: &Window,
    ) {
        if seq != self.connection {
            return;
        }
        self.connecting = false;
        let moment = self.pending_moment.take();
        if !Self::request_current(app, moment) {
            self.end_room();
            return;
        }
        let room = match result {
            Ok(room) => room,
            Err(text) => {
                self.emit(&json!({"party":{"role":"off","message":text}}));
                return;
            }
        };
        let index = if room.is_guest() {
            let title = room.title();
            app.items.push(open_player_core::Item {
                stream_bytes: None,
                id: party::GUEST_ID,
                name: "Session".into(),
                location: super::stream::new_uri(),
                title,
                metadata_id: None,
                season: None,
                episode: None,
                position: 0,
                duration: 0,
                played: 0,
                hidden: false,
                audio_only: room.audio_only(),
                finished: false,
            });
            app.items.len() - 1
        } else if let Some(index) = app.items.iter().position(|v| v.id == id) {
            index
        } else {
            self.end_room();
            return;
        };
        self.session_id = Some(app.items[index].id);
        app.playlist = None;
        self.session_changes = 0;
        let status = room.status();
        party::replace(Some(*room));
        if let Some((_, at)) = moment {
            self.share_at(app, at);
        } else {
            self.sync_at = Instant::now();
            app.open(index, window, false, id == 0);
        }
        self.emit(&json!({"party":status}));
        self.dirty = true;
    }
    fn request_current(app: &App, moment: Option<(i64, i64)>) -> bool {
        match moment {
            Some((id, at)) => Self::can_share(app, id, at),
            None => app.active.is_none(),
        }
    }
    pub(super) fn sync_room(&mut self, app: &mut App, window: &Window) -> Option<Instant> {
        let (changed, deadline) = self.server.poll(app, window);
        if changed {
            self.send_server_state(app, self.server.snapshot());
            self.dirty = true;
        }
        if deadline.is_some() {
            return deadline;
        }
        let now = Instant::now();
        if self.connecting && !Self::request_current(app, self.pending_moment) {
            self.end_room();
            return None;
        }
        let id = self.session_id?;
        if app.active != Some(id) || app.status.state == "ended" {
            self.end_room();
            return None;
        }
        if now < self.sync_at {
            return Some(self.sync_at);
        }
        self.sync_at = now + Duration::from_millis(400);
        let s = &app.status;
        let result = party::with_room(|room| {
            if !room.alive() {
                return None;
            }
            let change = if matches!(s.state, "paused" | "playing") {
                let ms = s.time;
                room.sync(
                    ms,
                    s.state == "playing",
                    if app.boost { 2. } else { app.speed },
                )
            } else {
                party::Adjustment::default()
            };
            let changes = room.changes();
            if room.code_changed() || self.session_changes != changes {
                self.session_changes = changes;
                self.emit(&json!({"party":room.status()}));
            }
            Some(change)
        })
        .flatten();
        if let Some(change) = result {
            if let Some(t) = change.seek {
                app.seek(t);
            }
            if let Some(pause) = change.pause {
                app.send(Command::Pause(pause));
            }
            if let Some(rate) = change.speed {
                app.speed = rate;
                app.send(Command::Rate(rate));
            }
        } else {
            self.end_room();
            if id == party::GUEST_ID {
                app.stop(window);
            }
            app.notify("Local session ended", window);
            self.dirty = true;
            return None;
        }
        Some(self.sync_at)
    }
    pub(super) fn loading_until(&self) -> Option<Instant> {
        self.deadline
    }
    pub(super) fn changed(&mut self, library: bool) {
        self.dirty = true;
        self.library_dirty |= library;
    }
    pub(super) fn cue(&self, id: i64, request: u32, stamp: Option<(i64, u32)>) {
        self.emit(&json!({"cue":{"id":id,"request":request,"stamp":stamp}}));
    }
    pub(super) fn review_stream(&self, id: i64) {
        self.emit(&json!({"streamReview":id}));
    }
    pub(super) fn stream_art(&self, id: i64, image: String) {
        self.emit(&json!({"streamArt":{"id":id,"mime":"image/png","body":image}}));
        let _ = self.covers.try_send(CoverTask::SaveStream(id, image));
    }
    fn emit(&self, value: &Value) {
        let _ = self
            .view
            .evaluate_script(&format!("window.playerEvent&&window.playerEvent({value})"));
    }
    pub(super) fn flush(&mut self, app: &App) {
        self.playing.store(
            app.active.is_some() && app.status.state != "ended",
            Ordering::Relaxed,
        );
        self.low
            .store(app.prefs.enabled(Setting::Low), Ordering::Relaxed);
        if self.deadline.is_some() {
            return;
        }
        if !self.library_dirty && self.scanning_library != app.scanning {
            self.scanning_library = app.scanning;
            self.emit(&json!({"scanningLibrary":app.scanning}));
        }
        if let Some((text, until)) = &app.notice
            && self.last_notice != Some(*until)
        {
            self.last_notice = Some(*until);
            self.emit(&json!({"notice":text}));
        }
        if !self.dirty && !self.library_dirty && app.active == self.last_video["id"].as_i64() {
            return;
        }
        self.dirty = false;
        if self.shelf_path.get().is_none()
            && let Some(path) = app.db.shelf_database()
        {
            let _ = self.shelf_path.set(path);
        }
        if let Ok(mut grants) = self.matched.write() {
            if !app.prefs.enabled(Setting::Online) || app.online.offline {
                *grants = Grants::default()
            } else {
                if self.library_dirty {
                    grants.posters.retain(|m| {
                        app.items.iter().any(|v| {
                            v.id == m.item && !v.audio_only && TitleRoute::for_item(v) == m.route
                        })
                    });
                }
            }
            grants.allow_cached = app.prefs.enabled(Setting::Online);
            grants.paused = app.active.is_some() && !app.sample;
        }
        if self.library_dirty
            || (app.active.is_none()
                && !self.last_video.is_null()
                && self.last_video["sample"] != true)
        {
            let scenes = app.db.scenes().unwrap_or_default();
            if let Ok(mut files) = self.files.write() {
                files.clear();
                files.extend(app.items.iter().map(|v| {
                    (
                        v.id,
                        (PathBuf::from(&v.location), scenes.get(&v.id).copied()),
                    )
                }));
            }
            let items: Vec<_> = app.items.iter().map(library_item).collect();
            let matches = if app.prefs.enabled(Setting::Online) {
                app.db.shelf_matches().unwrap_or_default()
            } else {
                vec![]
            };
            // Commit new rows and scan completion in the same WebView update.
            self.scanning_library = app.scanning;
            self.emit(&json!({"scanningLibrary":app.scanning,"playlists":app.db.playlists().unwrap_or_default(),"library":{"items":items,"matches":matches,"scenes":scenes,"rows":app.rows,"shelves":open_player_core::shelves(&app.items,&app.rows)}}));
            self.library_dirty = false;
        }
        if app.active.is_none()
            || app.controls && !app.sample
            || self.last_video["sample"] != app.sample
            || app.status.state != "playing"
            || (!app.sample
                && app.status.duration > 0
                && app.status.duration - app.status.time <= 15_000)
            || self.last_video["state"] != "playing"
            || self.last_video["buffering"] != app.status.buffering
            || app.active != self.last_video["id"].as_i64()
            || self.server.playing().map(u64::from) != self.last_video["mediaId"].as_u64()
            || self.last_video["boost"] != app.boost
            || (app.active.is_some() && !app.sample && self.last_video["pictureSize"] != app.fit)
            || self.last_video["repeatRange"].is_array() != app.status.repeat_range.is_some()
        {
            let mut status = video(app, self.connecting || self.session_id.is_some());
            if app.active == Some(party::GUEST_ID)
                && let Some(media) = self.server.playing()
            {
                status["localServer"] = true.into();
                status["mediaId"] = media.into();
            }
            if app.active.is_some()
                && let Some(reader) = super::stream::current_reader()
            {
                status["torrent"] = true.into();
                if status["state"] == "loading" {
                    status["openingMessage"] = reader.opening_message().into();
                }
            }
            if status != self.last_video {
                self.emit(&json!({"video":status}));
                self.last_video = status;
            }
        }
        if app.active.is_none() || app.sample {
            let facts = json!({"id":app.facts_for,"detail":app.online.details,"offline":app.online.offline,"pending":app.online.pending});
            if self.last_facts != facts {
                // Resolve explicitly selected poster files independently of the
                // catalogue. A failed synopsis must not suppress manual artwork.
                let focused = app
                    .facts_for
                    .and_then(|id| app.items.iter().find(|v| v.id == id && local_video(v)));
                let manual = focused
                    .filter(|_| app.prefs.enabled(Setting::Online) && !app.online.offline)
                    .and_then(|v| Some((v, v.metadata_id.as_deref().filter(|s| valid_id(s))?)));
                if let Ok(mut current) = self.matched.write() {
                    current.focus = focused
                        .zip(app.online.details.as_ref())
                        .filter(|_| app.prefs.enabled(Setting::Online) && !app.online.offline)
                        .map(|(video, detail)| MatchedTitle {
                            route: TitleRoute::for_item(video),
                            item: video.id,
                            title: detail.id.clone(),
                            faces: detail
                                .portraits
                                .iter()
                                .map(|photo| {
                                    (format!("face-{}", photo.index), photo.thumbnail.clone())
                                })
                                .collect(),
                        });
                    if let Some((video, title)) = manual
                        && current.focus.as_ref().is_none_or(|g| g.title != title)
                    {
                        current.focus = Some(MatchedTitle {
                            route: TitleRoute::for_item(video),
                            item: video.id,
                            title: title.to_owned(),
                            faces: vec![],
                        });
                    }
                    if let Some(f) = current.focus.clone() {
                        current.remember(f.item, &f.title, f.route);
                    }
                }
                if app.prefs.enabled(Setting::Online)
                    && !app.online.offline
                    && let Some((id, details)) = app.facts_for.zip(app.online.details.as_ref())
                {
                    let _ = app.db.remember_shelf(
                        id,
                        &details.id,
                        &details.genres,
                        &details.year,
                        &details.release_date,
                        true,
                    );
                }
                if let Some((video, title)) = manual {
                    let id = video.id;
                    let _ = app.db.remember_shelf(id, title, "", "", "", false);
                    self.emit(&json!({"posterMatch":{"id":id,"imdb":title}}));
                }
                self.emit(&json!({"facts":facts}));
                self.last_facts = facts;
            }
        } else if !self.last_facts.is_null() {
            if let Ok(mut current) = self.matched.write() {
                current.focus = None;
            }
            self.last_facts = Value::Null;
        }
    }

    fn can_refresh(&self, app: &App) -> bool {
        !app.scanning
            && (app.active.is_none() || app.sample)
            && !self.connecting
            && self.session_id.is_none()
            && !self.server.exclusive()
    }

    fn refresh_library(&mut self, app: &mut App, window: &Window) {
        if self.refreshing_library {
            return;
        }
        if !self.can_refresh(app) {
            self.emit(&json!({"refreshingLibrary":false}));
            app.notify(
                "Finish playback, sharing or scanning before refreshing.",
                window,
            );
            return;
        }
        let snapshot = app
            .items
            .iter()
            .filter(|v| v.id > 0 && v.id != party::GUEST_ID && !v.is_stream())
            .map(|v| open_player_core::MissingEntry {
                id: v.id,
                location: v.location.clone(),
            })
            .collect();
        let events = self.events.clone();
        self.refreshing_library = true;
        self.emit(&json!({"refreshingLibrary":true}));
        if thread::Builder::new()
            .name("library-refresh".into())
            .spawn(move || {
                let report = open_player_core::local_list::refresh::check(snapshot);
                let _ = events.send_event(Event::LibraryChecked(report));
            })
            .is_err()
        {
            self.refreshing_library = false;
            self.emit(&json!({"refreshingLibrary":false}));
            app.notify("Could not refresh the library.", window);
        }
    }

    pub(super) fn library_checked(
        &mut self,
        report: open_player_core::local_list::refresh::Report,
        app: &mut App,
        window: &Window,
    ) {
        if !self.refreshing_library {
            return;
        }
        self.refreshing_library = false;
        self.emit(&json!({"refreshingLibrary":false}));
        if !self.can_refresh(app) {
            app.notify(
                "Library changed. Refresh again after playback or sharing.",
                window,
            );
            return;
        }
        if app.sample && report.missing.iter().any(|v| Some(v.id) == app.active) {
            app.stop(window);
        }
        let Ok(removed) = app.db.remove_missing(&report.missing) else {
            app.notify("Could not refresh the library.", window);
            return;
        };
        let removed: HashSet<_> = removed.into_iter().collect();
        let keep = app
            .items
            .get(app.selected)
            .map(|v| v.id)
            .filter(|id| !removed.contains(id));
        if !removed.is_empty() {
            if let Ok(mut grants) = self.matched.write() {
                grants.revoke(&removed);
            }
            app.images.retain(|id, _| !removed.contains(id));
            for &id in &removed {
                let _ = self.covers.try_send(CoverTask::Forget(Some(id)));
            }
            app.online
                .matches_changed(&removed, &app.items, &self.events);
            if app.facts_for.is_some_and(|id| removed.contains(&id)) {
                app.facts_for = None;
            }
            if self.inspecting.is_some_and(|id| removed.contains(&id)) {
                self.inspecting = None;
            }
        }
        app.reload(keep, window);
        self.changed(true);
        let mut notice = match removed.len() {
            0 => "Library refreshed.".to_owned(),
            1 => "Removed 1 missing title.".to_owned(),
            n => format!("Removed {n} missing titles."),
        };
        if report.unavailable {
            notice.push_str(" Unavailable locations kept.");
        }
        app.notify(notice, window);
    }

    pub(super) fn receive(&mut self, raw: &str, app: &mut App, window: &Window) {
        let Ok(mut data) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let media = self
            .server
            .playing()
            .filter(|_| app.active == Some(party::GUEST_ID));
        if !playback_message(&mut data, self.session_id, media) {
            return;
        }
        let Some(action) = data["action"].as_str() else {
            return;
        };
        if matches!(action, "ready" | "prepareOutput") {
            if app.active.is_none() && !app.items.is_empty() && !app.prefs.enabled(Setting::Low) {
                app.send(Command::Prepare(Box::new(app.prefs.options(false))));
            }
            if action == "prepareOutput" {
                return;
            }
        }
        let id = data["id"].as_i64().unwrap_or_default();
        let value = data["value"].as_i64().unwrap_or_default();
        if action == "streamProxyOnly" {
            use open_player_core::torrent;
            let Some(only) = data["enabled"].as_bool() else {
                return;
            };
            if data.as_object().is_none_or(|m| m.len() != 2) {
                return;
            }
            let result = torrent::set_proxy_only(&app.db, only);
            self.emit(&json!({"streamProxy":{
                "ready":torrent::proxy_ready(),"only":torrent::proxy_only(),"error":result.err()
            }}));
            return;
        }
        if action == "streamProxy" {
            use open_player_core::torrent;
            if self.session_id.is_some()
                || self.connecting
                || self.server.exclusive()
                || app.active.is_some() && !app.sample
            {
                return;
            }
            let (Some(address), Some(user), Some(password)) = (
                data["address"].as_str(),
                data["user"].as_str(),
                data["password"].as_str(),
            ) else {
                return;
            };
            if data.as_object().is_none_or(|m| m.len() != 4) {
                return;
            }
            let result = torrent::configure_proxy(&app.db, address, user, password, |bytes| {
                super::torrent_picker::protect(bytes, true)
            });
            self.emit(
                &json!({"streamProxy":{"ready":torrent::proxy_ready(),"only":torrent::proxy_only(),"error":result.err()}}),
            );
            return;
        }
        if action == "posterBatch" {
            self.poster_batch(&data, app);
            return;
        }
        if matches!(
            action,
            "torrentPick"
                | "torrentPlay"
                | "torrentPlayOnce"
                | "torrentClear"
                | "streamLink"
                | "magnetOnce"
                | "reviewStream"
        ) {
            let result = if action != "torrentClear"
                && (self.session_id.is_some() || self.connecting || self.server.exclusive())
            {
                json!({"error":"Leave the connected session first."})
            } else {
                self.torrents
                    .command(action, &data, app, window, &self.events)
            };
            self.emit(&json!({"torrent":result}));
            self.changed(matches!(action, "torrentPlay" | "torrentPlayOnce"));
            return;
        }
        if super::stream::streaming()
            && (action.starts_with("server")
                && !matches!(
                    action,
                    "serverCast"
                        | "serverClear"
                        | "serverSync"
                        | "serverRenew"
                        | "serverKick"
                        | "serverLeave"
                )
                || matches!(
                    action,
                    "discover" | "host" | "join" | "open" | "folder" | "scan" | "preview"
                ))
        {
            return;
        }
        if action.starts_with("server") {
            if !self.connecting && self.session_id.is_none() {
                self.server.handle(&data, app, window, &self.events);
                self.send_server_state(app, self.server.snapshot());
                self.dirty = true;
            }
            return;
        }
        if self.server.exclusive()
            && matches!(
                action,
                "discover" | "join" | "host" | "newCode" | "leave" | "shareMoment"
            )
        {
            return;
        }
        if action == "cue" {
            if !app.sample
                && app.active == Some(id)
                && let Ok(request) = u32::try_from(value)
            {
                app.send(Command::Cue(id, request));
            }
            return;
        }
        if app.sample
            && matches!(
                action,
                "refreshLibrary"
                    | "clearLibrary"
                    | "setMetadataId"
                    | "preferTrack"
                    | "titleSubtitle"
                    | "forget"
                    | "watching"
                    | "hideEpisode"
                    | "host"
                    | "join"
                    | "scene"
            )
        {
            app.stop(window);
        }
        let index = || app.items.iter().position(|i| i.id == id);
        self.dirty = true;
        match action {
            "ready" => {
                self.deadline = None;
                self.scanning_library = false;
                self.last_video = Value::Null;
                self.last_facts = Value::Null;
                self.library_dirty = true;
                let proxy_ready = open_player_core::torrent::restore_proxy(&app.db, |bytes| {
                    super::torrent_picker::protect(bytes, false)
                });
                self.emit(&json!({"streamProxy":{"ready":proxy_ready,"only":open_player_core::torrent::proxy_only()},"device":{
                    "platform":"windows","torrent":true,"tv":false,"inspect":true,"pick":true,"folder":true,"scan":true,
                    "pip":true,"share":false,"fullscreen":true,"stereo":true,
                    "scene":true,"subtitleFile":true,"clearArtwork":true,"clearLibrary":true,"refreshLibrary":true,"audioDelay":true,"frame":true,"snapshot":true,"moments":true,"metadataMatch":true,"version":env!("CARGO_PKG_VERSION")
                },"settings":settings(app),"party":{"role":"off"},"server":self.server.snapshot()}));
                // A slow WebView startup must not steal focus after an app switch.
                if window.is_focused() {
                    let _ = self.view.focus();
                }
            }
            "screenCast" => {
                // Only open the OS chooser. The OS owns device selection and consent.
                use std::ptr::null;
                use windows_sys::Win32::UI::{
                    Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL,
                };
                // SAFETY: static UTF-16 strings, no user-controlled target or arguments.
                let launched = unsafe {
                    ShellExecuteW(
                        std::ptr::null_mut(),
                        windows_sys::w!("open"),
                        windows_sys::w!("ms-settings-connectabledevices:devicediscovery"),
                        null(),
                        null(),
                        SW_SHOWNORMAL,
                    )
                };
                app.notify(screen_cast_notice(launched as isize), window);
            }
            "discover" => self.scan_rooms(),
            "partyControl" | "shareControl" | "partyMessage"
                if self.session_id.is_some() && self.session_id == app.active =>
            {
                party::with_room(|room| room.transport(&data).is_ok());
                self.sync_at = Instant::now();
            }
            "newCode" => {
                party::with_room(party::Room::renew_code);
            }
            "host" | "join" | "shareMoment" => self.request_room(action, id, &data, app),
            "leave" => {
                if self.session_id == Some(party::GUEST_ID) {
                    app.stop(window);
                }
                self.end_room();
            }
            "setting" => {
                let Some(key) = GROUPS
                    .iter()
                    .flat_map(|(_, items)| items.iter().copied())
                    .find(|k| k.available() && data["key"] == k.key())
                else {
                    return;
                };
                if let Some(index) = data["index"].as_u64() {
                    app.prefs.set(key, index as usize);
                    if app.sample {
                        if key == Setting::PreviewSound {
                            app.send(Command::PreviewSound(app.prefs.enabled(key)));
                        } else if !app.prefs.enabled(Setting::Previews)
                            || app.prefs.enabled(Setting::Low)
                        {
                            app.stop(window);
                        }
                    }
                    if let Ok(raw) = serde_json::to_string(&app.prefs)
                        && app.db.put_preferences("windows", &raw).is_err()
                    {
                        app.notify("Could not save settings.", window)
                    }
                    if !app.prefs.enabled(Setting::Online) {
                        app.facts_for = None;
                        if key == Setting::Online {
                            let _ = app.db.forget_shelves();
                            app.online.cancel_posters(true);
                            if let Ok(mut grants) = self.matched.write() {
                                *grants = Grants::default()
                            }
                        }
                    }
                    self.emit(&json!({"settings":settings(app)}));
                }
            }
            "open" => app.activate(Action::Open, window),
            "folder" => app.activate(Action::Folder, window),
            "scan" => app.scan(window),
            "refreshLibrary" if data.as_object().is_some_and(|fields| fields.len() == 1) => {
                self.refresh_library(app, window)
            }
            "fullscreen" => app.activate(Action::Fullscreen, window),
            "facts" => {
                app.facts_for = index().map(|_| id);
                app.online.include_cast = data["cast"] == true;
            }
            "setMetadataId" => {
                let busy = app.active.is_some()
                    || app.sample
                    || self.connecting
                    || self.session_id.is_some()
                    || self.server.exclusive();
                match change_metadata(
                    &data,
                    &app.db,
                    &mut app.items,
                    &app.rows,
                    app.prefs.enabled(Setting::Online),
                    busy,
                ) {
                    Ok(changed) => {
                        if let Ok(mut grants) = self.matched.write() {
                            grants.revoke(&changed);
                        }
                        app.online
                            .matches_changed(&changed, &app.items, &self.events);
                        if app.facts_for.is_some_and(|id| changed.contains(&id)) {
                            // The next tick sends a fresh facts object for the same item.
                            self.last_facts = Value::Null;
                        }
                        self.library_dirty = true;
                        app.notify(
                            if data["value"].is_null() {
                                "Automatic title matching restored"
                            } else {
                                "Title match saved"
                            },
                            window,
                        );
                    }
                    Err(message) => app.notify(message, window),
                }
            }
            "titleSubtitle"
                if app.active.is_none()
                    && self.inspecting == Some(id)
                    && id > 0
                    && index().is_some() =>
            {
                super::pick(Action::AddSubtitle, Some(id), self.events.clone());
            }
            "inspect" => {
                self.inspecting = index().map(|_| id);
                self.inspector.start(id, app);
                // Cached stream tracks arrive synchronously. A second null
                // response here used to leave both cards stuck on Checking.
                self.emit(&json!({"streams":self.inspector.saved(id,app)}));
            }
            "preferTrack" if app.active.is_none() || app.sample => {
                if let Some(value) = self.inspector.select(id, &data, app) {
                    self.emit(&json!({"streams":value}));
                } else {
                    app.notify("Could not save this track", window);
                }
            }
            "queueMovie" | "playNextMovie" if app.active == Some(id) && id > 0 && !app.sample => {
                let target = data["target"].as_i64().unwrap_or_default();
                let index = app.movie_target(target);
                if action == "queueMovie" {
                    app.queued_movie = index.map(|_| target);
                } else if let Some(i) = index {
                    app.open(i, window, false, true);
                }
            }
            // Origin check makes a late click harmless if EOF already advanced.
            "nextEpisode" if id > 0 && app.active == Some(id) && !app.sample => {
                app.activate(Action::Next, window);
            }
            "creditsWindow" if app.active == Some(id) && id > 0 && !app.sample => {
                app.credits_rect = serde_json::from_value::<[u32; 4]>(data["rect"].clone())
                    .ok()
                    .filter(|[x, y, w, h]| {
                        app.status.state == "playing"
                            && !app.mini()
                            && (500..=10000).contains(w)
                            && (500..=10000).contains(h)
                            && *x <= 10000 - w
                            && *y <= 10000 - h
                    });
            }
            "watchCredits" if app.active == Some(id) && id > 0 && !app.sample => {
                app.watch_credits = true;
                app.credits_rect = None;
            }
            "editPlaylist" if self.session_id.is_none() && !self.connecting => {
                let edit = serde_json::from_value(data["change"].clone())
                    .ok()
                    .and_then(|change| app.db.edit_playlist(change).ok());
                if let Some(selected) = edit
                    && let Ok(lists) = app.db.playlists()
                {
                    if let Some(active) = app.playlist.as_ref().map(|p| p.id) {
                        app.playlist = lists
                            .iter()
                            .find(|l| {
                                l.id == active && app.active.is_some_and(|v| l.ids.contains(&v))
                            })
                            .cloned();
                    }
                    self.emit(&json!({"playlists":lists,"listResult":{"selected":selected,"request":value}}));
                } else {
                    self.emit(&json!({"listResult":{"request":value,"error":true}}));
                }
            }
            "playList" if self.session_id.is_none() && !self.connecting && id > 0 => {
                // Only an explicit list launch changes the normal episode order.
                let origin = app.active.filter(|_| !app.sample).unwrap_or_default();
                if data["origin"].as_i64() != Some(origin) {
                    return;
                }
                if let Some(i) = index()
                    && let Ok(lists) = app.db.playlists()
                    && let Some(list) = lists
                        .into_iter()
                        .find(|l| Some(l.id) == data["list"].as_i64() && l.ids.contains(&id))
                {
                    if origin != id || app.status.state == "ended" {
                        app.open(i, window, false, true);
                    }
                    app.playlist = Some(list);
                }
            }
            "stopList" if app.active == Some(id) => app.playlist = None,
            "play" | "restart" => {
                if let Some(i) = index() {
                    app.open(i, window, false, action == "restart")
                }
            }
            "preview"
                if app.active.is_none()
                    && self.session_id.is_none()
                    && !self.connecting
                    && index().is_some_and(|i| !app.items[i].audio_only)
                    && app.prefs.enabled(Setting::Previews)
                    && !app.prefs.enabled(Setting::Low) =>
            {
                if let Some(i) = index() {
                    app.open(i, window, true, true)
                }
            }
            "stopPreview" if app.sample && (id == 0 || app.active == Some(id)) => app.stop(window),
            "scene" if index().is_some() => {
                let position = match &data["position"] {
                    Value::Null if app.active.is_none() => None,
                    value if app.active == Some(id) && !app.sample && app.status.seekable => {
                        let Some(t) = value
                            .as_i64()
                            .filter(|v| (0..=app.status.duration).contains(v))
                        else {
                            return;
                        };
                        Some(t)
                    }
                    _ => return,
                };
                if app.db.set_scene(id, position).is_ok() {
                    self.library_dirty = true;
                    app.notify(
                        if position.is_some() {
                            "Series artwork saved"
                        } else {
                            "Automatic series artwork restored"
                        },
                        window,
                    );
                } else {
                    app.notify("Could not update series artwork", window);
                }
            }
            "clearArtwork" if app.active.is_none() => {
                let _ = app.db.clear_shelf_images();
                if self.covers.try_send(CoverTask::Forget(None)).is_ok() {
                    app.notify("Clearing thumbnail cache", window)
                } else {
                    app.notify("Library busy. Try again shortly.", window)
                }
            }
            "clearLibrary" if data.as_object().is_some_and(|fields| fields.len() == 1) => {
                if self.refreshing_library || !self.can_refresh(app) {
                    app.notify(
                        "Finish playback, sharing or scanning before clearing the library.",
                        window,
                    );
                    return;
                }
                let mut prefs = app.prefs.clone();
                prefs.set(Setting::Scan, 0);
                let Ok(raw) = serde_json::to_string(&prefs) else {
                    app.notify("Could not save settings.", window);
                    return;
                };
                if app
                    .db
                    .clear_library_with_preferences(Some(("windows", &raw)))
                    .is_ok()
                {
                    app.prefs = prefs;
                    self.emit(&json!({"settings":settings(app)}));
                    app.online.cancel_posters(true);
                    app.facts_for = None;
                    self.inspecting = None;
                    self.last_facts = Value::Null;
                    app.images.clear();
                    if let Ok(mut grants) = self.matched.write() {
                        *grants = Grants::default();
                    }
                    let _ = self.covers.try_send(CoverTask::Forget(None));
                    app.reload(None, window);
                    self.changed(true);
                    app.notify("Library cleared. Files remain on your device.", window);
                } else {
                    app.notify("Could not clear the library.", window);
                }
            }
            "hideEpisode" if app.active.is_none() => {
                if let Some(i) = index()
                    && app.items[i].episode.is_some()
                    && app.db.hide_episode(id).is_ok()
                {
                    app.reload(Some(id), window);
                    self.library_dirty = true;
                }
            }
            "watching" if app.active.is_none() => {
                if let Some(i) = index()
                    && let Some(hidden) = data["hidden"].as_bool()
                    && app.db.hide_watching(id, hidden).is_ok()
                {
                    if let Some(row) = app.rows.iter().find(|r| r.entries.contains(&i)) {
                        for &member in &row.entries {
                            app.items[member].hidden = hidden;
                        }
                    }
                    self.library_dirty = true;
                    app.notify(
                        if hidden {
                            "Removed from Continue Watching"
                        } else {
                            "Restored to Continue Watching"
                        },
                        window,
                    );
                }
            }
            "forget" if app.active.is_none() => {
                if let Some(i) = index() {
                    app.selected = i;
                    app.online.cancel_posters(true);
                    if let Ok(mut grants) = self.matched.write() {
                        grants.posters.retain(|m| m.item != id);
                    }
                    let _ = self.covers.try_send(CoverTask::Forget(Some(id)));
                    app.activate(Action::Forget, window);
                    self.library_dirty = true;
                }
            }
            "exit" if window.fullscreen().is_some() => app.activate(Action::Fullscreen, window),
            _ if app.active.is_none() => (),
            "controls" => {
                app.controls = data["value"] == true;
            }
            "pause" => {
                if matches!(app.status.state, "playing" | "paused") {
                    self.server.transport(app, app.status.state == "playing");
                }
                app.activate(Action::Pause, window);
            }
            // A fast open/close may precede the first paused status. Set the
            // requested state explicitly and only for this playback item.
            "mediaPlaying"
                if !app.sample
                    && id > 0
                    && app.active == Some(id)
                    && self.session_id.is_none()
                    && matches!(app.status.state, "playing" | "paused") =>
            {
                if let Some(play) = data["value"].as_bool() {
                    app.send(Command::Pause(!play));
                }
            }
            "stop" if data["escape"] == true && window.fullscreen().is_some() => {
                app.activate(Action::Fullscreen, window)
            }
            "stop" => app.stop(window),
            "mute" => app.activate(Action::Volume, window),
            "volume" => app.volume(
                value.clamp(0, app.volume_limit() as i64) as i32 - app.status.volume.max(0),
            ),
            "pictureLight"
                if !app.sample
                    && app.active == Some(id)
                    && app.prefs.enabled(Setting::AdvancedBrightness) =>
            {
                if let Some(level @ 0..=200) = data["value"].as_u64() {
                    app.send(Command::Light(id, level as u8, app.prefs.light_flags()))
                }
            }
            "seekBy"
                if !app.sample
                    && id > 0
                    && app.active == Some(id)
                    && (1..=60000).contains(&value.unsigned_abs()) =>
            {
                self.server.user_seek(app, value, true);
            }
            "seek" if !app.sample && data["value"].is_i64() => {
                self.server.user_seek(app, value, false)
            }
            "repeatRange" | "marks" => {
                match playback_tool(
                    &data,
                    app.active,
                    &app.status,
                    app.sample,
                    self.connecting || self.session_id.is_some(),
                ) {
                    Some(PlaybackTool::RepeatRange(range)) => app.repeat_range(range),
                    Some(PlaybackTool::Marks(change)) => {
                        if let Some(answer) = marker_response(&app.db, id, change) {
                            self.emit(&answer);
                        } else {
                            app.notify("Couldn’t update saved markers.", window);
                        }
                    }
                    None => {}
                }
            }
            "sleep"
                if id > 0
                    && app.active == Some(id)
                    && !app.sample
                    && (0..=180).contains(&value) =>
            {
                app.set_sleep(value as u64);
                app.notify(
                    if value == 0 {
                        "Sleep timer off"
                    } else {
                        "Sleep timer set"
                    },
                    window,
                );
            }
            "rate" => {
                if let Some(rate) = data["value"].as_f64().filter(|r| (0.25..=3.).contains(r)) {
                    app.speed = rate;
                    app.send(Command::Rate(rate));
                }
            }
            "frame" => app.send(Command::Frame),
            "snapshot"
                if !app.sample && app.active != Some(party::GUEST_ID) && app.status.width > 0 =>
            {
                let Some(key) = app.active else { return };
                let events = self.events.clone();
                let time = app.status.time;
                // Pause so the frame the user selected survives the save dialog.
                app.send(Command::Pause(true));
                thread::spawn(move || {
                    if let Some(dest) = rfd::FileDialog::new()
                        .set_title("Save video frame")
                        .add_filter("PNG image", &["png"])
                        .set_file_name(format!("OpenPlayer-{time}.png"))
                        .save_file()
                    {
                        let _ = events.send_event(Event::SnapshotPath(key, dest));
                    }
                });
            }
            "pip" if app.mini() || app.can_mini() => app.activate(Action::MiniPlayer, window),
            "pip" => app.notify(
                "Picture-in-picture is available during playback only",
                window,
            ),
            "fit" if app.active == Some(id) && !app.sample => {
                if let Some(value @ 0..=2) = data["value"].as_u64() {
                    app.fit = value as usize;
                    app.send(Command::Fit(app.fit));
                    self.changed(false);
                }
            }
            "subtitle" => app.activate(Action::AddSubtitle, window),
            "track" | "videoTrack" => {
                if let Some(command) = track_command(&data, app.active, &app.status, app.sample) {
                    app.send(command)
                }
            }
            "recoverAudio" => {
                app.send(Command::Downmix);
                app.notify("Stereo output for this video", window);
            }
            "delay" => app.send(Command::Delay(value.clamp(-60_000, 60_000))),
            "audioDelay" => app.send(Command::AudioDelay(value.clamp(-60_000, 60_000))),
            "boost" if data["value"] == true && app.prefs.enabled(Setting::Hold) && !app.boost => {
                app.resume_hold = app.status.state != "paused";
                app.boost = true;
                app.send(Command::Rate(2.));
                app.send(Command::Pause(false));
            }
            "boost" => app.cancel_hold(window),
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::{Artwork, art_request};
    use super::{PlaybackTool, change_metadata, library_item, marker_response, playback_tool};
    use serde_json::json;

    #[test]
    fn screen_cast_notice_guides_without_claiming_a_connection() {
        use super::screen_cast_notice;

        let fallback = "Press Windows + K to choose a wireless display.";
        assert_eq!(screen_cast_notice(0), fallback);
        assert_eq!(screen_cast_notice(32), fallback);
        let accepted = screen_cast_notice(33);
        assert!(accepted.contains("Choose a wireless display in Windows."));
        assert!(accepted.contains("press Windows + K"));
        assert!(!accepted.to_ascii_lowercase().contains("connected"));
    }

    #[test]
    fn independent_server_controls_never_drive_a_watch_party_guest_clock() {
        use super::{Command, playback_message, track_command};
        use crate::desktop::media::{Playback, Track};
        use open_player_core::party::GUEST_ID;
        for action in [
            "pause",
            "mediaPlaying",
            "seek",
            "seekBy",
            "rate",
            "boost",
            "frame",
            "sleep",
        ] {
            assert!(!playback_message(
                &mut json!({"action":action}),
                Some(GUEST_ID),
                None
            ));
            assert!(playback_message(
                &mut json!({"action":action}),
                Some(9),
                None
            ));
            assert!(playback_message(
                &mut json!({"action":action,"mediaId":901}),
                None,
                Some(901)
            ));
            assert!(!playback_message(
                &mut json!({"action":action,"mediaId":901}),
                None,
                Some(902)
            ));
        }
        for action in [
            "nextEpisode",
            "play",
            "restart",
            "open",
            "playList",
            "preview",
        ] {
            assert!(!playback_message(
                &mut json!({"action":action}),
                Some(9),
                None
            ));
            assert!(!playback_message(
                &mut json!({"action":action}),
                Some(GUEST_ID),
                None
            ));
            assert!(!playback_message(
                &mut json!({"action":action}),
                None,
                Some(901)
            ));
            assert!(playback_message(&mut json!({"action":action}), None, None));
        }
        for id in [json!("901"), json!(901.2), json!(null), json!(false)] {
            assert!(!playback_message(
                &mut json!({"action":"pause","mediaId":id}),
                None,
                Some(901)
            ));
        }
        let track = |id| Track {
            id,
            name: String::new(),
            selected: false,
        };
        let state = Playback {
            state: "paused",
            video: vec![track(2)],
            audio: vec![track(3)],
            subtitles: vec![track(-1), track(4)],
            ..Default::default()
        };
        for raw in [
            json!({"action":"track","kind":"audio","id":3}),
            json!({"action":"track","kind":"subtitles","id":4}),
            json!({"action":"track","kind":"subtitles","id":-1}),
            json!({"action":"videoTrack","item":GUEST_ID,"id":2}),
        ] {
            assert!(playback_message(&mut raw.clone(), Some(GUEST_ID), None));
            let mut selection = raw;
            selection["mediaId"] = json!(901);
            assert!(!playback_message(&mut selection.clone(), None, Some(902)));
            assert!(playback_message(&mut selection, None, Some(901)));
            assert!(matches!(
                track_command(&selection, Some(GUEST_ID), &state, false),
                Some(
                    Command::Track(true, 3)
                        | Command::Track(false, 4 | -1)
                        | Command::VideoTrack {
                            item: GUEST_ID,
                            track: 2
                        }
                )
            ));
        }
    }

    #[test]
    fn video_track_messages_require_live_video_and_exact_origin() {
        use super::{Command, track_command};
        use crate::desktop::media::{Playback, Track};
        let track = |id| Track {
            id,
            selected: id == 1,
            name: format!("Video {id}"),
        };
        let mut status = Playback {
            state: "playing",
            video: vec![track(1), track(2)],
            audio: vec![track(1), track(3)],
            subtitles: vec![track(-1), track(1)],
            ..Default::default()
        };
        let choose = json!({"action":"videoTrack","id":2,"item":7});
        for state in ["playing", "paused"] {
            status.state = state;
            assert!(matches!(
                track_command(&choose, Some(7), &status, false),
                Some(Command::VideoTrack { item: 7, track: 2 })
            ));
        }
        for (active, sample) in [(Some(4), false), (None, false), (Some(7), true)] {
            assert!(track_command(&choose, active, &status, sample).is_none());
        }
        let parse = |data: &serde_json::Value| track_command(data, Some(7), &status, false);
        for bad in [
            json!({"action":"videoTrack","id":3,"item":7}),
            json!({"action":"videoTrack","id":-1,"item":7}),
            json!({"action":"videoTrack","id":0,"item":7}),
            json!({"action":"videoTrack","id":2.5,"item":7}),
            json!({"action":"videoTrack","id":4294967298_i64,"item":7}),
            json!({"action":"videoTrack","id":2,"item":"7"}),
            json!({"action":"videoTrack","id":2}),
            json!({"action":"videoTrack","id":2,"item":7,"extra":true}),
            json!({"action":"track","kind":"video","id":1}),
            json!({"action":"track","kind":"other","id":1}),
            json!({"action":"track","kind":null,"id":1}),
        ] {
            assert!(parse(&bad).is_none(), "unexpected command {bad}");
        }
        assert!(matches!(
            parse(&json!({"action":"track","kind":"audio","id":3})),
            Some(Command::Track(true, 3))
        ));
        assert!(matches!(
            parse(&json!({"action":"track","kind":"subtitles","id":-1})),
            Some(Command::Track(false, -1))
        ));
        for state in ["loading", "ended", "error"] {
            status.state = state;
            assert!(track_command(&choose, Some(7), &status, false).is_none());
        }
    }

    #[test]
    fn title_correction_refreshes_only_the_series_and_resets_offline() {
        let mut db = open_player_core::Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let ids = db
            .import(
                &["Coast.S01E01.mkv", "Coast.S02E04.mp4", "Coast.mp4"].map(|name| {
                    open_player_core::Source {
                        name: name.into(),
                        location: format!("private/{name}"),
                    }
                }),
            )
            .unwrap();
        db.progress(ids[0], 4300, 75000, false).unwrap();
        let mut items = db.items().unwrap();
        let rows = open_player_core::group(&items);
        let before = items.iter().map(library_item).collect::<Vec<_>>();
        let command = json!({"action":"setMetadataId","id":ids[1],"value":"tt123456789012"});
        let changed = change_metadata(&command, &db, &mut items, &rows, true, false).unwrap();
        assert_eq!(changed, super::HashSet::from([ids[0], ids[1]]));
        for (old, item) in before.iter().zip(&items) {
            let mut expected = old.clone();
            if item.episode.is_some() {
                expected["metadataId"] = json!("tt123456789012");
            }
            assert_eq!(library_item(item), expected);
            assert!(old.get("name").is_none() && old.get("location").is_none());
            assert!(!old.to_string().contains("private"));
        }
        let stored = db.items().unwrap();
        assert_eq!(
            items.iter().map(library_item).collect::<Vec<_>>(),
            stored.iter().map(library_item).collect::<Vec<_>>()
        );
        let mut grants = super::Grants::default();
        for id in &ids {
            grants.remember(*id, "tt7654321", super::TitleRoute::Local);
        }
        grants.focus = Some(super::MatchedTitle {
            route: super::TitleRoute::Local,
            item: ids[0],
            title: "tt7654321".into(),
            faces: vec![("face-0".into(), "photo".into())],
        });
        grants.revoke(&changed);
        assert!(!grants.current(ids[0], "tt7654321", "face-0", super::TitleRoute::Local));
        assert!(grants.select(ids[0], "poster").is_none());
        assert!(grants.select(ids[1], "poster").is_none());
        assert!(grants.select(ids[2], "poster").is_some());
        let reset = json!({"action":"setMetadataId","id":ids[0],"value":null});
        assert_eq!(
            change_metadata(&reset, &db, &mut items, &rows, false, false).unwrap(),
            changed
        );
        assert_eq!(items.iter().map(library_item).collect::<Vec<_>>(), before);
        assert!(db.items().unwrap().iter().all(|i| i.metadata_id.is_none()));
    }

    #[test]
    fn title_correction_rejects_untrusted_commands_and_busy_or_nonvideo_targets() {
        let mut db = open_player_core::Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let ids = db
            .import(
                &["Coast.mkv", "Song.wav"].map(|name| open_player_core::Source {
                    name: name.into(),
                    location: name.into(),
                }),
            )
            .unwrap();
        let id = ids[0];
        let mut items = db.items().unwrap();
        let rows = open_player_core::group(&items);
        let command = json!({"action":"setMetadataId","id":id,"value":"tt1234567"});
        assert!(change_metadata(&command, &db, &mut items, &rows, false, false).is_err());
        assert!(change_metadata(&command, &db, &mut items, &rows, true, true).is_err());
        change_metadata(&command, &db, &mut items, &rows, true, false).unwrap();
        for invalid in [
            json!({"action":"setMetadataId","id":id}),
            json!({"action":"setMetadataId","id":id,"value":null,"other":1}),
            json!({"action":"setMetadataId","id":id,"other":null}),
            json!({"action":"setMetadataId","id":id.to_string(),"value":null}),
            json!({"action":"setMetadataId","id":ids[1],"value":"tt7654321"}),
            json!({"action":"setMetadataId","id":open_player_core::party::GUEST_ID,"value":null}),
            json!({"action":"setMetadataId","id":-1,"value":null}),
            json!({"action":"setMetadataId","id":99999,"value":"tt7654321"}),
            json!({"action":"setMetadataId","id":id,"value":7654321}),
            json!({"action":"setMetadataId","id":id,"value":false}),
            json!({"action":"setMetadataId","id":id,"value":"tt123456"}),
            json!({"action":"setMetadataId","id":id,"value":"tt1234567890123"}),
            json!({"action":"setMetadataId","id":id,"value":"tt１２３４５６７"}),
            json!({"action":"setMetadataId","id":id,"value":"tt7654321 "}),
            json!({"action":"setMetadataId","id":id,"value":"https://example.invalid/tt7654321"}),
        ] {
            assert!(change_metadata(&invalid, &db, &mut items, &rows, true, false).is_err());
        }
        let mut guest = items.iter().find(|v| v.id == id).unwrap().clone();
        assert_eq!(guest.lookup_title(), "tt1234567");
        guest.id = open_player_core::party::GUEST_ID;
        assert!(library_item(&guest).get("metadataId").is_none());
        assert_eq!(
            db.items()
                .unwrap()
                .iter()
                .find(|v| v.id == id)
                .unwrap()
                .lookup_title(),
            "tt1234567"
        );
        db.forget(id).unwrap();
        let reset = json!({"action":"setMetadataId","id":id,"value":null});
        assert!(change_metadata(&reset, &db, &mut items, &rows, true, false).is_err());
        assert_eq!(
            items.iter().find(|v| v.id == id).unwrap().lookup_title(),
            "tt1234567"
        );
    }

    #[test]
    fn shelf_permissions_expire_and_never_grant_face_or_detail_requests() {
        let mut grants = super::Grants::default();
        for id in 1..=65 {
            grants.remember(id, "tt0816692", super::TitleRoute::Local);
        }
        assert!(grants.select(1, "poster").is_none());
        assert!(grants.select(2, "poster").is_some());
        for role in ["face-0", "backdrop", "logo"] {
            assert!(grants.select(2, role).is_none())
        }
        grants.focus = Some(super::MatchedTitle {
            route: super::TitleRoute::Local,
            item: 2,
            title: "tt1234567".into(),
            faces: vec![("face-0".into(), "valid".into())],
        });
        assert!(grants.current(2, "tt1234567", "face-0", super::TitleRoute::Local));
        assert!(!grants.current(2, "tt1234567", "face-1", super::TitleRoute::Local));
        assert!(!grants.current(2, "tt0816692", "poster", super::TitleRoute::Local));
        assert!(!grants.current(2, "tt1234567", "face-0", super::TitleRoute::Stream));
        grants.remember(3, "tt0816692", super::TitleRoute::Stream);
        assert_eq!(
            grants.select(3, "poster").unwrap().route,
            super::TitleRoute::Stream
        );
        assert!(!grants.current(3, "tt0816692", "poster", super::TitleRoute::Local));
        grants.paused = true;
        assert!(!grants.current(2, "tt1234567", "face-0", super::TitleRoute::Local));
        assert!(grants.select(3, "poster").is_none());
    }

    #[test]
    fn playback_tools_reject_wrong_targets_and_partial_commands() {
        let playing = super::super::media::Playback {
            state: "playing",
            seekable: true,
            duration: 4000,
            ..Default::default()
        };
        let validate =
            |data: &serde_json::Value| playback_tool(data, Some(7), &playing, false, false);
        let range = json!({"action":"repeatRange","id":7,"start":0,"end":500});
        assert_eq!(
            validate(&range),
            Some(PlaybackTool::RepeatRange(Some([0, 500])))
        );
        assert_eq!(
            validate(&json!({"action":"repeatRange","id":7})),
            Some(PlaybackTool::RepeatRange(None))
        );
        assert_eq!(
            validate(&json!({"action":"marks","id":7,"position":4000,"keep":false})),
            Some(PlaybackTool::Marks(Some((4000, false))))
        );
        assert_eq!(
            validate(&json!({"action":"marks","id":7})),
            Some(PlaybackTool::Marks(None))
        );
        for cmd in [
            range,
            json!({"action":"repeatRange","id":7}),
            json!({"action":"marks","id":7}),
            json!({"action":"marks","id":7,"position":0,"keep":true}),
        ] {
            for (active, sample, room) in [
                (Some(5), false, false),
                (None, false, false),
                (Some(7), true, false),
                (Some(7), false, true),
            ] {
                assert_eq!(playback_tool(&cmd, active, &playing, sample, room), None);
            }
            let guest = open_player_core::party::GUEST_ID;
            let mut cmd = cmd;
            cmd["id"] = json!(guest);
            assert_eq!(
                playback_tool(&cmd, Some(guest), &playing, false, false),
                None
            );
        }
        for cmd in [
            json!({"action":"repeatRange","id":7,"start":20}),
            json!({"action":"repeatRange","id":7,"end":3000}),
            json!({"action":"repeatRange","id":7,"start":null,"end":null}),
            json!({"action":"repeatRange","id":7,"start":-1,"end":999}),
            json!({"action":"repeatRange","id":7,"start":20,"end":519}),
            json!({"action":"repeatRange","id":7,"start":3900,"end":100}),
            json!({"action":"repeatRange","id":7,"start":0,"end":4001}),
            json!({"action":"repeatRange","id":7,"start":0.5,"end":900}),
            json!({"action":"repeatRange","id":7,"start":0,"end":900,"extra":true}),
            json!({"action":"marks","id":7,"position":4}),
            json!({"action":"marks","id":7,"keep":false}),
            json!({"action":"marks","id":7,"position":4,"keep":1}),
            json!({"action":"marks","id":7,"position":-1,"keep":true}),
            json!({"action":"marks","id":7,"position":4001,"keep":true}),
            json!({"action":"marks","id":"7"}),
        ] {
            assert_eq!(validate(&cmd), None, "Unexpected command {cmd}");
        }
    }

    #[test]
    fn playback_tools_markers_are_sorted_per_title_and_reply_without_paths() {
        let mut db = open_player_core::Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let ids = db
            .import(
                &["First.mp4", "Second.mp4"].map(|name| open_player_core::Source {
                    name: name.into(),
                    location: format!("local/{name}"),
                }),
            )
            .unwrap();
        let id = ids[0];
        let read = |id| marker_response(&db, id, None).unwrap();
        let edit = |time, keep| marker_response(&db, id, Some((time, keep))).unwrap();
        assert_eq!(read(id), json!({"marks":{"id":id,"times":[]}}));
        assert_eq!(edit(2500, true), json!({"marks":{"id":id,"times":[2500]}}));
        assert_eq!(edit(0, true), json!({"marks":{"id":id,"times":[0,2500]}}));
        assert_eq!(edit(2500, true), read(id));
        assert_eq!(edit(0, false), json!({"marks":{"id":id,"times":[2500]}}));
        assert_eq!(read(ids[1]), json!({"marks":{"id":ids[1],"times":[]}}));
    }

    #[test]
    fn embedded_art_survives_playback_without_decoding_again() {
        fn atom(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
            let size = (content.len() as u32 + 8).to_be_bytes();
            [size.as_slice(), name, content].concat()
        }

        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("Movie.mp4");
        let cache = temp.path().join("art");
        let jpg = crate::test_art::jpeg();
        let data = atom(b"data", &[&[0; 8][..], &jpg].concat());
        let list = atom(b"ilst", &atom(b"covr", &data));
        let meta = atom(b"meta", &[&[0; 4][..], &list].concat());
        std::fs::write(&video, atom(b"moov", &atom(b"udta", &meta))).unwrap();

        for kind in [Artwork::Card, Artwork::Portrait] {
            for playing in [false, true] {
                let (mime, bytes) = super::local_art(
                    &cache,
                    42,
                    &video,
                    None,
                    kind,
                    false,
                    &super::AtomicBool::new(playing),
                )
                .unwrap();
                assert_eq!(mime, "image/jpeg");
                assert!(bytes == jpg.as_slice());
            }
        }
        super::covers::clear(&cache, Some(42));
        assert!(std::fs::read_dir(cache).unwrap().next().is_none());
    }

    #[test]
    #[ignore = "uses OPEN_PLAYER_CAPTURE_LIBRARY with at least 4 local videos"]
    fn measure_poster_cache() {
        use std::{env, path::PathBuf, time::Instant};
        let root = PathBuf::from(env::var_os("OPEN_PLAYER_CAPTURE_LIBRARY").unwrap());
        let mut files = std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|p| p.path())
            .filter(|p| open_player_core::is_video(p))
            .collect::<Vec<_>>();
        files.sort();
        files.truncate(8);
        assert!(files.len() >= 4);
        let dir = tempfile::tempdir().unwrap();
        let mut warm = Vec::new();
        let mut expected = Vec::new();
        for pass in 0..=10 {
            let start = Instant::now();
            let mut sizes = vec![];
            let mut first = 0.;
            for (i, path) in files.iter().enumerate() {
                let path = std::path::absolute(path).unwrap();
                let (_, data) = super::local_art(
                    dir.path(),
                    i as i64 + 1,
                    &path,
                    None,
                    Artwork::Card,
                    false,
                    &super::AtomicBool::new(pass > 0),
                )
                .expect("thumbnail");
                sizes.push(data.len());
                if i == 0 {
                    first = start.elapsed().as_secs_f64() * 1000.;
                }
            }
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            if pass == 0 {
                println!(
                    "Empty app cache, {} local cards, first {:.2} ms, total {:.2} ms, {} bytes",
                    files.len(),
                    first,
                    elapsed,
                    sizes.iter().sum::<usize>()
                );
                expected = sizes;
            } else {
                assert_eq!(sizes, expected);
                warm.push(elapsed);
            }
        }
        warm.sort_by(f64::total_cmp);
        println!(
            "Warm app cache, 10 batches, median {:.2} ms, maximum {:.2} ms",
            (warm[4] + warm[5]) / 2.,
            warm[9]
        );
    }
    #[test]
    fn art_addresses_are_catalog_ids_only() {
        assert_eq!(
            art_request("/art/4/at-1500"),
            Some((4, Artwork::Seek(1500)))
        );
        assert_eq!(art_request("/art/5/hero"), Some((5, Artwork::Hero)));
        assert_eq!(art_request("/art/5/scene"), Some((5, Artwork::Scene)));
        assert_eq!(art_request("/art/5/portrait"), Some((5, Artwork::Portrait)));
        for path in [
            "/art/../hero",
            "/art/7/scene-125",
            "/art/7/scene/any.jpg",
            "/art/C:/card",
            "/art/1/../../x",
            "/art/-2/card",
            "/art/1/at--10",
            "/art/2/at-9223372036854775807",
        ] {
            assert!(art_request(path).is_none());
        }
    }
}
