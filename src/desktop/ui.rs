use super::{
    Event,
    engine::Command,
    media::Playback,
    online::LookupWorker,
    pick,
    render::{Bitmap, Canvas, Rect},
    settings::{PAGES, Preferences, Setting},
    thumbnail,
};
use open_player_core::{Catalog, Item, Row, Subtitle, group};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tao::{
    event::{ElementState, KeyEvent},
    event_loop::EventLoopProxy,
    keyboard::Key,
    window::{Fullscreen, Window},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Shows,
    Movies,
    Recent,
    Library,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Video,
    Audio,
    Subtitles,
    Info,
    Queue,
    Rates,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Tab(Tab),
    Settings,
    Section(usize),
    Adjust(Setting),
    Scan,
    Season,
    ChooseSeason(u32),
    Rate,
    Picture,
    Stereo,
    AudioDelay(i64),
    Restart,
    Open,
    Folder,
    Shuffle,
    Primary,
    Forget,
    Card(usize),
    Watch(usize),
    Tile(usize, usize),
    Page(i32),
    Details,
    Back,
    Episode(usize),
    Next,
    Pause,
    Seek,
    Skip(i64),
    SetSpeed(usize),
    MiniPlayer,
    Level,
    Volume,
    Menu(Menu),
    Track(i32),
    Fullscreen,
    AddSubtitle,
    Delay(i64),
}

#[derive(Clone, Copy)]
pub struct Hit {
    pub bounds: Rect,
    pub action: Action,
}

impl Hit {
    fn contains(&self, x: f32, y: f32) -> bool {
        let r = self.bounds;
        (r.left..=r.right).contains(&x) && (r.top..=r.bottom).contains(&y)
    }
    fn center(&self) -> (f32, f32) {
        let r = self.bounds;
        ((r.left + r.right) / 2., (r.top + r.bottom) / 2.)
    }
}

pub const COLUMNS: usize = 5;
const HIDE_AFTER: Duration = Duration::from_millis(3200);
const EXPAND: Duration = Duration::from_millis(340);

struct WindowState {
    position: Option<tao::dpi::PhysicalPosition<i32>>,
    size: tao::dpi::PhysicalSize<u32>,
    maximized: bool,
}

#[derive(Clone, Copy)]
struct SeekDrag {
    press: f32,
    y: f32,
    start: i64,
    width: f32,
    thumb: bool,
    moved: bool,
}

impl SeekDrag {
    fn grab(rail: Rect, pointer: (f32, f32), time: i64, duration: i64) -> Option<Self> {
        let width = rail.right - rail.left;
        if duration <= 0
            || width <= 0.
            || pointer.0 < rail.left
            || pointer.0 > rail.right
            || pointer.1 < rail.top
            || pointer.1 > rail.bottom
        {
            return None;
        }
        let start = time.clamp(0, duration);
        let center = rail.left + width * (start as f32 / duration as f32);
        let distance = (pointer.0 - center).hypot(pointer.1 - (rail.top + rail.bottom) * 0.5);
        let thumb = distance <= 14.;
        let target = ((pointer.0 - rail.left) as f64 / width as f64 * duration as f64).round();
        Some(Self {
            press: pointer.0,
            y: pointer.1,
            start: if thumb { start } else { target as i64 },
            width,
            thumb,
            moved: false,
        })
    }

    fn motion(&mut self, x: f32, y: f32) {
        self.moved |= (x - self.press).abs().max((y - self.y).abs()) >= 4.;
    }

    fn release(mut self, pointer: (f32, f32), duration: i64) -> Option<i64> {
        self.motion(pointer.0, pointer.1);
        if self.thumb {
            self.position(pointer.0, duration)
        } else {
            (!self.moved && duration > 0).then_some(self.start.min(duration))
        }
    }

    fn position(self, x: f32, duration: i64) -> Option<i64> {
        let dx = x - self.press;
        if dx.abs() < 3. || duration <= 0 {
            return None;
        }
        let ms = self.start as f64 + dx as f64 / self.width as f64 * duration as f64;
        let target = (ms.round() as i64).clamp(0, duration);
        (target != self.start).then_some(target)
    }
}

#[cfg(test)]
#[test]
fn windows_scrubbing_requires_pressing_the_current_thumb() {
    let bar = super::render::rect(100., 40., 800., 40.);
    let grab = |x, y| SeekDrag::grab(bar, (x, y), 15_000, 60_000);
    assert!(grab(99., 60.).is_none());
    assert!(grab(300., 81.).is_none());
    assert_eq!(
        grab(150., 60.).unwrap().release((150., 60.), 60_000),
        Some(3750)
    );
    let mut tap = grab(760., 60.).unwrap();
    assert_eq!(tap.release((760., 60.), 60_000), Some(49_500));
    assert_eq!(tap.release((90., 60.), 60_000), None);
    tap.motion(100., 60.);
    assert_eq!(tap.release((760., 60.), 60_000), None);
    let drag = grab(305., 60.).unwrap();
    assert_eq!(drag.position(307., 60_000), None);
    assert_eq!(drag.position(705., 60_000), Some(45_000));
    assert_eq!(drag.position(950., 60_000), Some(60_000));
    assert_eq!(drag.position(0., 60_000), Some(0));
    assert_eq!(drag.position(305., 60_000), None);
}

pub struct App {
    pub(super) db: Catalog,
    pub embedded: bool,
    pub facts_for: Option<i64>,
    sleep_at: Option<Instant>,
    commands: Sender<Command>,
    events: EventLoopProxy<Event>,
    pub items: Vec<Item>,
    pub rows: Vec<Row>,
    pub filtered: Vec<usize>,
    pub selected: usize,
    pub offset: usize,
    pub tab: Tab,
    pub browser: super::browse::Browser,
    pub poster: Option<usize>,
    pub poster_change: Option<(Instant, Option<usize>)>,
    pending_hover: Option<(Instant, usize, usize)>,
    pub prefs: Preferences,
    pub settings: Option<usize>,
    pub online: LookupWorker,
    pub season_open: bool,
    pub sample: bool,
    pub(super) playlist: Option<open_player_core::playlists::Playlist>,
    pub credits_rect: Option<[u32; 4]>,
    pub watch_credits: bool,
    pub(super) queued_movie: Option<i64>,
    pub boost: bool,
    pub speed: f64,
    pub fit: usize,
    hold: Option<(Instant, bool, Option<usize>)>,
    pub(super) resume_hold: bool,
    pub scanning: bool,
    pub query: String,
    pub detail: bool,
    pub active: Option<i64>,
    pub status: Playback,
    pub menu: Option<Menu>,
    pub focus: Action,
    pub hits: Vec<Hit>,
    pub ctrl: bool,
    pub controls: bool,
    pub notice: Option<(String, Instant)>,
    pub animation: Option<(Instant, Rect, bool)>,
    pub seek_preview: Option<i64>,
    pending_seek: Option<(i64, Instant)>,
    pub preview: Option<(i64, Option<Bitmap>)>,
    preview_busy: bool,
    pub images: HashMap<i64, Bitmap>,
    thumb_requests: Sender<(i64, PathBuf)>,
    suspend_covers: Arc<AtomicBool>,
    requested: HashSet<i64>,
    pub episode_page: usize,
    pub track_page: usize,
    pub shown_subtitles: Vec<Subtitle>,
    last_input: Instant,
    last_save: Instant,
    pointer: (f32, f32),
    dragging: Option<SeekDrag>,
    surface_press: Option<(f32, f32)>,
    level_drag: bool,
    restore_window: Option<WindowState>,
    last_volume: i32,
    cast_muted_source: Option<i64>,
    pub transition: Option<(Instant, Action)>,
    pub expanded_from: Option<Rect>,
}

