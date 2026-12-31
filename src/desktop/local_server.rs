//! State for an explicit LAN folder share. It has no SQL persistence and never
//! accepts file names from either the remote peer or the WebView.
use super::{App, Command, Event};
use open_player_core::{
    local_list::sharing::{self, Picked},
    party::{self, Room, ServerFile},
};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    path::PathBuf,
    sync::{Arc, RwLock},
    thread,
    time::{Duration, Instant},
};
use tao::{event_loop::EventLoopProxy, window::Window};

pub(super) enum Reply {
    Picked(Result<Option<Picked>, &'static str>),
    EpisodeBatch(Result<(Picked, Vec<PathBuf>), &'static str>),
    Found(Value),
    Connected(Result<Box<Room>, &'static str>),
}
#[derive(Clone, Copy, PartialEq)]
enum Job {
    Pick,
    Scan,
    Start,
    Join,
}
struct Folder {
    id: u32,
    path: PathBuf,
    name: String,
    count: usize,
    files: Vec<ServerFile>,
    reviews: Vec<u32>,
    episode_paths: Vec<PathBuf>,
}

impl Folder {
    fn episode_batch(&self) -> bool {
        !self.episode_paths.is_empty()
    }

    fn overlaps(&self, path: &std::path::Path) -> bool {
        std::iter::once(&self.path)
            .chain(self.episode_paths.iter())
            .any(|existing| existing.starts_with(path) || path.starts_with(existing))
    }

    fn summary(&self) -> Value {
        json!({"id":self.id,"name":self.name,"count":self.count})
    }
}

fn preview<'a>(folders: impl IntoIterator<Item = &'a Folder>) -> Vec<Value> {
    folders.into_iter().flat_map(|folder| folder.reviews.iter().zip(&folder.files)).enumerate().map(|(offset, (review, file))| {
        json!({"id":offset+1,"reviewId":review,"title":file.title,"folder":file.folder,
            "audioOnly":file.audio_only,"bytes":file.file.metadata().map(|v|v.len()).unwrap_or_default()})
    }).collect()
}

// Private, session-local grants used only by the host's thumbnail worker.
// Review IDs survive sorting and removal, and are never sent to guests.
pub(super) type Reviews = Arc<RwLock<HashMap<u32, File>>>;
#[derive(Default)]
pub(super) struct Server {
    generation: u64,
    job: Option<Job>,
    folders: Vec<Folder>,
    next_folder: u32,
    next_review: u32,
    pub(super) reviews: Reviews,
    pending: Option<Folder>,
    rooms: Vec<String>,
    room_modes: HashMap<String, &'static str>,
    active: bool,
    guest: bool,
    playing: Option<u32>,
    positions: HashMap<u32, i64>,
    cast_source: Option<i64>,
    changes: u64,
    check_at: Option<Instant>,
    message: &'static str,
}
fn spawn<F: FnOnce() -> Reply + Send + 'static>(
    proxy: &EventLoopProxy<Event>,
    generation: u64,
    run: F,
) {
    let proxy = proxy.clone();
    thread::spawn(move || {
        let _ = proxy.send_event(Event::Server(generation, Box::new(run())));
    });
}
fn number(value: &Value) -> Option<u32> {
    u32::try_from(value.as_u64()?)
        .ok()
        .filter(|v| (1..=i32::MAX as u32).contains(v))
}
fn episode_review_matches(folders: &[Folder], data: &Value) -> bool {
    if !data.as_object().is_some_and(|d| d.len() == 2) {
        return false;
    }
    let [folder] = folders else {
        return false;
    };
    let Some(ids) = data["reviewIds"].as_array() else {
        return false;
    };
    folder.episode_batch()
        && !folder.files.is_empty()
        && ids.len() == folder.files.len()
        && ids.len() == folder.reviews.len()
        && ids
            .iter()
            .zip(&folder.reviews)
            .all(|(id, expected)| number(id) == Some(*expected))
}

fn pick_episodes(paths: Vec<PathBuf>) -> Result<(Picked, Vec<PathBuf>), &'static str> {
    let mut roots = Vec::with_capacity(paths.len());
    let mut files = Vec::with_capacity(paths.len());
    let mut seen = HashSet::new();
    for path in paths {
        let single = sharing::pick_file(&path)?;
        if !seen.insert(single.root.to_string_lossy().to_lowercase()) {
            return Err("Two selected episodes use the same file.");
        }
        roots.push(single.root);
        files.extend(single.files);
    }
    let picked = Picked {
        root: roots.first().ok_or("Select at least one episode.")?.clone(),
        name: "Selected episodes".into(),
        files,
        skipped: 0,
    };
    Ok((picked, roots))
}

fn bounded_id(data: &Value) -> Option<u32> {
    number(&data["id"])
}

// Commands from the previous playback screen must not accidentally change
// the current title. Switching to the same title is an explicit restart only.
fn selection(data: &Value, current: Option<u32>) -> Option<(u32, bool)> {
    let id = bounded_id(data)?;
    match (current, data.get("previous")) {
        (None, None) => {}
        (Some(active), Some(value)) if number(value) == Some(active) => {}
        _ => return None,
    }
    let restart = match data.get("restart") {
        Some(value) => value.as_bool()?,
        None => false,
    };
    (Some(id) != current || restart).then_some((id, restart))
}