impl App {
    pub fn new(
        db: Catalog,
        commands: Sender<Command>,
        events: EventLoopProxy<Event>,
    ) -> rusqlite::Result<Self> {
        let prefs: Preferences =
            serde_json::from_str(&db.preferences("windows")?).unwrap_or_default();
        let items = db.items()?;
        let rows = group(&items);
        let selected = rows.first().map_or(0, |row| row.current);
        let thumb_events = events.clone();
        let suspend_covers = Arc::new(AtomicBool::new(false));
        let suspended = suspend_covers.clone();
        let (thumb_requests, requests) = mpsc::channel::<(i64, PathBuf)>();
        thread::spawn(move || {
            while let Ok((id, path)) = requests.recv() {
                if suspended.load(Ordering::Relaxed) {
                    continue;
                }
                let image = thumbnail::read(&path).or_else(|| {
                    if suspended.load(Ordering::Relaxed)
                        || path.to_string_lossy().starts_with(r"\\")
                    {
                        None
                    } else {
                        thumbnail::keyframe(&path, 2400)
                    }
                });
                if thumb_events
                    .send_event(Event::Thumbnail(id, image))
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            db,
            commands,
            events,
            filtered: { (0..rows.len()).collect() },
            browser: super::browse::Browser::new(&items, &rows),
            items,
            rows,
            selected,
            offset: 0,
            tab: Tab::Home,
            settings: None,
            pending_hover: None,
            poster: None,
            poster_change: None,
            online: LookupWorker::default(),
            season_open: false,
            sample: false,
            credits_rect: None,
            watch_credits: false,
            queued_movie: None,
            playlist: None,
            boost: false,
            hold: None,
            resume_hold: false,
            scanning: false,
            speed: prefs.speed(),
            fit: prefs.get(Setting::Fit),
            prefs,
            query: String::new(),
            detail: false,
            active: None,
            status: Playback::default(),
            menu: None,
            focus: Action::Primary,
            hits: vec![],
            ctrl: false,
            controls: true,
            notice: None,
            animation: None,
            seek_preview: None,
            pending_seek: None,
            images: HashMap::new(),
            preview: None,
            preview_busy: false,
            embedded: false,
            facts_for: None,
            sleep_at: None,
            thumb_requests,
            suspend_covers,
            requested: HashSet::new(),
            episode_page: 0,
            track_page: 0,
            shown_subtitles: vec![],
            last_input: Instant::now(),
            last_save: Instant::now(),
            pointer: (-1., -1.),
            dragging: None,
            surface_press: None,
            level_drag: false,
            restore_window: None,
            last_volume: 100,
            cast_muted_source: None,
            transition: None,
            expanded_from: None,
        })
    }

    pub fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    // Keep the redirect across a replay of the same title, but never mute
    // another local movie, a preview, or the device's system mixer.
    pub(super) fn cast_audio(&mut self, source: Option<i64>) {
        let previous = std::mem::replace(&mut self.cast_muted_source, source);
        if previous != source
            && !self.sample
            && let Some(id) = self.active
            && (previous == Some(id) || source == Some(id))
        {
            self.send(Command::CastMute(id, source == Some(id)));
        }
    }

    pub fn notify(&mut self, text: impl Into<String>, window: &Window) {
        self.notice = Some((text.into(), Instant::now() + Duration::from_millis(3400)));
        window.request_redraw();
    }

    pub fn drop_images(&mut self) {
        self.images.clear();
        self.requested.clear();
        self.preview = None;
    }

    pub fn fetch(&mut self, index: usize) {
        let item = &self.items[index];
        if self.active.is_none() && self.requested.insert(item.id) {
            let _ = self
                .thumb_requests
                .send((item.id, PathBuf::from(&item.location)));
        }
    }

    pub fn row(&self) -> Option<&Row> {
        self.rows
            .iter()
            .find(|row| row.entries.contains(&self.selected))
    }

    pub(super) fn movie_target(&self, target: i64) -> Option<usize> {
        let source = self.items.get(self.selected)?;
        let eligible = |v: &open_player_core::Item| {
            v.id > 0
                && v.id != open_player_core::party::GUEST_ID
                && !v.audio_only
                && !v.is_stream()
                && v.episode.is_none()
        };
        if self.sample
            || self.playlist.is_some()
            || self.active != Some(source.id)
            || !eligible(source)
            || source.id == target
            || !self.prefs.enabled(Setting::NextMovie)
            || self.prefs.get(Setting::Repeat) != 0
        {
            return None;
        }
        self.items
            .iter()
            .position(|v| v.id == target && eligible(v))
    }

    fn open_next(&mut self, index: usize, window: &Window) {
        let list = self.playlist.take();
        self.open(index, window, false, true);
        self.playlist = list;
    }

    pub fn next(&self) -> Option<usize> {
        if let Some(list) = &self.playlist {
            let target = list.next(self.active?)?;
            return self.items.iter().position(|i| i.id == target);
        }
        let row = self.row()?;
        let pos = row.entries.iter().position(|&i| i == self.selected)?;
        row.entries.get(pos + 1).copied()
    }

    fn filter(&mut self) {
        let query = self.query.trim().to_lowercase();

        self.filtered = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(index, row)| {
                let matches = match self.tab {
                    Tab::Shows => self.items[row.current].episode.is_some(),
                    Tab::Movies => self.items[row.current].episode.is_none(),
                    Tab::Recent => self.items[row.current].watching(),
                    Tab::Search => row.entries.iter().any(|&i| {
                        self.items[i].name.to_lowercase().contains(&query)
                            || self.items[i].title.to_lowercase().contains(&query)
                    }),
                    _ => true,
                };
                matches.then_some(index)
            })
            .collect();
        self.offset = 0;
        self.poster = None;
        self.poster_change = None;
    }

    pub(super) fn reload(&mut self, keep: Option<i64>, window: &Window) {
        match self.db.items() {
            Ok(items) => self.items = items,
            Err(e) => {
                self.notify(format!("Could not read library. {e}"), window);
                return;
            }
        }
        self.rows = group(&self.items);
        self.browser.rebuild(&self.items, &self.rows, keep);
        self.filter();
        self.selected = self
            .items
            .iter()
            .position(|v| Some(v.id) == keep)
            .unwrap_or_else(|| self.rows.first().map_or(0, |r| r.current));
        self.episode_page = 0;
    }

    pub fn save_progress(&mut self, ended: bool) {
        if self.sample || (!ended && !self.prefs.enabled(Setting::Resume)) {
            return;
        }
        let Some(id) = self.active else { return };
        if id == open_player_core::party::GUEST_ID {
            return;
        }
        if !ended
            && (self.status.state == "ended" || self.status.time == 0 || self.status.duration == 0)
        {
            return;
        }
        if let Err(e) = self
            .db
            .progress(id, self.status.time, self.status.duration, ended)
        {
            self.notice = Some((
                format!("Watch history could not be saved. {e}"),
                Instant::now() + HIDE_AFTER,
            ));
        }
        self.last_save = Instant::now();
    }

    pub(super) fn set_sleep(&mut self, minutes: u64) {
        self.sleep_at = (1..=180)
            .contains(&minutes)
            .then(|| Instant::now() + Duration::from_secs(minutes * 60));
    }

    pub(super) fn sleep_seconds(&self) -> u64 {
        self.sleep_at.map_or(0, |t| {
            t.saturating_duration_since(Instant::now()).as_secs() + 1
        })
    }

    fn start(&mut self, index: usize, window: &Window) {
        self.open(index, window, false, false);
    }

    pub(super) fn open(&mut self, index: usize, window: &Window, preview: bool, restart: bool) {
        self.open_source(index, window, preview, restart, None);
    }

    pub(super) fn open_source(
        &mut self,
        index: usize,
        window: &Window,
        preview: bool,
        restart: bool,
        picked: Option<(open_player_core::torrent::Torrent, u32)>,
    ) {
        let Some(target) = self.items.get(index) else {
            return;
        };
        let path = if target.is_stream() {
            if preview {
                return;
            }
            if open_player_core::party::with_room(|_| true).unwrap_or(false) {
                self.notify("Leave the connected session before streaming.", window);
                return;
            }
            let from_history = picked.is_none();
            let Some((meta, slot)) = picked.or_else(|| {
                self.db
                    .saved_stream(target.id, |d| super::torrent_picker::protect(d, false))
            }) else {
                self.notify("Open the original stream again on this device.", window);
                return;
            };
            if let Err(error) = meta.check_route() {
                // A saved proxy may not support the selected torrent's
                // discovery method. Review only this entry, never connect
                // directly just because its last playback used Allow once.
                if from_history
                    && self.embedded
                    && meta.can_use_peers()
                    && (self.active.is_none() || self.sample)
                    && self
                        .events
                        .send_event(Event::ReviewStream(target.id))
                        .is_ok()
                {
                    return;
                }
                self.notify(error, window);
                return;
            }
            let file = PathBuf::from(super::stream::new_uri());
            let key = super::stream::generation(&file).expect("new stream");
            let meta = meta.buffering(
                self.prefs.enabled(Setting::StreamRam),
                self.prefs.enabled(Setting::Low),
                self.prefs
                    .enabled(Setting::StreamDisk)
                    .then(super::data_directory)
                    .and_then(Result::ok),
            );
            if open_player_core::torrent::start(meta, slot, key).is_err() {
                self.notify("Could not start this stream.", window);
                return;
            }
            file
        } else {
            if super::stream::streaming() {
                super::stream::invalidate()
            }
            PathBuf::from(&target.location)
        };
        if self.active.is_some() && self.status.state != "ended" {
            self.save_progress(false);
        }
        // Cast uses an explicit starting offset, separate from watch history.
        let casting = self.items[index].id == open_player_core::party::GUEST_ID
            && open_player_core::party::with_room(|r| r.cast_position().is_some()).unwrap_or(false);
        let restart = restart || (!casting && !self.prefs.enabled(Setting::Resume));
        // A timer belongs to this viewing session. Starting a new episode,
        // replaying a file or changing the decoder must not extend it.
        if preview || self.items[index].id == open_player_core::party::GUEST_ID {
            self.sleep_at = None;
        } else if self.active.is_none() || self.sample {
            self.set_sleep([0, 15, 30, 45, 60, 90][self.prefs.get(Setting::Sleep)]);
        }
        self.selected = index;
        self.hold = None;
        self.pending_hover = None;
        self.boost = false;
        self.settings = None;
        self.season_open = false;
        self.sample = preview;
        self.playlist = None;
        self.credits_rect = None;
        self.watch_credits = false;
        self.queued_movie = None;
        self.speed = if preview { 1. } else { self.prefs.speed() };
        // Crop only the background sample. Full playback keeps the user's fit.
        self.fit = if preview {
            1
        } else {
            self.prefs.get(Setting::Fit)
        };
        let item = &self.items[index];
        let id = item.id;
        self.active = Some(id);
        self.pending_seek = None;
        self.shown_subtitles = self.db.subtitles(id).unwrap_or_default();
        let captions = self
            .shown_subtitles
            .iter()
            .map(|s| PathBuf::from(&s.location))
            .collect();
        self.suspend_covers.store(true, Ordering::Relaxed);
        self.requested.retain(|key| self.images.contains_key(key));
        self.preview = None;
        let start = if restart { 0 } else { item.position };
        self.status = Playback {
            state: "loading",
            time: start,
            duration: item.duration,
            volume: self.last_volume,
            ..Default::default()
        };
        self.menu = None;
        self.focus = Action::Pause;
        self.animation = None;
        self.notice = None;
        self.seek_preview = None;
        self.dragging = None;
        self.surface_press = None;
        self.level_drag = false;
        self.last_save = Instant::now();
        self.send(Command::Play {
            id: if preview { -id } else { id },
            file: path,
            start,
            choices: if id == open_player_core::party::GUEST_ID {
                Default::default()
            } else {
                self.db.choices(id).unwrap_or_default()
            },
            options: Box::new(super::media::Options {
                listen_only: id == open_player_core::party::GUEST_ID && item.audio_only,
                mute_cast: !preview && self.cast_muted_source == Some(id),
                ..self.prefs.output_options(preview)
            }),
            rate: self.speed,
            fit: self.fit,
            preview,
            captions,
        });
        self.interact(window);
    }

    pub fn attach(&mut self, paths: Vec<PathBuf>, window: &Window) {
        if let Some(id) = self.active {
            self.attach_to(id, paths, window)
        }
    }
    pub(super) fn attach_to(&mut self, id: i64, paths: Vec<PathBuf>, window: &Window) {
        // A picker can outlive the current title or episode.
        if id <= 0
            || id == open_player_core::party::GUEST_ID
            || !self.items.iter().any(|v| v.id == id)
        {
            return;
        }
        let playing = self.active == Some(id) && !self.sample;
        let saved = if playing {
            None
        } else {
            self.db.subtitles(id).ok()
        };
        let attached = saved.as_deref().unwrap_or(&self.shown_subtitles);
        let files: Vec<_> = paths
            .into_iter()
            .filter(|p| p.is_absolute() && super::is_caption(p))
            .filter(|p| !attached.iter().any(|s| Path::new(&s.location) == p))
            .collect();
        if files.is_empty() {
            self.notify("Those subtitle files are already attached.", window);
            return;
        }
        let captions: Vec<_> = files
            .iter()
            .map(|p| Subtitle {
                name: p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                location: p.to_string_lossy().into_owned(),
            })
            .collect();
        match self.db.attach(id, &captions) {
            Ok(()) if playing => {
                self.shown_subtitles.extend(captions);
                self.send(Command::Subtitle(files));
                if !self.embedded {
                    self.menu = Some(Menu::Subtitles);
                }
                self.track_page = 0;
                self.notify("Subtitle files attached", window);
            }
            Ok(()) => self.notify("Subtitles added", window),
            Err(e) => self.notify(e.to_string(), window),
        }
    }

    pub(super) fn stop(&mut self, window: &Window) {
        self.status.repeat_range = None;
        self.sleep_at = None;
        if self.mini() {
            self.toggle_mini(window);
        }
        if self.status.state != "ended" {
            self.save_progress(false);
        }
        let id = self.active.take();
        if id == Some(open_player_core::party::GUEST_ID) || super::stream::streaming() {
            super::stream::invalidate();
        }
        let was_sample = self.sample;
        self.sample = false;
        self.playlist = None;
        self.credits_rect = None;
        self.watch_credits = false;
        self.queued_movie = None;
        self.hold = None;
        self.boost = false;
        self.send(Command::Stop {
            keep_output: was_sample,
        });
        self.suspend_covers.store(false, Ordering::Relaxed);
        self.preview = None;
        self.menu = None;
        self.seek_preview = None;
        self.dragging = None;
        self.surface_press = None;
        self.level_drag = false;
        // Preview playback never writes progress, so the existing rows and
        // thumbnails remain valid. Avoid rebuilding the whole catalog here.
        if !was_sample {
            self.reload(id, window);
        }
        window.set_cursor_visible(true);
        self.focus = Action::Primary;
        if !self.detail
            && let Some((r, c)) = self.browser.position()
        {
            self.go_tile(r, c);
        }
        window.request_redraw();
    }