// Core preserves insertion order but never reuses IDs, so a later folder's
// first item need not be the previous folder's last ID plus one.
fn folder_media(folders: &[Folder], index: usize, state: &Value) -> Option<Vec<u32>> {
    let group = folders.get(index)?;
    let items = state.get("items")?.as_array()?;
    if items.len() != folders.iter().map(|f| f.count).sum::<usize>() {
        return None;
    }
    let start = folders[..index].iter().map(|f| f.count).sum::<usize>();
    items
        .get(start..start + group.count)?
        .iter()
        .filter(|entry| entry["folder"] == group.name.trim())
        .map(bounded_id)
        .collect::<Option<Vec<u32>>>()
        .filter(|ids| ids.len() == group.count && !ids.is_empty())
}

impl Server {
    pub(super) fn exclusive(&self) -> bool {
        self.active || !self.folders.is_empty() || self.job.is_some()
    }
    fn cast_player(&self, app: &App) -> bool {
        self.active
            && !app.sample
            && (self.cast_source.is_some() && self.cast_source == app.active
                || self.guest && self.playing == Some(1) && app.active == Some(party::GUEST_ID))
    }
    pub(super) fn transport(&self, app: &App, paused: bool) {
        if self.cast_player(app) {
            party::with_room(|room| room.cast_pause(paused));
        }
    }
    pub(super) fn user_seek(&self, app: &mut App, value: i64, relative: bool) {
        if !app.status.seekable || app.status.duration <= 0 {
            return;
        }
        let target = if relative {
            app.status.time.saturating_add(value)
        } else {
            value
        }
        .clamp(0, app.status.duration);
        let synced = self.cast_player(app)
            && party::with_room(|room| room.cast_seek(target)).unwrap_or(false);
        if relative && !synced {
            app.seek_by(value);
        } else {
            // Update the displayed/pending time on the same turn. Two quick
            // skips accumulate even before the next native decoder callback.
            app.seek(target);
        }
    }
    pub(super) fn playing(&self) -> Option<u32> {
        self.playing
    }

    fn review_handles(&self) {
        let Ok(mut handles) = self.reviews.write() else {
            return;
        };
        handles.clear();
        if self.guest || self.job.is_some() {
            return;
        }
        for folder in self.folders.iter().chain(self.pending.iter()) {
            for (&id, file) in folder.reviews.iter().zip(&folder.files) {
                if !file.audio_only
                    && let Ok(copy) = file.file.try_clone()
                {
                    handles.insert(id, copy);
                }
            }
        }
    }

    pub(super) fn snapshot(&self) -> Value {
        self.review_handles();
        let mut state = if self.active {
            party::with_room(|room| {
                if room.is_server() {
                    room.status()
                } else {
                    Value::Null
                }
            })
            .unwrap_or_default()
        } else {
            let items = preview(&self.folders);
            json!({"role":"off","items":items,"rooms":self.rooms,
                "scanning":self.job==Some(Job::Scan),"connecting":self.job.is_some_and(|v|v!=Job::Scan),
                "episodeReview":self.folders.iter().any(Folder::episode_batch)})
        };
        if state.is_null() {
            state = json!({"role":"off"});
        }
        if !self.active && !self.room_modes.is_empty() {
            state["roomModes"] = json!(self.room_modes);
        }
        if !self.message.is_empty() {
            state["message"] = self.message.into();
        }
        if !self.guest {
            // Sender-only navigation ID. It never enters the network catalog.
            if let Some(id) = self.cast_source {
                state["castSourceId"] = id.into();
            }
            state["folders"] = Value::Array(self.folders.iter().map(Folder::summary).collect());
            if self.active {
                state["adding"] = (self.job == Some(Job::Pick)).into();
                if let Some(folder) = &self.pending {
                    state["pending"] = json!({"folder":folder.summary(),"items":preview([folder])})
                }
            }
        }
        state
    }