    pub fn event(&mut self, event: Event, canvas: Option<&Canvas>, window: &Window) {
        match event {
            Event::Facts(seq, data, offline) => {
                self.online.result(seq, data, offline);
                window.request_redraw();
            }
            Event::Imported(first, count, skipped) => {
                self.scanning = false;
                // An asynchronous import must not replace a shared selection.
                // The library is refreshed when the current player closes.
                if self.active == Some(open_player_core::party::GUEST_ID)
                    || self.active.is_some()
                        && open_player_core::party::with_room(|room| !room.is_server())
                            .unwrap_or(false)
                {
                    return;
                }
                let keep = self.active.or(first);
                self.reload(keep, window);
                if count == 0 {
                    self.notify(
                        "No supported videos found. Check the selected files or folder.",
                        window,
                    );
                } else if let Some(id) = first {
                    if let Some(i) = self.items.iter().position(|item| item.id == id) {
                        self.start(i, window);
                    }
                } else {
                    if self.active.is_none() {
                        self.change_tab(Tab::Home);
                    }
                    let extra = if skipped > 0 {
                        format!(" · {skipped} unreadable")
                    } else {
                        String::new()
                    };
                    self.notify(
                        format!(
                            "{count} video{} found{extra}",
                            if count == 1 { "" } else { "s" }
                        ),
                        window,
                    );
                }
            }
            Event::SnapshotPath(id, path) if self.active == Some(id) && !self.sample => {
                self.send(Command::Snapshot(id, path))
            }
            Event::SnapshotSaved(id) if self.active == Some(id) => {
                self.notify("Frame saved", window)
            }
            Event::Preview(id, ms, pixels) => {
                self.preview_busy = false;
                if self.active == Some(id) {
                    self.preview = Some((ms, pixels.and_then(|p| canvas?.upload(&p).ok())));
                    if self.seek_preview.is_some() {
                        window.request_redraw();
                    }
                }
            }
            Event::Thumbnail(id, pixels) => {
                if self.active.is_some() {
                    self.requested.remove(&id);
                    return;
                }
                if let Some(bitmap) = pixels.and_then(|p| canvas?.upload(&p).ok()) {
                    if self.images.len()
                        >= if self.prefs.enabled(Setting::Low) {
                            16
                        } else {
                            24
                        }
                    {
                        let visible: HashSet<_> = self
                            .hits
                            .iter()
                            .filter_map(|h| match h.action {
                                Action::Card(i) => self
                                    .filtered
                                    .get(i)
                                    .map(|&r| self.items[self.rows[r].current].id),
                                Action::Episode(i) => self.items.get(i).map(|item| item.id),
                                _ => None,
                            })
                            .collect();
                        if let Some(key) =
                            self.images.keys().copied().find(|id| !visible.contains(id))
                        {
                            self.requested.remove(&key);
                            self.images.remove(&key);
                        }
                    }
                    self.images.insert(id, bitmap);
                    if self.active.is_none() {
                        window.request_redraw();
                    }
                }
            }
            Event::Status(origin, status) if origin.matches(self.active, self.sample) => {
                let id = origin.id;
                let changed = status.state != self.status.state;
                if self
                    .items
                    .get(self.selected)
                    .is_some_and(|v| v.id == id && v.is_stream())
                    && (self.status.audio.is_empty() && !status.audio.is_empty()
                        || self.status.subtitles.len() <= 1 && status.subtitles.len() > 1
                        || self.status.width == 0 && status.width > 0)
                {
                    super::probe::remember_tracks(&self.db, id, &status);
                }
                self.status = status;
                // A seek is asynchronous. A pre-seek time sample can arrive
                // after moving the slider, even if the user closes immediately.
                if let Some((target, requested)) = self.pending_seek {
                    if self.status.time.abs_diff(target) <= 250
                        || requested.elapsed() > Duration::from_secs(3)
                        || self.status.state == "ended"
                    {
                        self.pending_seek = None;
                    } else {
                        self.status.time = target;
                    }
                }
                if self.status.state == "ended" {
                    if self.sample || id == open_player_core::party::GUEST_ID {
                        self.stop(window);
                        return;
                    }
                    self.save_progress(true);
                    let repeat = self.prefs.get(Setting::Repeat);
                    let sharing = open_player_core::party::with_room(|room| !room.is_server())
                        .unwrap_or(false);
                    if !sharing && (repeat == 1 || (repeat == 2 && self.playlist.is_none())) {
                        let index = if repeat == 1 {
                            self.selected
                        } else {
                            self.next()
                                .or_else(|| self.row()?.entries.first().copied())
                                .unwrap_or(self.selected)
                        };
                        self.open_next(index, window);
                        return;
                    }
                    if !sharing
                        && !self.watch_credits
                        && let Some(next) = self
                            .queued_movie
                            .and_then(|id| self.movie_target(id))
                            .or_else(|| {
                                self.prefs
                                    .enabled(Setting::AutoNext)
                                    .then(|| self.next())
                                    .flatten()
                            })
                    {
                        // The countdown runs against the media clock before EOF.
                        self.open_next(next, window);
                        return;
                    } else if self.embedded && !self.mini() {
                        // Keep the native last frame until the user leaves,
                        // replays or chooses a different local title.
                        self.credits_rect = None;
                        self.focus = Action::Next;
                        self.suspend_covers.store(false, Ordering::Relaxed);
                        self.interact(window);
                    } else {
                        self.stop(window);
                    }
                } else if self.last_save.elapsed() > Duration::from_secs(5)
                    || (changed && self.status.state == "paused")
                {
                    self.save_progress(false);
                }
                if self.controls || changed {
                    window.request_redraw();
                }
            }
            Event::Failure(origin, error) if origin.matches(self.active, self.sample) => {
                let sample = self.sample;
                self.stop(window);
                if !sample {
                    self.notify(error, window);
                }
            }
            Event::Error(text) => {
                self.scanning = false;
                self.notify(text, window);
            }
            _ => {}
        }
    }

    fn change_tab(&mut self, tab: Tab) {
        self.detail = false;
        self.settings = None;
        self.season_open = false;
        self.tab = tab;
        self.browser.reset();
        self.pending_hover = None;
        self.query.clear();
        self.animation = None;
        self.filter();
        if let Some(&first) = self.filtered.first() {
            self.selected = self.rows[first].current;
        }
        self.focus = Action::Tab(tab);
    }

    pub fn page_size(&self) -> usize {
        COLUMNS
    }

    fn page(&mut self, direction: i32) {
        let size = self.page_size();
        self.offset = if direction < 0 {
            self.offset.saturating_sub(size)
        } else if self.offset + size < self.filtered.len() {
            self.offset + size
        } else {
            self.offset
        };
        if let Some(&r) = self.filtered.get(self.offset) {
            self.selected = self.rows[r].current;
            self.focus(Action::Card(self.offset));
        }
    }

    fn select_card(&mut self, index: usize) {
        if let Some(&r) = self.filtered.get(index) {
            self.selected = self.rows[r].current;
            self.select_episode_page();
        }
    }

    pub fn season_entries(&self) -> Vec<usize> {
        let season = self.items.get(self.selected).and_then(|v| v.season);
        self.row()
            .into_iter()
            .flat_map(|r| r.entries.iter())
            .copied()
            .filter(|&i| self.items[i].season == season)
            .collect()
    }

    fn select_episode_page(&mut self) {
        self.episode_page = self
            .season_entries()
            .iter()
            .position(|&i| i == self.selected)
            .unwrap_or(0)
            / COLUMNS
            * COLUMNS;
    }

    fn show_details(&mut self, action: Action) {
        if self.items.is_empty() {
            return;
        }
        if let Action::Card(i) = action {
            self.select_card(i);
        }
        self.expanded_from = self
            .hits
            .iter()
            .find(|h| h.action == action)
            .map(|h| h.bounds);
        self.animation = self.expanded_from.map(|r| (Instant::now(), r, true));
        self.select_episode_page();
        self.detail = true;
        self.focus = Action::Primary;
    }

    pub fn back(&mut self, window: &Window) {
        if self.settings.take().is_some() {
            self.focus = Action::Settings;
        } else if self.season_open {
            self.season_open = false;
            self.focus = Action::Season;
        } else if let Some(menu) = self.menu.take() {
            self.focus = Action::Menu(menu);
            self.interact(window);
        } else if self.active.is_some() {
            self.stop(window);
        } else if self.detail {
            self.detail = false;
            self.animation = self.expanded_from.map(|r| (Instant::now(), r, false));
            self.focus = self
                .filtered
                .iter()
                .position(|&r| self.rows[r].entries.contains(&self.selected))
                .map(Action::Card)
                .unwrap_or(Action::Primary);
            if let Some((r, c)) = self.browser.position() {
                self.go_tile(r, c);
            }
        } else if self.browser.position().is_some() {
            self.leave_collection();
        } else if self.tab != Tab::Home {
            self.change_tab(Tab::Home);
        } else if window.fullscreen().is_some() {
            window.set_fullscreen(None);
        }
        window.request_redraw();
    }

    fn interact(&mut self, window: &Window) {
        self.last_input = Instant::now();
        self.controls = true;
        window.set_cursor_visible(true);
        window.request_redraw();
    }

    pub(super) fn repeat_range(&mut self, range: Option<[i64; 2]>) {
        let Some(id) = self.active else { return };
        if self.sample || id <= 0 || id == open_player_core::party::GUEST_ID {
            return;
        }
        if range.is_some() {
            // The native loop starts at A, superseding any pending slider seek.
            self.pending_seek = None;
            self.credits_rect = None;
        } else {
            self.status.repeat_range = None;
        }
        self.send(Command::RepeatRange(id, range));
    }

    pub(super) fn seek(&mut self, time: i64) {
        if !self.status.seekable || self.status.duration <= 0 {
            return;
        }
        let time = time.clamp(0, self.status.duration);
        self.status.time = time;
        self.pending_seek = Some((time, Instant::now()));
        self.send(Command::Seek(time));
    }

    pub(super) fn seek_by(&mut self, delta: i64) {
        let Some(id) = self.active else { return };
        if self.sample || delta == 0 || !self.status.seekable || self.status.duration <= 0 {
            return;
        }
        // The worker receives seeks in order. Let its live position supersede
        // any absolute target we were still displaying for an earlier drag.
        self.pending_seek = None;
        self.send(Command::SeekBy { id, delta });
    }

    pub fn mini(&self) -> bool {
        self.restore_window.is_some()
    }

    /// PiP is a playback-only action. This native check rejects stale UI
    /// messages that arrive while Home, Settings, previews, or local audio
    /// are visible.
    pub fn can_mini(&self) -> bool {
        if self.sample
            || !matches!(self.status.state, "playing" | "paused")
            || self.active != self.items.get(self.selected).map(|item| item.id)
        {
            return false;
        }
        self.items
            .get(self.selected)
            .is_some_and(|item| !item.audio_only || item.id == open_player_core::party::GUEST_ID)
    }

    // Keep the normal title bar for moving and resizing a floating player.
    fn toggle_mini(&mut self, window: &Window) {
        use tao::dpi::LogicalSize;
        if let Some(state) = self.restore_window.take() {
            window.set_always_on_top(false);
            window.set_min_inner_size(Some(LogicalSize::new(720., 420.)));
            window.set_inner_size(state.size);
            if let Some(pos) = state.position {
                window.set_outer_position(pos);
            }
            window.set_maximized(state.maximized);
        } else if !self.can_mini() {
            self.notify(
                "Picture-in-picture is available during playback only",
                window,
            );
        } else if window.fullscreen().is_none() {
            self.restore_window = Some(WindowState {
                size: window.inner_size(),
                position: window.outer_position().ok(),
                maximized: window.is_maximized(),
            });
            window.set_maximized(false);
            window.set_min_inner_size(Some(LogicalSize::new(360., 203.)));
            window.set_inner_size(LogicalSize::new(512., 288.));
            window.set_always_on_top(true);
        } else {
            window.set_fullscreen(None);
            self.notify(
                "Select the mini player again after leaving full screen",
                window,
            );
        }
    }

    pub fn queue_items(&self) -> Vec<usize> {
        if self.items[self.selected].episode.is_some() {
            return self.row().map(|r| r.entries.clone()).unwrap_or_default();
        }
        self.rows
            .iter()
            .map(|r| r.current)
            .filter(|&i| self.items[i].watching())
            .collect()
    }

    pub(super) fn multiple_video_tracks(&self) -> bool {
        !self.sample
            && self.status.video.len() > 1
            && matches!(self.status.state, "playing" | "paused")
            && self
                .items
                .get(self.selected)
                .is_some_and(|item| !item.audio_only && item.id > 0 && self.active == Some(item.id))
    }

    fn drag_level(&mut self) {
        if let Some(target) = self.hits.iter().find(|h| h.action == Action::Level) {
            let r = target.bounds;
            let level = (((self.pointer.0 - r.left) / (r.right - r.left)).clamp(0., 1.) * 100.)
                .round() as i32;
            if level != self.status.volume {
                self.volume(level - self.status.volume.max(0));
            }
        }
    }

    pub(super) fn volume_limit(&self) -> i32 {
        if !self.sample
            && self.prefs.enabled(Setting::BoostSound)
            && self.prefs.get(Setting::Sound) != 2
        {
            200
        } else {
            100
        }
    }

    pub(super) fn volume(&mut self, delta: i32) {
        if !self.sample && self.active.is_some() && self.active == self.cast_muted_source {
            return;
        }
        let value = (self.status.volume.max(0) + delta).clamp(0, self.volume_limit());
        if value != 0 {
            self.last_volume = value;
        }
        self.status.volume = value;
        self.send(Command::Volume(value));
    }

    pub fn scan(&mut self, window: &Window) {
        if self.scanning {
            return;
        }
        self.settings = None;
        self.scanning = true;
        self.notify("Finding movies and episodes in Videos…", window);
        let _ = self
            .events
            .send_event(Event::Scan(self.prefs.enabled(Setting::Filter)));
    }

    fn preference(&mut self, key: Setting, forward: bool, window: &Window) {
        self.prefs.cycle(key, forward);
        if let Ok(raw) = serde_json::to_string(&self.prefs)
            && self.db.put_preferences("windows", &raw).is_err()
        {
            self.notify("Could not save settings.", window);
        }
        window.request_redraw();
    }