    fn begin(&mut self, job: Job) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.job = Some(job);
        self.message = "";
        self.generation
    }

    fn reset(&mut self) {
        if self.active {
            party::replace(None)
        }
        if let Ok(mut handles) = self.reviews.write() {
            handles.clear()
        }
        *self = Self {
            reviews: self.reviews.clone(),
            next_review: self.next_review,
            generation: self.generation.wrapping_add(1),
            // A pending command from the last share must never approve a new folder.
            next_folder: self.next_folder,
            ..Default::default()
        };
    }

    fn stage(&mut self, picked: Picked) {
        self.stage_kind(picked, Vec::new())
    }

    fn stage_kind(&mut self, mut picked: Picked, episode_paths: Vec<PathBuf>) {
        if self.guest
            || self.pending.is_some()
            || picked.files.is_empty()
            || picked.files.len() + self.folders.iter().map(|v| v.count).sum::<usize>()
                > sharing::LIMIT
        {
            self.message = "Choose a smaller folder to share.";
            return;
        }
        if self.folders.iter().any(|folder| {
            std::iter::once(&picked.root)
                .chain(episode_paths.iter())
                .any(|path| folder.overlaps(path))
        }) {
            self.message = "That folder overlaps a folder you already chose.";
            return;
        }
        let base = picked.name.clone();
        let mut suffix = 2;
        while self
            .folders
            .iter()
            .any(|v| v.name.eq_ignore_ascii_case(&picked.name))
        {
            picked.name = format!("{base} ({suffix})");
            suffix += 1;
        }
        for entry in &mut picked.files {
            entry.folder.clone_from(&picked.name)
        }
        if self.next_folder == i32::MAX as u32 {
            self.message = "Restart the app to select another folder.";
            return;
        }
        if self.next_review > i32::MAX as u32 - picked.files.len() as u32 {
            self.message = "Restart the app to select more files.";
            return;
        }
        self.next_folder += 1;
        let folder = Folder {
            id: self.next_folder,
            path: picked.root,
            episode_paths,
            name: picked.name,
            count: picked.files.len(),
            reviews: (0..picked.files.len())
                .map(|_| {
                    self.next_review += 1;
                    self.next_review
                })
                .collect(),
            files: picked.files,
        };
        if self.active {
            self.pending = Some(folder);
        } else {
            self.folders.push(folder);
        }
        self.message = if picked.skipped > 0 {
            "Some files were skipped. Only the items below will be shared."
        } else {
            ""
        };
    }

    pub(super) fn finish(&mut self, generation: u64, result: Reply) -> bool {
        if generation != self.generation || self.job.is_none() {
            return false;
        }
        let job = self.job.take();
        self.message = "";
        match result {
            Reply::Picked(Ok(Some(folder))) => self.stage(folder),
            Reply::Picked(Ok(None)) => {}
            Reply::Picked(Err(text)) | Reply::EpisodeBatch(Err(text)) => self.message = text,
            Reply::EpisodeBatch(Ok((picked, paths))) => self.stage_kind(picked, paths),
            Reply::Found(found) => {
                self.rooms = found["rooms"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .take(32)
                    .map(String::from)
                    .collect();
                self.room_modes = self
                    .rooms
                    .iter()
                    .filter_map(|room| {
                        let mode = match found["roomModes"].get(room)?.as_str()? {
                            "audio" => "audio",
                            "video" => "video",
                            _ => return None,
                        };
                        Some((room.clone(), mode))
                    })
                    .collect();
                if found["unavailable"] == true {
                    self.message = "Connect to the same private Wi-Fi and try again."
                }
            }
            Reply::Connected(Ok(room))
                if room.alive()
                    && room.is_server()
                    && room.is_guest() == (job == Some(Job::Join)) =>
            {
                self.guest = room.is_guest();
                if self.guest
                    && let Some(at) = room.cast_position()
                {
                    self.positions.insert(1, at);
                }
                self.active = true;
                self.check_at = Some(Instant::now());
                self.changes = room.changes();
                self.rooms.clear();
                self.room_modes.clear();
                party::replace(Some(*room));
            }
            Reply::Connected(result) => {
                if job == Some(Job::Start) {
                    self.cast_source = None;
                    self.folders.clear();
                }
                self.message = result.err().unwrap_or("Connection ended. Try again.");
            }
        }
        true
    }

    fn remember(&mut self, status: &super::media::Playback) {
        let Some(id) = self.playing else { return };
        if status.state == "ended" || status.duration > 0 && status.time >= status.duration {
            self.positions.remove(&id);
        } else if matches!(status.state, "playing" | "paused") {
            // Session only. Never send a guest title or position to the library database.
            self.positions.insert(id, status.time.max(0));
        }
    }

    fn play(&mut self, data: &Value, app: &mut App, window: &Window) {
        if !self.guest || app.active != self.playing.map(|_| party::GUEST_ID) {
            return;
        }
        let Some((id, restart)) = selection(data, self.playing) else {
            return;
        };
        let Some((title, audio_only, location)) = party::with_room(|room| {
            room.select_media_for_playback(id, data["listenOnly"] == true)
                .ok()?;
            let title = room.title();
            let audio =
                room.audio_only() || (room.cast_position().is_some() && data["listenOnly"] == true);
            room.has_media(id)
                .then(|| (title, audio, super::stream::new_uri()))
        })
        .flatten() else {
            self.message = "This file is no longer available.";
            app.notify(self.message, window);
            return;
        };
        self.remember(&app.status);
        if restart {
            self.positions.remove(&id);
        }
        let position = self.positions.get(&id).copied().unwrap_or_default();
        app.items.retain(|v| v.id != party::GUEST_ID);
        app.items.push(open_player_core::Item {
            stream_bytes: None,
            id: party::GUEST_ID,
            name: "Shared media".into(),
            location,
            title,
            metadata_id: None,
            audio_only,
            season: None,
            episode: None,
            position,
            duration: 0,
            played: 0,
            hidden: false,
            finished: false,
        });
        self.playing = Some(id);
        app.open(app.items.len() - 1, window, false, restart);
    }

    fn pick(&mut self, proxy: &EventLoopProxy<Event>, single: bool) {
        if self.pending.is_some() || self.guest || self.job.is_some() {
            return;
        }
        let remaining = sharing::LIMIT.saturating_sub(self.folders.iter().map(|v| v.count).sum());
        if remaining == 0 {
            self.message = "Remove a folder before adding more files.";
            return;
        }
        spawn(proxy, self.begin(Job::Pick), move || {
            if single {
                let path = rfd::FileDialog::new()
                    .set_title("Choose a video or audio file to share")
                    .pick_file();
                return Reply::Picked(path.map(|p| sharing::pick_file(&p)).transpose());
            }
            let path = rfd::FileDialog::new()
                .set_title("Choose a media folder for Local Server")
                .pick_folder();
            Reply::Picked(path.map(|p| sharing::pick(&p, remaining)).transpose())
        });
    }

    // Change only uncommitted handles, even when the host already has guests.
    fn edit_review(&mut self, id: u32, only: bool) {
        if self.guest || self.job.is_some() || self.folders.iter().any(Folder::episode_batch) {
            return;
        }
        let folders = if self.active {
            self.pending.as_mut_slice()
        } else {
            self.folders.as_mut_slice()
        };
        if !folders.iter().any(|group| group.reviews.contains(&id)) {
            return;
        }
        for group in folders {
            for i in (0..group.files.len()).rev() {
                if (group.reviews[i] == id) != only {
                    group.files.remove(i);
                    group.reviews.remove(i);
                }
            }
            group.count = group.files.len();
        }
        if self.active {
            self.pending.take_if(|group| group.count == 0);
        } else {
            self.folders.retain(|group| group.count > 0)
        }
        self.review_handles();
    }

    fn unshare(&mut self, id: u32) {
        if self.guest || !self.active || self.job.is_some() {
            return;
        }
        let group = party::with_room(|room| {
            let state = room.status();
            let group = (0..self.folders.len()).find(|&index| {
                folder_media(&self.folders, index, &state).is_some_and(|ids| ids.contains(&id))
            })?;
            if self.folders[group].count > 1 {
                room.remove_media(&[id]).ok()?
            }
            Some(group)
        })
        .flatten();
        let Some(index) = group else {
            self.message = "This shared file is no longer available.";
            return;
        };
        if self.folders[index].count == 1 {
            self.remove(self.folders[index].id)
        } else {
            self.folders[index].count -= 1
        }
    }

    fn remove(&mut self, id: u32) {
        let Some(index) = self.folders.iter().position(|f| f.id == id) else {
            return;
        };
        if self.active {
            if self.folders.len() == 1 {
                self.reset();
                return;
            }
            let removed = party::with_room(|room| {
                let ids = folder_media(&self.folders, index, &room.status())?;
                room.remove_media(&ids).ok()
            })
            .flatten();
            if removed.is_none() {
                self.message = "Could not remove this folder. Stop sharing to disconnect everyone.";
                return;
            }
        }
        self.folders.remove(index);
    }

    fn host_action(&mut self, action: &str, data: &Value) {
        if self.guest || !self.active {
            return;
        }
        match action {
            "serverSync" if self.cast_source.is_some() => {
                let Some(room) = data["room"].as_str() else {
                    return;
                };
                let Some(device) = data["device"].as_u64().and_then(|d| u32::try_from(d).ok())
                else {
                    return;
                };
                if !party::with_room(|r| r.follow_cast(room, device).is_ok()).unwrap_or(false) {
                    self.message = "This screen is not playing yet.";
                }
                self.check_at = None;
            }
            "serverRenew" => {
                party::with_room(Room::renew_code);
            }
            "serverCancelCode" => {
                if !party::with_room(|room| room.cancel_code().is_ok()).unwrap_or(false) {
                    self.message = "Could not cancel this code.";
                }
            }
            "serverKick" => {
                if let Some(id) = bounded_id(data)
                    && !party::with_room(|room| room.disconnect_device(id).is_ok()).unwrap_or(false)
                {
                    self.message = "That device is no longer connected.";
                }
            }
            "serverUnshare" if self.job.is_none() => {
                if let Some(id) = bounded_id(data) {
                    self.unshare(id)
                }
            }
            "serverRemove" if self.job.is_none() => {
                if let Some(id) = bounded_id(data) {
                    self.remove(id);
                }
            }
            "serverDiscard" | "serverAdd" if self.job.is_none() => {
                let Some(id) = bounded_id(data) else { return };
                let Some(mut folder) = self.pending.take_if(|folder| folder.id == id) else {
                    return;
                };
                if action == "serverAdd" {
                    let files = std::mem::take(&mut folder.files);
                    if party::with_room(|room| room.add_media(files).is_ok()).unwrap_or(false) {
                        self.folders.push(folder);
                    } else {
                        self.message = "Folder not shared. Select the folder again to retry.";
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn handle(
        &mut self,
        data: &Value,
        app: &mut App,
        window: &Window,
        proxy: &EventLoopProxy<Event>,
    ) {
        let Some(action) = data["action"].as_str() else {
            return;
        };
        if action == "serverLeave" || (action == "serverClear" && !self.active) {
            if self.guest && app.active == Some(party::GUEST_ID) {
                app.stop(window);
            }
            self.reset();
            return;
        }
        self.message = "";
        if matches!(action, "serverExclude" | "serverOnly") {
            if let Some(id) = bounded_id(data) {
                self.edit_review(id, action == "serverOnly")
            }
            return;
        }
        if self.active {
            match action {
                "serverPlay" if self.guest => self.play(data, app, window),
                "serverPick" | "serverPickFile" if !self.guest && self.cast_source.is_none() => {
                    self.pick(proxy, action == "serverPickFile")
                }
                _ => self.host_action(action, data),
            }
            return;
        }
        if self.job.is_some() {
            return;
        }
        if matches!(action, "serverCast" | "serverCastTitle") {
            let Some(id) = data["id"].as_i64() else {
                return;
            };
            let details = action == "serverCastTitle";
            if id <= 0
                || id == party::GUEST_ID
                || !self.folders.is_empty()
                || data.get("audioOnly").is_some_and(|v| !v.is_boolean())
                || data.as_object().is_none_or(|fields| {
                    fields
                        .keys()
                        .any(|k| !matches!(k.as_str(), "action" | "id" | "audioOnly"))
                })
                || if details {
                    app.active.is_some() && !app.sample
                } else {
                    app.sample
                        || app.active != Some(id)
                        || !matches!(app.status.state, "playing" | "paused")
                }
            {
                self.message = "Choose a local title when playback is ready.";
                return;
            }
            let Some(item) = app.items.iter().find(|v| v.id == id) else {
                self.message = "Choose a title to cast.";
                return;
            };
            let stream = super::stream::current_ticket();
            if item.is_stream() != stream.is_some() || (details && stream.is_some()) {
                self.message = "Play the stream before casting.";
                return;
            }
            let path = PathBuf::from(&item.location);
            if stream.is_none() && (!path.is_absolute() || item.location.starts_with(r"\\")) {
                self.message = "Choose a local video to cast.";
                return;
            }
            let title = match (item.season, item.episode) {
                (Some(s), Some(e)) => format!("{} · S{s} E{e}", item.title),
                _ => item.title.clone(),
            };
            // Derive the start from the local library. Never share a preview's
            // playhead, a client-supplied path or an arbitrary offset.
            let at = if details {
                if item.finished || item.position >= item.duration {
                    0
                } else {
                    item.position.max(0)
                }
            } else {
                app.status.time.max(0)
            };
            let audio_only = item.audio_only || data["audioOnly"] == true;
            let extract_audio = audio_only && !item.audio_only;
            if extract_audio && stream.is_some() {
                self.message = "Audio-only Cast is available for supported local video files.";
                return;
            }
            if details && app.sample {
                app.stop(window);
            }
            self.cast_source = Some(id);
            spawn(proxy, self.begin(Job::Start), move || {
                let room = match stream {
                    Some(key) => Room::host_stream(key, &title, Some(at), audio_only),
                    None if extract_audio => Room::host_audio_cast(path, &title, at),
                    None => File::open(path)
                        .and_then(|file| Room::host_cast_media(file, &title, at, audio_only)),
                };
                Reply::Connected(room.map(Box::new).map_err(|_| {
                    if extract_audio {
                        "Audio-only Cast is unavailable for this file or Wi-Fi connection."
                    } else {
                        "Couldn’t cast this video. Check the file and your Wi-Fi."
                    }
                }))
            });
            return;
        }
        if app.sample {
            app.stop(window)
        }
        if app.active.is_some() {
            return;
        }
        match action {
            "serverShareEpisodes" => {
                if !self.folders.is_empty() || data.as_object().is_none_or(|d| d.len() != 2) {
                    self.message = "Finish reviewing the previous selection first.";
                    return;
                }
                let Some(ids) = data["ids"]
                    .as_array()
                    .filter(|ids| (1..=sharing::LIMIT).contains(&ids.len()))
                else {
                    self.message = "Select between one and 128 episodes.";
                    return;
                };
                let mut unique = HashSet::new();
                let mut series = None;
                let paths = ids
                    .iter()
                    .map(|value| {
                        let id = value
                            .as_i64()
                            .filter(|&id| id > 0 && id != party::GUEST_ID && unique.insert(id))?;
                        let item = app.items.iter().find(|v| {
                            v.id == id
                                && !v.is_stream()
                                && !v.audio_only
                                && !v.hidden
                                && v.episode.is_some()
                        })?;
                        let title = item.title.to_lowercase();
                        if series.get_or_insert_with(|| title.clone()) != &title {
                            return None;
                        }
                        Some(PathBuf::from(&item.location))
                    })
                    .collect::<Option<Vec<_>>>();
                let Some(paths) = paths else {
                    self.message = "Choose available local episodes from one series.";
                    return;
                };
                spawn(proxy, self.begin(Job::Pick), move || {
                    Reply::EpisodeBatch(pick_episodes(paths))
                });
            }
            "serverShareTitle" => {
                if !self.folders.is_empty() {
                    self.message = "Finish reviewing the previous selection first.";
                    return;
                }
                let Some(id) = data["id"]
                    .as_i64()
                    .filter(|&id| id > 0 && id != party::GUEST_ID)
                else {
                    return;
                };
                if data.as_object().is_none_or(|fields| fields.len() != 2) {
                    return;
                }
                let Some(item) = app.items.iter().find(|v| v.id == id && !v.is_stream()) else {
                    self.message = "Choose a local title to share.";
                    return;
                };
                // Resolve the library ID here. Only the reviewed handle can be
                // shared, and only after a separate explicit Start action.
                let path = PathBuf::from(&item.location);
                spawn(proxy, self.begin(Job::Pick), move || {
                    Reply::Picked(sharing::pick_file(&path).map(Some))
                });
            }
            "serverPick" | "serverPickFile" => self.pick(proxy, action == "serverPickFile"),
            "serverRemove" => {
                if let Some(id) = bounded_id(data) {
                    self.remove(id);
                }
            }
            "serverStart" | "serverStartEpisodes" if !self.folders.is_empty() => {
                if action == "serverStartEpisodes" && !episode_review_matches(&self.folders, data)
                    || action == "serverStart" && self.folders.iter().any(Folder::episode_batch)
                {
                    self.message = "Selection changed. Review the chosen episodes again.";
                    return;
                }
                // A title confirmation can authorize just its own reviewed handle.
                // A late tap must never start a newer selection or a folder.
                if let Some(review) = data.get("reviewId")
                    && !matches!(self.folders.as_slice(), [folder]
                        if folder.files.len() == 1 && folder.reviews.len() == 1
                            && number(review) == Some(folder.reviews[0]))
                {
                    self.message = "Selection changed. Choose the title again.";
                    return;
                }
                let files: Vec<_> = self
                    .folders
                    .iter_mut()
                    .flat_map(|f| std::mem::take(&mut f.files))
                    .collect();
                spawn(proxy, self.begin(Job::Start), move || {
                    Reply::Connected(Room::host_server(files).map(Box::new)
                    .map_err(|_|"Could not start sharing. Check your private Wi-Fi and choose the folder again."))
                });
            }
            "serverScan" if self.folders.is_empty() => {
                self.rooms.clear();
                self.room_modes.clear();
                spawn(proxy, self.begin(Job::Scan), || {
                    Reply::Found(party::discover_servers())
                });
            }
            "serverJoin" if self.folders.is_empty() => {
                let room = data["room"].as_str().unwrap_or_default();
                let code = data["code"].as_str().unwrap_or_default();
                if !self.rooms.iter().any(|v| v == room)
                    || room.len() != 6
                    || !room.bytes().all(|b| b.is_ascii_hexdigit())
                    || code.len() != 8
                    || !code.bytes().all(|b| b.is_ascii_digit())
                {
                    self.message = "Choose a nearby server and enter its eight-digit code.";
                    return;
                }
                let invitation = zeroize::Zeroizing::new(format!("{room}/{code}"));
                spawn(proxy, self.begin(Job::Join), move || {
                    Reply::Connected(
                        Room::join_server(&invitation).map(Box::new).map_err(
                            |_| "Could not join. Check the server and request a new code.",
                        ),
                    )
                });
            }
            _ => {}
        }
    }

    pub(super) fn poll(&mut self, app: &mut App, window: &Window) -> (bool, Option<Instant>) {
        if !self.active {
            return (false, None);
        }
        if app.active != Some(party::GUEST_ID) && self.playing.is_some() {
            if app.active.is_none() {
                self.remember(&app.status);
            }
            self.playing = None;
        }
        let now = Instant::now();
        if self.check_at.is_some_and(|t| t > now) {
            return (false, self.check_at);
        }
        let playing_cast = !app.sample
            && matches!(app.status.state, "paused" | "playing")
            && (self.guest && self.playing == Some(1) && app.active == Some(party::GUEST_ID)
                || self.cast_source.is_some() && self.cast_source == app.active);
        let interval = match (playing_cast, self.guest) {
            (true, true) => 140,
            (true, false) => 400,
            _ => 750,
        };
        self.check_at = Some(now + Duration::from_millis(interval));
        let status = party::with_room(|room| {
            if !room.alive() || !room.is_server() {
                return None;
            }
            let changes = room.changes();
            let changed = room.code_changed() || changes != self.changes;
            self.changes = changes;
            let revoked = self.playing.is_some_and(|id| !room.has_media(id));
            if changed && self.guest {
                self.positions.retain(|id, _| room.has_media(*id));
            }
            let adjustment = if playing_cast && !revoked {
                room.cast_tick(app.status.time, app.status.state == "playing", app.speed)
            } else {
                party::Adjustment::default()
            };
            Some((changed, revoked, adjustment))
        })
        .flatten();
        if let Some((changed, revoked, adjustment)) = status {
            if let Some(t) = adjustment.seek {
                app.seek(t);
            }
            if let Some(pause) = adjustment.pause {
                app.send(Command::Pause(pause));
            }
            if let Some(rate) = adjustment.speed {
                app.speed = rate;
                app.send(Command::Rate(rate));
            }
            if revoked {
                self.playing = None;
                if app.active == Some(party::GUEST_ID) {
                    app.stop(window);
                }
                self.message = "The host stopped sharing this title.";
                app.notify(self.message, window);
            }
            return (changed || revoked, self.check_at);
        }
        if self.guest && app.active == Some(party::GUEST_ID) {
            app.stop(window)
        }
        self.reset();
        self.message = "Local Server disconnected.";
        app.notify(self.message, window);
        (true, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_shared_files_requires_current_origin_and_session_scoped_progress() {
        use crate::desktop::media::Playback;
        assert_eq!(selection(&json!({"id":723}), None), Some((723, false)));
        assert_eq!(
            selection(&json!({"id":725,"previous":723}), Some(723)),
            Some((725, false))
        );
        assert_eq!(
            selection(&json!({"id":723,"previous":723,"restart":true}), Some(723)),
            Some((723, true))
        );
        for invalid in [
            json!({"id":1,"previous":723.5}),
            json!({"id":1,"previous":"723"}),
            json!({"id":1,"previous":722}),
            json!({"id":1}),
            json!({"id":0,"previous":723}),
            json!({"id":2147483648u64,"previous":723}),
            json!({"id":723,"previous":723}),
            json!({"id":725,"previous":723,"restart":1}),
        ] {
            assert!(selection(&invalid, Some(723)).is_none());
        }
        assert!(selection(&json!({"id":1,"previous":723}), None).is_none());
        let mut viewer = Server {
            playing: Some(723),
            ..Default::default()
        };
        let mut status = Playback {
            state: "paused",
            time: 12_500,
            duration: 80_000,
            ..Default::default()
        };
        viewer.remember(&status);
        viewer.playing = Some(725);
        status.state = "playing";
        status.time = 42_000;
        viewer.remember(&status);
        assert_eq!(viewer.positions.get(&723), Some(&12_500));
        assert_eq!(viewer.positions.get(&725), Some(&42_000));
        status.state = "ended";
        viewer.remember(&status);
        assert!(!viewer.positions.contains_key(&725));
        viewer.reset();
        assert!(viewer.positions.is_empty());
    }

    #[cfg(feature = "session-tests")]
    #[test]
    fn live_server_reviews_every_addition_and_unshares_only_the_selected_folder() {
        let temp = tempfile::tempdir().unwrap();
        let pick = |name: &str, count: usize| {
            let path = temp.path().join(name);
            std::fs::create_dir_all(&path).unwrap();
            for i in 1..=count {
                std::fs::write(
                    path.join(format!("Film.S01E{i:02}.mp4")),
                    b"\0\0\0\x20ftypisom\0\0\0\x01",
                )
                .unwrap();
            }
            sharing::pick(&path, sharing::LIMIT).unwrap()
        };
        let mut server = Server::default();
        server.stage(pick("First", 2));
        server.stage(pick("Second", 1));
        let files = server
            .folders
            .iter_mut()
            .flat_map(|v| std::mem::take(&mut v.files))
            .collect();
        let generation = server.begin(Job::Start);
        let room = Room::loopback_server(files).unwrap();
        assert!(server.finish(generation, Reply::Connected(Ok(Box::new(room)))));
        assert!(server.snapshot()["code"].is_string());
        server.host_action("serverCancelCode", &json!({}));
        assert!(server.snapshot()["code"].is_null());
        server.host_action("serverRenew", &json!({}));
        assert!(server.snapshot()["code"].is_string());

        let generation = server.begin(Job::Pick);
        assert!(server.snapshot()["adding"].as_bool().unwrap());
        assert!(server.finish(generation, Reply::Picked(Ok(Some(pick("Review", 1))))));
        let before = server.snapshot();
        assert_eq!(before["items"].as_array().unwrap().len(), 3);
        assert_eq!(before["folders"].as_array().unwrap().len(), 2);
        assert_eq!(before["pending"]["folder"]["name"], "Review");
        assert_eq!(before["pending"]["items"][0]["folder"], "Review");
        assert!(
            !before
                .to_string()
                .contains(temp.path().file_name().unwrap().to_str().unwrap())
        );
        server.host_action("serverAdd", &json!({"id":1}));
        assert_eq!(server.snapshot()["pending"]["folder"]["id"], 3);
        server.host_action("serverDiscard", &json!({"id":3}));
        assert!(server.snapshot()["pending"].is_null());
        server.host_action("serverRemove", &json!({"id":1}));
        assert_eq!(server.snapshot()["items"], json!([before["items"][2]]));
        server.stage(pick("Third", 2));
        server.host_action("serverAdd", &json!({"id":4}));
        let items = server.snapshot()["items"].clone();
        assert_eq!(items.as_array().unwrap().len(), 3);
        assert_eq!(items[0]["id"], 3);
        assert!(items[1]["id"].as_u64().unwrap() > 3);
        assert_eq!(items[2]["folder"], "Third");
        server.host_action("serverRemove", &json!({"id":4}));
        assert_eq!(server.snapshot()["items"], json!([before["items"][2]]));
        server.host_action("serverRemove", &json!({"id":2}));
        assert!(!server.exclusive());
        assert!(party::with_room(|_| true).is_none());
        server.stage(pick("Next", 1));
        assert_ne!(server.folders[0].id, 1);
    }

    #[test]
    fn episode_batch_reviews_only_selected_files_and_requires_the_exact_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = (1..=3)
            .map(|i| {
                let path = dir.path().join(format!("Sample.S01E{i:02}.mp4"));
                std::fs::write(&path, b"\0\0\0\x20ftypisom\0\0\0\x01").unwrap();
                path
            })
            .collect();
        assert!(pick_episodes(vec![files[0].clone(), files[0].clone()]).is_err());
        assert!(pick_episodes(vec![files[0].clone(), dir.path().join("Missing.mp4")]).is_err());
        let mut server = Server::default();
        let generation = server.begin(Job::Pick);
        assert!(server.finish(
            generation,
            Reply::EpisodeBatch(pick_episodes(vec![files[0].clone(), files[2].clone()]))
        ));
        let snapshot = server.snapshot();
        assert_eq!(snapshot["episodeReview"], true);
        assert_eq!(snapshot["items"].as_array().unwrap().len(), 2);
        let first = snapshot["items"][0]["reviewId"].clone();
        let last = snapshot["items"][1]["reviewId"].clone();
        assert!(episode_review_matches(
            &server.folders,
            &json!({"action":"serverStartEpisodes","reviewIds":[first,last]})
        ));
        for ids in [
            json!([]),
            json!([first]),
            json!([last, first]),
            json!([first, first]),
            json!([first, last, 99]),
        ] {
            assert!(!episode_review_matches(
                &server.folders,
                &json!({"action":"serverStartEpisodes","reviewIds":ids})
            ));
        }
        server.edit_review(number(&first).unwrap(), false);
        assert_eq!(server.snapshot()["items"].as_array().unwrap().len(), 2);
        assert!(!snapshot.to_string().contains("E02"));
    }

    #[test]
    fn local_review_removes_exact_handles_and_rejects_stale_selections() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Group");
        std::fs::create_dir(&path).unwrap();
        for name in ["A.mp4", "B.mp4", "C.mp4"] {
            std::fs::write(path.join(name), b"\0\0\0\x20ftypisom\0\0\0\x01").unwrap();
        }
        let mut server = Server::default();
        server.stage(sharing::pick(&path, 128).unwrap());
        let old = server.snapshot();
        let id = |n: usize| number(&old["items"][n]["reviewId"]).unwrap();
        server.edit_review(id(0), false);
        server.edit_review(id(0), true);
        assert_eq!(server.folders[0].count, 2);
        assert!(std::fs::remove_file(path.join("A.mp4")).is_ok());
        server.edit_review(id(2), true);
        assert_eq!(server.folders[0].count, 1);
        assert_eq!(server.folders[0].files[0].title, "C");
        assert_eq!(server.reviews.read().unwrap().len(), 1);
        server.reset();
        server.stage(sharing::pick(&path, 128).unwrap());
        server.edit_review(id(2), true);
        assert_eq!(server.folders[0].count, 2);
    }
    #[test]
    fn nearby_cast_modes_do_not_change_room_selection_and_clear_on_rescan() {
        let mut server = Server::default();
        let generation = server.begin(Job::Scan);
        assert!(server.finish(
            generation,
            Reply::Found(json!({
                "rooms":["AA0001","AA0002","AA0003","AA0004"],
                "roomModes":{"AA0001":"audio","AA0002":"video","AA0004":"unknown","AA0005":"audio"}
            })),
        ));
        let snapshot = server.snapshot();
        assert_eq!(
            snapshot["rooms"],
            json!(["AA0001", "AA0002", "AA0003", "AA0004"])
        );
        assert_eq!(snapshot["roomModes"], json!({"AA0001":"audio","AA0002":"video"}));
        let next = server.begin(Job::Scan);
        assert!(server.finish(next, Reply::Found(json!({"rooms":["AA0001"]}))));
        assert!(server.snapshot().get("roomModes").is_none());
        assert_eq!(server.snapshot()["rooms"], json!(["AA0001"]));
    }

    #[test]
    fn server_folder_review_is_opaque_and_cancellation_releases_handles() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Shelf");
        std::fs::create_dir(&path).unwrap();
        let file = path.join("Coast.2026.mp4");
        std::fs::write(&file, b"\0\0\0\x20ftypisom\0\0\0\x01").unwrap();
        let mut staged = Server::default();
        staged.stage(sharing::pick(&path, sharing::LIMIT).unwrap());
        staged.stage(sharing::pick(&path, sharing::LIMIT).unwrap());
        let state = staged.snapshot();
        assert_eq!(state["role"], "off");
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
        assert_eq!(state["items"][0]["title"], "Coast 2026");
        assert_eq!(state["folders"][0]["name"], "Shelf");
        assert!(!state.to_string().contains("mp4"));
        assert!(
            !state
                .to_string()
                .contains(temp.path().file_name().unwrap().to_str().unwrap())
        );
        let ticket = staged.begin(Job::Scan);
        staged.reset();
        assert!(!staged.finish(ticket, Reply::Found(json!({"rooms":["ABCDEF"]}))));
        assert!(!staged.exclusive());
        assert!(std::fs::remove_file(file).is_ok());
    }
}