    pub(super) fn activate(&mut self, action: Action, window: &Window) {
        self.interact(window);
        if !matches!(action, Action::Fullscreen | Action::Volume)
            && !(self.menu.is_some() && action == Action::Pause)
        {
            self.focus = action;
        }
        match action {
            Action::Open | Action::Folder | Action::AddSubtitle => {
                pick(action, self.active, self.events.clone())
            }
            Action::Tab(tab) => self.change_tab(tab),
            Action::Settings => {
                self.settings = Some(0);
                self.focus = Action::Section(0);
                self.season_open = false;
            }
            Action::Scan => self.scan(window),
            Action::Section(n) => {
                self.settings = Some(n.min(PAGES.len() - 1));
            }
            Action::Adjust(key) => self.preference(key, true, window),
            Action::Restart => self.open(self.selected, window, false, true),
            Action::Rate => {
                self.speed = if self.speed >= 3. {
                    0.25
                } else {
                    self.speed + 0.25
                };
                self.send(Command::Rate(self.speed));
            }
            Action::Picture => {
                self.fit = (self.fit + 1) % 3;
                self.send(Command::Fit(self.fit));
            }
            Action::Stereo => {
                self.send(Command::Downmix);
                self.back(window);
                self.notify("Stereo output for this video", window);
            }
            Action::AudioDelay(delta) => {
                self.send(Command::AudioDelay(if delta == 0 {
                    0
                } else {
                    self.status.audio_delay + delta
                }));
            }
            Action::Season => {
                self.season_open = !self.season_open;
                self.focus = if self.season_open {
                    Action::ChooseSeason(self.items[self.selected].season.unwrap_or_default())
                } else {
                    Action::Season
                };
            }
            Action::ChooseSeason(number) => {
                if let Some(&index) = self.row().and_then(|r| {
                    r.entries
                        .iter()
                        .find(|&&i| self.items[i].season == Some(number))
                }) {
                    self.selected = index;
                    self.episode_page = 0;
                    self.focus = Action::Episode(index);
                }
                self.season_open = false;
            }
            Action::Shuffle => {
                let unseen: Vec<_> = self
                    .rows
                    .iter()
                    .map(|r| r.current)
                    .filter(|&i| !self.items[i].finished)
                    .collect();
                let seed = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .subsec_nanos() as usize;
                if !unseen.is_empty() {
                    self.start(unseen[seed % unseen.len()], window);
                } else if !self.rows.is_empty() {
                    self.start(self.rows[seed % self.rows.len()].current, window);
                }
            }
            Action::Watch(i) => {
                self.select_card(i);
                self.start(self.selected, window);
            }
            Action::Tile(r, c) => {
                self.pending_hover = None;
                if self.browser.position() == Some((r, c)) {
                    self.show_details(action);
                } else {
                    self.go_tile(r, c);
                }
            }
            Action::Card(_) | Action::Details => self.show_details(action),
            Action::Page(delta) => {
                if self.menu.is_some() {
                    self.track_page = self.track_page.saturating_add_signed(delta as isize * 5);
                } else if self.detail {
                    self.episode_page = self.episode_page.saturating_add_signed(delta as isize * 5);
                } else {
                    self.page(delta);
                }
            }
            Action::Episode(i) => self.start(i, window),
            Action::Next => {
                if let Some(i) = self.next() {
                    self.open_next(i, window);
                }
            }
            Action::Primary => {
                if self.items.is_empty() {
                    pick(Action::Open, None, self.events.clone());
                } else {
                    self.start(self.selected, window);
                }
            }
            Action::Forget => {
                if let Some(item) = self.items.get(self.selected) {
                    match self.db.forget(item.id) {
                        Ok(()) => {
                            self.detail = false;
                            self.reload(None, window);
                            self.focus = Action::Primary;
                            self.notify("Removed from library. File kept on disk.", window);
                        }
                        Err(e) => self.notify(e.to_string(), window),
                    }
                }
            }
            Action::Back => self.back(window),
            Action::Pause => {
                if self.sample {
                    self.start(self.selected, window);
                    return;
                }
                if self.status.state == "ended" {
                    if let Some(next) = self.next() {
                        self.open_next(next, window);
                    }
                } else {
                    self.send(Command::Pause(self.status.state != "paused"));
                }
            }
            Action::Seek => {
                if let Some(ms) = self.seek_preview.take() {
                    self.seek(ms);
                }
            }
            Action::MiniPlayer => self.toggle_mini(window),
            Action::Skip(direction) => self.seek_by(direction * self.prefs.skip()),
            Action::Level => self.drag_level(),
            Action::SetSpeed(index) => {
                self.speed = 0.25 + index.min(11) as f64 * 0.25;
                self.send(Command::Rate(self.speed));
                self.back(window);
            }
            Action::Volume => {
                if self.status.volume > 0 {
                    self.volume(-200);
                } else {
                    self.volume(self.last_volume);
                }
            }
            Action::Menu(which) => {
                if which == Menu::Video && !self.multiple_video_tracks() {
                    return;
                }
                self.menu = if self.menu == Some(which) {
                    None
                } else {
                    Some(which)
                };
                self.track_page = 0;
                if self.menu.is_some() {
                    let tracks = match which {
                        Menu::Video => &self.status.video,
                        Menu::Audio => &self.status.audio,
                        Menu::Subtitles => &self.status.subtitles,
                        Menu::Queue => {
                            let list = self.queue_items();
                            let index = list.iter().position(|&i| i == self.selected).unwrap_or(0);
                            self.track_page = index / 5 * 5;
                            self.focus = list
                                .get(index)
                                .copied()
                                .map(Action::Episode)
                                .unwrap_or(Action::Back);
                            return;
                        }
                        Menu::Rates => {
                            self.focus =
                                Action::SetSpeed(((self.speed - 0.25) * 4.).round() as usize);
                            return;
                        }
                        Menu::Info => {
                            self.focus = Action::Back;
                            return;
                        }
                    };
                    if let Some((idx, track)) = tracks.iter().enumerate().find(|(_, t)| t.selected)
                    {
                        self.track_page = idx / 5 * 5;
                        self.focus = Action::Track(track.id);
                    } else {
                        self.focus = if which == Menu::Subtitles {
                            Action::AddSubtitle
                        } else {
                            Action::Back
                        };
                    }
                }
            }
            Action::Track(id) => {
                let command = match self.menu {
                    Some(Menu::Video)
                        if self.multiple_video_tracks()
                            && id > 0
                            && self.status.video.iter().any(|v| v.id == id) =>
                    {
                        Command::VideoTrack {
                            item: self.items[self.selected].id,
                            track: id,
                        }
                    }
                    Some(Menu::Audio) => Command::Track(true, id),
                    Some(Menu::Subtitles) => Command::Track(false, id),
                    _ => return,
                };
                self.send(command);
                self.back(window);
            }
            Action::Delay(delta) => self.send(Command::Delay(if delta == 0 {
                0
            } else {
                self.status.delay + delta
            })),
            Action::Fullscreen => {
                if self.mini() {
                    self.toggle_mini(window);
                }
                window.set_fullscreen(if window.fullscreen().is_none() {
                    Some(Fullscreen::Borderless(window.current_monitor()))
                } else {
                    None
                });
            }
        }
    }

    fn hit(&self) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.contains(self.pointer.0, self.pointer.1))
            .copied()
    }

    fn highlight(&mut self, card: Option<usize>) {
        if self.poster != card {
            self.poster_change = Some((Instant::now(), self.poster));
            self.poster = card;
        }
    }

    fn focus(&mut self, action: Action) {
        self.highlight(match action {
            Action::Card(i) | Action::Watch(i) => Some(i),
            _ => None,
        });
        if action != self.focus {
            self.focus = action;
            self.transition = Some((Instant::now(), action));
            if let Action::Card(i) = action {
                self.select_card(i);
            }
        }
    }

    pub fn pointer(&mut self, x: f32, y: f32, window: &Window) {
        if self.pointer == (x, y) {
            return;
        }
        self.pointer = (x, y);
        if let Some((sx, sy)) = self.surface_press
            && (x - sx).hypot(y - sy) >= 6.
        {
            self.cancel_hold(window);
        }
        let hit = self.hit();
        if hit.is_none() && self.poster.is_some() {
            self.highlight(None);
            window.request_redraw();
        }
        if let Some(Hit {
            action: Action::Tile(r, col),
            ..
        }) = hit
            && self.browser.position() != Some((r, col))
        {
            if self
                .pending_hover
                .is_none_or(|(_, a, b)| a != r || b != col)
            {
                self.pending_hover = Some((Instant::now(), r, col));
            }
        } else {
            self.pending_hover = None;
            if let Some(hit) = hit {
                self.focus(hit.action);
            }
        }
        if self.active.is_some() {
            self.interact(window);
            self.seek_preview = None;
            if self.level_drag {
                self.drag_level();
                return;
            }
            if let Some(drag) = &mut self.dragging
                && self.status.seekable
            {
                drag.motion(x, y);
                if drag.thumb {
                    self.seek_preview =
                        Some(drag.position(x, self.status.duration).unwrap_or(drag.start));
                }
            }
        } else if hit.is_some() {
            window.request_redraw();
        }
    }

    pub fn cancel_hold(&mut self, window: &Window) {
        self.surface_press = None;
        self.hold = None;
        self.level_drag = false;
        if self.dragging.take().is_some() {
            self.seek_preview = None;
            window.request_redraw();
        }
        if self.boost {
            self.boost = false;
            self.send(Command::Rate(self.speed));
            if !self.resume_hold {
                self.send(Command::Pause(true));
            }
            self.interact(window);
        }
    }

    pub fn click(&mut self, state: ElementState, window: &Window) {
        if state == ElementState::Released {
            let tap = self.surface_press.take().is_some();
            if self.level_drag {
                self.drag_level();
                self.level_drag = false;
                return;
            }
            if let Some((_, click, episode)) = self.hold {
                let short = click && !self.boost;
                self.cancel_hold(window);
                if short {
                    if let Some(i) = episode {
                        if self.hit().is_some_and(|v| v.action == Action::Episode(i)) {
                            self.activate(Action::Episode(i), window);
                        }
                    } else if self.active.is_some() {
                        self.activate(Action::Pause, window);
                    }
                }
                return;
            }
            if tap {
                self.activate(Action::Pause, window);
                return;
            }
            if let Some(drag) = self.dragging.take() {
                self.seek_preview = None;
                if let Some(target) = drag.release(self.pointer, self.status.duration) {
                    self.seek(target);
                }
                self.interact(window);
            }
            return;
        }
        if self.active.is_some() && !self.controls {
            self.interact(window);
            if !self.sample && self.prefs.enabled(Setting::Hold) {
                self.hold = Some((Instant::now(), false, None));
            }
            return;
        }
        if let Some(hit) = self.hit() {
            if hit.action == Action::Level {
                self.level_drag = true;
                self.drag_level();
                self.interact(window);
                return;
            }
            if hit.action == Action::Seek {
                if self.status.seekable && !self.sample {
                    self.dragging = SeekDrag::grab(
                        hit.bounds,
                        self.pointer,
                        self.status.time,
                        self.status.duration,
                    );
                    self.seek_preview = self
                        .dragging
                        .filter(|drag| drag.thumb)
                        .map(|drag| drag.start);
                    self.interact(window);
                }
                return;
            }
            if let Action::Episode(i) = hit.action {
                self.hold = Some((Instant::now(), true, Some(i)));
            } else if hit.action == Action::Pause
                && !self.sample
                && self.prefs.enabled(Setting::Hold)
            {
                self.hold = Some((Instant::now(), true, None));
            } else {
                self.activate(hit.action, window);
            }
        } else if self.menu.is_some() || self.season_open {
            self.back(window);
        } else if self.active.is_some() {
            self.surface_press = Some(self.pointer);
            if !self.sample && self.prefs.enabled(Setting::Hold) {
                self.hold = Some((Instant::now(), true, None));
            }
        }
    }

    fn navigate(&mut self, dx: f32, dy: f32, window: &Window) {
        self.pending_hover = None;
        if self.move_title(dx as i32, dy as i32) {
            window.request_redraw();
            return;
        }
        if self.settings.is_some()
            && dx != 0.
            && let Action::Adjust(key) = self.focus
            && dx > 0.
        {
            self.preference(key, true, window);
            return;
        }
        if self.active.is_some() && self.menu.is_none() && self.focus == Action::Level && dx != 0. {
            self.volume(5 * dx as i32);
            self.interact(window);
            return;
        }
        if self.active.is_some() && self.menu.is_none() && self.focus == Action::Seek && dx != 0. {
            self.seek_by(dx as i64 * self.prefs.skip());
            self.interact(window);
            return;
        }
        let Some(origin) = self
            .hits
            .iter()
            .find(|h| h.action == self.focus)
            .map(Hit::center)
        else {
            if let Some(h) = self.hits.first() {
                self.focus(h.action);
            }
            window.request_redraw();
            return;
        };
        let mut target = None;
        let mut distance = f32::MAX;
        for hit in &self.hits {
            let (x, y) = hit.center();
            let (x, y) = (x - origin.0, y - origin.1);
            let along = x * dx + y * dy;
            let side = (x * dy - y * dx).abs();
            if along > 2. && along + side * 2.8 < distance {
                distance = along + side * 2.8;
                target = Some(hit.action);
            }
        }
        if let Some(action) = target {
            self.focus(action);
        }
        self.interact(window);
    }

    pub fn wheel(&mut self, up: bool, window: &Window) {
        if self.active.is_some() {
            self.volume(if up { 5 } else { -5 });
        } else if let Some(section) = self.settings {
            self.activate(
                Action::Section(if up {
                    section.saturating_sub(1)
                } else {
                    section + 1
                }),
                window,
            );
        } else if !self.detail {
            self.pending_hover = None;
            if self.tab == Tab::Home && !self.items.is_empty() {
                if self.browser.position().is_none() {
                    if !up {
                        self.go_tile(0, self.browser.first(0));
                    }
                } else if let Some((r, c)) = self.browser.position() {
                    self.focus = Action::Tile(r, c);
                    self.move_title(0, if up { -1 } else { 1 });
                }
            } else {
                self.page(if up { -1 } else { 1 });
            }
        } else if !self.season_open {
            let max = self.season_entries().len().saturating_sub(1) / COLUMNS * COLUMNS;
            self.episode_page = self
                .episode_page
                .saturating_add_signed(if up { -5 } else { 5 })
                .min(max);
        }
        self.interact(window);
    }

    pub fn input(&mut self, text: &str, window: &Window) {
        if self.tab == Tab::Search
            && self.settings.is_none()
            && !self.detail
            && self.active.is_none()
            && self.query.len() < 240
        {
            self.query.extend(text.chars().filter(|c| !c.is_control()));
            self.filter();
            self.focus = Action::Tab(Tab::Search);
            window.request_redraw();
        }
    }

    pub fn key(&mut self, event: &KeyEvent, window: &Window) {
        let key = event.logical_key.clone();
        if self.dragging.is_some() {
            if key == Key::Escape {
                self.cancel_hold(window);
            }
            return;
        }
        let playing = self.active.is_some();
        let typing = !playing && !self.detail && self.settings.is_none() && self.tab == Tab::Search;
        if event.state == ElementState::Released {
            if matches!(key, Key::Space | Key::Character(" ") | Key::Enter) && self.hold.is_some() {
                self.click(ElementState::Released, window);
            }
            return;
        }
        if playing
            && !self.sample
            && self.prefs.enabled(Setting::Hold)
            && self.menu.is_none()
            && (matches!(key, Key::Space | Key::Character(" "))
                || (key == Key::Enter && self.focus == Action::Pause))
        {
            if !event.repeat {
                self.hold = Some((Instant::now(), true, None));
                self.interact(window);
            }
            return;
        }
        if event.repeat
            && !matches!(
                key,
                Key::ArrowDown
                    | Key::ArrowUp
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::Backspace
                    | Key::Character(_)
            )
        {
            return;
        }
        if playing {
            self.interact(window);
        }
        match key {
            Key::Escape | Key::BrowserBack => self.back(window),
            Key::Character("o" | "O") if self.ctrl => self.activate(Action::Open, window),
            Key::Character("l" | "L") if self.ctrl => self.activate(Action::Folder, window),
            Key::Character("f" | "F") if self.ctrl && !playing => {
                self.activate(Action::Tab(Tab::Search), window)
            }
            Key::Backspace if typing => {
                self.query.pop();
                self.filter();
                window.request_redraw();
            }
            Key::Character(value) if typing && !self.ctrl => self.input(value, window),
            Key::Space if typing => self.input(" ", window),
            Key::Character(",") if !playing && !typing => self.activate(Action::Settings, window),
            Key::Character("r" | "R") if playing => self.activate(Action::Rate, window),
            Key::F11 => self.activate(Action::Fullscreen, window),
            Key::Character("f" | "F") if playing => self.activate(Action::Fullscreen, window),
            Key::Character("s" | "S") if playing => {
                self.activate(Action::Menu(Menu::Subtitles), window)
            }
            Key::Character("a" | "A") if playing => {
                self.activate(Action::Menu(Menu::Audio), window)
            }
            Key::Character("i" | "I") if playing => self.activate(Action::Menu(Menu::Info), window),
            Key::Character("m" | "M") if playing => self.activate(Action::Volume, window),
            Key::Space | Key::Character(" ") | Key::MediaPlayPause if playing => {
                self.activate(Action::Pause, window)
            }
            Key::ArrowLeft | Key::ArrowRight
                if playing && self.menu.is_none() && self.focus == Action::Pause =>
            {
                self.seek_by(if key == Key::ArrowLeft {
                    -self.prefs.skip()
                } else {
                    self.prefs.skip()
                });
            }
            Key::ArrowLeft => self.navigate(-1., 0., window),
            Key::ArrowRight => self.navigate(1., 0., window),
            Key::ArrowUp => self.navigate(0., -1., window),
            Key::ArrowDown => self.navigate(0., 1., window),
            Key::Tab => {
                if !self.hits.is_empty() {
                    let idx = self
                        .hits
                        .iter()
                        .position(|h| h.action == self.focus)
                        .map_or(0, |i| (i + 1) % self.hits.len());
                    self.focus(self.hits[idx].action);
                    window.request_redraw();
                }
            }
            Key::Enter | Key::Space | Key::Character(" ") => {
                if typing && self.focus == Action::Tab(Tab::Search) && !self.filtered.is_empty() {
                    self.activate(Action::Card(0), window);
                } else if self.hits.iter().any(|h| h.action == self.focus)
                    || (self.focus == Action::Pause && playing)
                {
                    self.activate(self.focus, window);
                }
            }
            _ => {}
        }
    }

    pub fn anim_fraction(&self) -> f32 {
        let Some((time, _, opening)) = self.animation else {
            return f32::from(self.detail);
        };
        let t = (time.elapsed().as_secs_f32() / EXPAND.as_secs_f32()).min(1.);
        if opening {
            1. - (1. - t).powi(3)
        } else {
            (1. - t).powi(3)
        }
    }

    pub fn tick(&mut self, window: &Window, minimized: bool) -> Option<Instant> {
        let now = Instant::now();
        let mut next = None;
        let mut schedule = |deadline: Instant| {
            next = Some(next.map_or(deadline, |old: Instant| old.min(deadline)))
        };
        if let Some(at) = self.sleep_at {
            if now >= at {
                self.sleep_at = None;
                if self.active.is_some() {
                    self.send(Command::Pause(true));
                    self.notify("Sleep timer ended", window);
                }
            } else {
                schedule(at);
            }
        }
        if minimized || self.active.is_some() && !self.sample || self.online.offline {
            self.online.cancel_posters(false);
        }
        let lookup = if self.embedded {
            if (self.active.is_none() || self.sample)
                && !minimized
                && self.prefs.enabled(Setting::Online)
            {
                self.facts_for
                    .and_then(|id| self.items.iter().find(|v| v.id == id))
            } else {
                None
            }
        } else if self.active.is_none()
            && self.settings.is_none()
            && self.prefs.enabled(Setting::Online)
            && (self.detail || self.tab == Tab::Home || self.poster.is_some())
            && !minimized
        {
            self.items.get(self.selected)
        } else {
            None
        };
        self.online.show(
            lookup.filter(|v| !v.audio_only && v.id != open_player_core::party::GUEST_ID),
            &self.events,
        );
        if !minimized && let Some((start, _)) = self.poster_change {
            if start.elapsed() >= Duration::from_millis(350) {
                self.poster_change = None;
            } else {
                schedule(now + Duration::from_millis(12));
            }
            window.request_redraw();
        }
        if let Some((since, r, col)) = self.pending_hover {
            let at = since + Duration::from_millis(230);
            if now < at {
                schedule(at);
            } else {
                self.pending_hover = None;
                if self.browser.position().is_some()
                    && self.active.is_none()
                    && !self.detail
                    && self.settings.is_none()
                    && self
                        .hit()
                        .is_some_and(|hit| hit.action == Action::Tile(r, col))
                {
                    self.go_tile(r, col);
                    window.request_redraw();
                }
            }
        }
        if !minimized && self.browser.live() {
            schedule(now + Duration::from_millis(12));
            window.request_redraw();
        }
        if let Some((since, _, episode)) = self.hold
            && !self.boost
        {
            let at = since + Duration::from_millis(380);
            if now < at {
                schedule(at);
            } else if let Some(index) = episode {
                if self
                    .hit()
                    .is_some_and(|v| v.action == Action::Episode(index))
                {
                    self.open(index, window, true, true);
                } else {
                    self.hold = None;
                }
            } else if self.active.is_some() && self.status.seekable && !self.sample {
                self.resume_hold = self.status.state != "paused";
                self.boost = true;
                self.send(Command::Rate(2.));
                self.send(Command::Pause(false));
                self.interact(window);
            }
        }
        if let Some((_, deadline)) = &self.notice {
            if now >= *deadline {
                self.notice = None;
                window.request_redraw();
            } else {
                schedule(*deadline);
            }
        }
        if !self.embedded
            && self.active.is_some()
            && self.controls
            && matches!(self.status.state, "playing" | "paused")
            && let Some(delay) = self.prefs.hide_delay()
            && self.menu.is_none()
            && self.dragging.is_none()
            && !self.level_drag
            && !self.boost
            && !self.sample
        {
            let deadline = self.last_input + delay;
            if now >= deadline {
                self.controls = false;
                self.seek_preview = None;
                window.set_cursor_visible(false);
                window.request_redraw();
            } else {
                schedule(deadline);
            }
        }
        // Only a settled pointer can schedule a single thumbnail. Do not
        // initialize a second decoder for UHD material or network shares.
        if !minimized
            && !self.prefs.enabled(Setting::Low)
            && !self.sample
            && !self.preview_busy
            && self.status.width > 0
            && self.status.width <= 1920
            && self.status.height <= 1080
            && let (Some(id), Some(ms)) = (self.active, self.seek_preview)
            && !self
                .preview
                .as_ref()
                .is_some_and(|(at, _)| (ms - *at).abs() < 750)
            && !self.items[self.selected].location.starts_with(r"\\")
        {
            let deadline = self.last_input + Duration::from_millis(215);
            if now < deadline {
                schedule(deadline);
            } else {
                self.preview_busy = true;
                let path = PathBuf::from(&self.items[self.selected].location);
                let events = self.events.clone();
                thread::spawn(move || {
                    let frame = thumbnail::keyframe(&path, ms);
                    let _ = events.send_event(Event::Preview(id, ms, frame));
                });
            }
        }
        if self
            .animation
            .is_some_and(|(start, _, _)| start.elapsed() >= EXPAND)
        {
            self.animation = None;
            window.request_redraw();
        }
        if self
            .transition
            .is_some_and(|(start, _)| start.elapsed() >= Duration::from_millis(160))
        {
            self.transition = None;
            window.request_redraw();
        }
        if !minimized && (self.animation.is_some() || self.transition.is_some()) {
            schedule(now + Duration::from_millis(8));
            window.request_redraw();
        }
        next
    }
}
