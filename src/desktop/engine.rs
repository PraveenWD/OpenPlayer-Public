use super::{
    Event,
    media::{FramePolicy, Playback, Player},
};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;

// OPEN PLAYER keeps shared streams out of the library. Their common guest ID
// cannot by itself distinguish a late failure or EOF from a previous opening.
#[derive(Clone, Copy)]
pub(super) struct PlaybackId {
    pub id: i64,
    generation: Option<u64>,
}
impl PlaybackId {
    fn new(id: i64, file: &Path) -> Self {
        Self {
            id,
            generation: super::stream::generation(file),
        }
    }
    pub fn matches(self, active: Option<i64>, sample: bool) -> bool {
        active == Some(self.id.abs())
            && sample == (self.id < 0)
            && self.generation.is_none_or(super::stream::is_current)
    }
}

pub enum Command {
    Prepare(Box<super::media::Options>),
    Play {
        id: i64,
        file: PathBuf,
        start: i64,
        captions: Vec<PathBuf>,
        choices: open_player_core::tracks::Choices,
        options: Box<super::media::Options>,
        rate: f64,
        fit: usize,
        preview: bool,
    },
    Pause(bool),
    Rate(f64),
    Cue(i64, u32),
    Fit(usize),
    AudioDelay(i64),
    Downmix,
    Frame,
    Snapshot(i64, PathBuf),
    Seek(i64),
    SeekBy {
        id: i64,
        delta: i64,
    },
    RepeatRange(i64, Option<[i64; 2]>),
    Volume(i32),
    CastMute(i64, bool),
    Light(i64, u8, u8),
    PreviewSound(bool),
    Track(bool, i32),
    VideoTrack {
        item: i64,
        track: i32,
    },
    Subtitle(Vec<PathBuf>),
    Delay(i64),
    Stop {
        keep_output: bool,
    },
    Quit,
}

pub fn spawn(surface: isize, events: EventLoopProxy<Event>) -> Sender<Command> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        // Overlap integrity checking and first-install unpacking with WebView
        // startup. No decoder, media file or second audio session is opened.
        #[cfg(open_player_bundled)]
        let _ = super::runtime::playback();
        run(surface, &events, receive);
        // Keep pumping Win32 messages until the decoder has destroyed all child windows.
        let _ = events.send_event(Event::Shutdown);
    });
    send
}

/// Load only siblings of this video. Call on an inspection or discovery
/// worker since enumerating even a local directory can block on disk I/O.
pub(super) fn sidecars(file: &Path, given: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut result = given;
    if super::stream::generation(file).is_some() {
        return result;
    }
    let Some(stem) = file.file_stem().and_then(|v| v.to_str()) else {
        return result;
    };
    let Some(parent) = file.parent() else {
        return result;
    };
    if file.to_string_lossy().starts_with(r"\\") {
        return result;
    }
    let Ok(entries) = std::fs::read_dir(parent) else {
        return result;
    };
    let stem = stem.to_lowercase();
    let mut more = Vec::new();
    for item in entries.flatten().take(4096) {
        let path = item.path();
        if !super::is_caption(&path) || result.contains(&path) {
            continue;
        }
        let name = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if (name == stem
            || name
                .strip_prefix(&stem)
                .is_some_and(|tail| tail.starts_with('.')))
            && item.file_type().is_ok_and(|t| t.is_file())
        {
            more.push(path);
        }
    }
    more.sort_by_key(|p| (p.file_stem() != file.file_stem(), p.clone()));
    result.extend(more.into_iter().take(32));
    result
}

struct SidecarRequest {
    file: PathBuf,
    attached: Vec<PathBuf>,
    reply: mpsc::SyncSender<Vec<PathBuf>>,
}

// A busy drive can delay one scan. Keep only the newest waiting request,
// and never hold the slot lock during disk access. Each play owns a fresh
// reply channel, even if the user reopens the same file.
struct SidecarWorker {
    waiting: Arc<Mutex<Option<SidecarRequest>>>,
    wake: mpsc::SyncSender<()>,
}

impl SidecarWorker {
    fn new(scan: impl Fn(&Path, Vec<PathBuf>) -> Vec<PathBuf> + Send + 'static) -> Self {
        let waiting = Arc::new(Mutex::new(None::<SidecarRequest>));
        let jobs = waiting.clone();
        let (wake, work) = mpsc::sync_channel(1);
        thread::spawn(move || {
            while work.recv().is_ok() {
                let request = jobs.lock().unwrap().take();
                if let Some(job) = request {
                    let _ = job.reply.send(scan(&job.file, job.attached));
                }
            }
        });
        Self { waiting, wake }
    }

    fn submit(&self, file: PathBuf, attached: Vec<PathBuf>) -> Receiver<Vec<PathBuf>> {
        let (reply, result) = mpsc::sync_channel(1);
        *self.waiting.lock().unwrap() = Some(SidecarRequest {
            file,
            attached,
            reply,
        });
        // A full channel already has a wake-up for the latest request.
        let _ = self.wake.try_send(());
        result
    }

    fn cancel_waiting(&self) {
        self.waiting.lock().unwrap().take();
    }
}

struct Discovery {
    result: Receiver<Vec<PathBuf>>,
    preferred: Option<String>,
    select: bool,
}

// A saved track outranks language preference. Stable sorting keeps explicitly
// attached captions ahead of sibling matches within the same language.
fn order_captions(files: &mut [PathBuf], lang: &str, preferred: Option<&str>) -> bool {
    let matches_language = |path: &Path| {
        let subtitle = open_player_core::Subtitle {
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            location: String::new(),
        };
        subtitle
            .language()
            .is_some_and(|v| lang.split(',').any(|l| l == v))
    };
    if !lang.is_empty() {
        files.sort_by_cached_key(|path| !matches_language(path));
    }
    if let Some(path) = preferred {
        if let Some(n) = files.iter().position(|f| f == Path::new(path)) {
            files.swap(0, n);
            return true;
        }
        return false;
    }
    files
        .first()
        .is_some_and(|f| lang.is_empty() || matches_language(f))
}

// Decoders may report generic titles for some external tracks, especially WebVTT.
// Submit one file at a time and associate only newly observed stream IDs.
#[derive(Default)]
struct ExternalTracks {
    discovery: Option<Discovery>,
    queued: VecDeque<(PathBuf, bool)>,
    loaded: HashSet<PathBuf>,
    pending: Option<(HashSet<i32>, Instant, String)>,
    labels: HashMap<i32, String>,
}

impl ExternalTracks {
    fn discover(
        &mut self,
        worker: &SidecarWorker,
        file: PathBuf,
        mut files: Vec<PathBuf>,
        choices: open_player_core::tracks::Choices,
        lang: &str,
    ) {
        let select = choices.subtitles == 0 || choices.subtitles < -1;
        let known = order_captions(&mut files, lang, choices.external.as_deref());
        // Submit explicit tracks immediately when their selection is known.
        // A saved sibling or a preferred language may still be on the drive.
        if known || !select {
            self.add(files.clone(), select);
        }
        self.discovery = Some(Discovery {
            result: worker.submit(file, files),
            preferred: choices.external,
            select: select && !known,
        });
    }

    fn collect(&mut self, lang: &str) {
        let Some(scan) = self.discovery.take() else {
            return;
        };
        match scan.result.try_recv() {
            Ok(mut files) => {
                order_captions(&mut files, lang, scan.preferred.as_deref());
                self.add(files, scan.select);
            }
            Err(mpsc::TryRecvError::Empty) => self.discovery = Some(scan),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
    }

    fn user_selected(&mut self) {
        if let Some(scan) = &mut self.discovery {
            scan.select = false;
        }
        for (_, select) in &mut self.queued {
            *select = false;
        }
    }

    fn enqueue(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }
        self.user_selected();
        // A user can attach a file while that same sibling is still queued.
        // Promote the explicit request without submitting a duplicate.
        let waiting = std::mem::take(&mut self.queued);
        for (file, _) in &waiting {
            self.loaded.remove(file);
        }
        self.add(files, true);
        self.add(waiting.into_iter().map(|(file, _)| file), false);
    }
    fn add(&mut self, files: impl IntoIterator<Item = PathBuf>, mut first: bool) {
        for file in files {
            if self.loaded.insert(file.clone()) {
                self.queued.push_back((file, first));
                first = false;
            }
        }
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || !self.queued.is_empty()
    }

    fn update(&mut self, player: &mut Player, status: &mut Playback, report: &impl Fn(String)) {
        self.collect(&player.options.subtitle_language);
        if let Some((previous, started, label)) = self.pending.take() {
            if let Some(track) = status
                .subtitles
                .iter()
                .find(|t| t.id >= 0 && !previous.contains(&t.id))
            {
                self.labels.insert(track.id, label);
            } else if started.elapsed() < Duration::from_secs(3) {
                self.pending = Some((previous, started, label));
            } else {
                report(format!("Could not read {label}"));
            }
        }
        for track in &mut status.subtitles {
            if let Some(name) = self.labels.get(&track.id) {
                track.name.clone_from(name);
            }
        }
        if matches!(status.state, "playing" | "paused")
            && self.pending.is_none()
            && let Some((file, select)) = self.queued.pop_front()
        {
            match player.subtitle(&file, select) {
                Ok(()) => {
                    let sub = open_player_core::Subtitle {
                        name: file
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        location: file.to_string_lossy().into_owned(),
                    };
                    let ids = status.subtitles.iter().map(|t| t.id).collect();
                    let name = open_player_core::tracks::Descriptor {
                        language: sub.language().unwrap_or_default().into(),
                        title: sub.name,
                        ..Default::default()
                    }
                    .label(false, self.loaded.len())
                    .name;
                    self.pending = Some((ids, Instant::now(), format!("{name} · File")));
                }
                Err(e) => report(e),
            }
        }
    }
}

fn run(surface: isize, events: &EventLoopProxy<Event>, receive: Receiver<Command>) {
    let mut player: Option<Player> = None;
    let mut active: Option<PlaybackId> = None;
    let mut drain_until = None;
    let mut prepared_until: Option<Instant> = None;
    let mut started = Instant::now();
    let mut interval = Duration::from_millis(250);
    let mut paused = false;
    let mut volume = 100;
    let mut missing_audio_since: Option<Instant> = None;
    let mut warned_audio = false;
    let mut captions = ExternalTracks::default();
    let mut sidecar_worker: Option<SidecarWorker> = None;
    let report = |msg: String| {
        let _ = events.send_event(Event::Error(msg));
    };
    loop {
        let command = if let Some(until) = prepared_until {
            match receive.recv_timeout(until.saturating_duration_since(Instant::now())) {
                Err(RecvTimeoutError::Timeout) => {
                    player = None;
                    prepared_until = None;
                    continue;
                }
                message => message,
            }
        } else if active.is_none() || paused {
            receive.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            // Sample pose and the A/V clock without increasing the rate of
            // metadata reads, database writes or interface updates.
            let deadline = Instant::now() + interval;
            loop {
                let remaining = deadline.saturating_duration_since(Instant::now());
                let Some((engine, period)) = player
                    .as_mut()
                    .and_then(|p| p.service_interval().map(|period| (p, period)))
                else {
                    break receive.recv_timeout(remaining);
                };
                let received = receive.recv_timeout(remaining.min(period));
                engine.service();
                if !matches!(received, Err(RecvTimeoutError::Timeout)) || Instant::now() >= deadline
                {
                    break received;
                }
            }
        };
        let tick = matches!(command, Err(RecvTimeoutError::Timeout));
        if matches!(command, Ok(Command::Play { .. } | Command::Stop { .. })) {
            captions = ExternalTracks::default();
            if let Some(worker) = &sidecar_worker {
                worker.cancel_waiting();
            }
        }
        match command {
            Err(RecvTimeoutError::Disconnected) | Ok(Command::Quit) => break,
            Ok(Command::Prepare(options)) => {
                // A short, bounded warm-up. No file, decoder or audio device
                // is opened here. Idle browsing must release the graphics context.
                if active.is_none()
                    && player.is_none()
                    && !options.low_memory
                    && let Ok(engine) = Player::new(surface, *options)
                {
                    engine.warm_output();
                    player = Some(engine);
                    prepared_until = Some(Instant::now() + Duration::from_secs(12));
                }
                continue;
            }
            Ok(Command::Stop { keep_output }) => {
                // A mouse down stops the sample before the Play click. Stop
                // its audio and release the file now, but briefly retain the
                // empty output for the click, keyboard or a track choice.
                prepared_until = None;
                if let Some(engine) = &mut player {
                    if keep_output && !engine.options.low_memory {
                        engine.warm_output();
                        prepared_until = Some(Instant::now() + Duration::from_secs(4));
                    }
                    engine.stop();
                }
                if prepared_until.is_none() {
                    player = None;
                }
                drain_until = None;
                active = None;
                continue;
            }
            Ok(Command::Play {
                id,
                file,
                start,
                captions: files,
                choices,
                options,
                rate,
                fit,
                preview,
            }) => {
                if prepared_until.take().is_none()
                    && let Some(engine) = &mut player
                {
                    engine.stop();
                }
                active = None;
                drain_until = None;
                let origin = PlaybackId::new(id, &file);
                let options = *options;
                let result = (|| {
                    if player.as_ref().is_none_or(|p| p.options != options) {
                        player.take();
                        player = Some(Player::new(surface, options)?);
                    }
                    let engine = player.as_mut().unwrap();
                    engine.open(&file, start, preview, &choices)?;
                    if !preview && (!engine.options.boost_sound || engine.options.passthrough) {
                        volume = volume.min(100);
                    }
                    engine.volume(if preview { volume.min(100) } else { volume });
                    engine.rate(rate);
                    engine.fit(fit);
                    Ok::<_, String>(())
                })();
                if let Err(message) = result {
                    let _ = events.send_event(Event::Failure(origin, message));
                    continue;
                }
                active = Some(origin);
                missing_audio_since = None;
                warned_audio = false;
                paused = false;
                started = Instant::now();
                if !preview && id != open_player_core::party::GUEST_ID {
                    let lang = &player.as_ref().unwrap().options.subtitle_language;
                    let worker = sidecar_worker.get_or_insert_with(|| SidecarWorker::new(sidecars));
                    captions.discover(worker, file, files, choices, lang);
                }
            }
            Ok(other) => {
                let Some(engine) = &mut player else { continue };
                let active = active.map(|source| source.id);
                match other {
                    Command::Pause(value) => engine.pause(value),
                    Command::Rate(value) => engine.rate(value),
                    Command::Cue(id, request) => {
                        if active == Some(id) {
                            let _ = events.send_event(Event::Cue(id, request, engine.cue()));
                        }
                        continue;
                    }
                    Command::Fit(value) => engine.fit(value),
                    Command::AudioDelay(value) => engine.audio_delay(value),
                    Command::Downmix => engine.downmix(),
                    Command::Frame => engine.step_frame(),
                    Command::Snapshot(id, dest) => {
                        if active == Some(id) {
                            match engine.snapshot(&dest) {
                                Ok(()) => {
                                    let _ = events.send_event(Event::SnapshotSaved(id));
                                }
                                Err(msg) => report(msg),
                            }
                        }
                    }
                    Command::PreviewSound(enabled) => {
                        if active.is_some_and(|id| id < 0) {
                            engine.options.mute_preview = !enabled;
                            engine.set_muted(!enabled);
                        }
                    }
                    Command::CastMute(id, muted) => {
                        if id > 0 && active == Some(id) {
                            engine.options.mute_cast = muted;
                            engine.set_muted(muted);
                        }
                    }
                    Command::Light(id, level, flags) => {
                        if active == Some(id) && !engine.set_light(level, flags) {
                            report("Brightness unavailable on this video output.".into());
                        }
                    }
                    Command::Volume(value) => {
                        volume = value;
                        engine.volume(value);
                    }
                    Command::Seek(value) => {
                        drain_until = None;
                        engine.seek(value);
                    }
                    Command::SeekBy { id, delta } => {
                        if id <= 0 || active != Some(id) {
                            continue;
                        }
                        drain_until = None;
                        engine.seek_by(delta);
                    }
                    Command::RepeatRange(id, range) => {
                        // A command from a previous title can arrive after Play.
                        // Always allow an internal clear when hosting begins.
                        if active != Some(id)
                            || id <= 0
                            || id == open_player_core::party::GUEST_ID
                            || range.is_some()
                                && open_player_core::party::with_room(|room| !room.is_server())
                                    .unwrap_or(false)
                        {
                            continue;
                        }
                        if let Err(message) = engine.set_repeat_range(range) {
                            report(message);
                        } else {
                            drain_until = None;
                        }
                    }
                    Command::Track(audio, track) => {
                        if !engine.select(audio, track) {
                            report("Could not switch track.".into());
                        } else if !audio {
                            captions.user_selected();
                        }
                    }
                    Command::VideoTrack { item, track } => {
                        // Preview jobs use negative IDs. A queued choice must
                        // never affect the next file, even if track IDs agree.
                        if item <= 0 || active != Some(item) {
                            continue;
                        }
                        if !engine.select_video(track) {
                            report("Could not switch video track.".into());
                        }
                    }
                    Command::Delay(ms) => engine.delay(ms),
                    Command::Subtitle(paths) => captions.enqueue(paths),
                    _ => unreachable!(),
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let (Some(origin), Some(engine)) = (active, player.as_mut()) else {
            continue;
        };
        let id = origin.id;
        let mut status: Playback = engine.status();
        if id > 0
            && id != open_player_core::party::GUEST_ID
            && let Some(key) = origin.generation
            && super::stream::is_current(key)
            && let Some(image) = engine.stream_poster(key, &status)
        {
            let ui = events.clone();
            let _ = std::thread::Builder::new()
                .name("stream-art".into())
                .spawn(move || {
                    if let Some(encoded) = super::interface::to_png(image) {
                        let _ = ui.send_event(Event::StreamArt(
                            origin,
                            data_encoding::BASE64.encode(&encoded),
                        ));
                    }
                });
        }
        let opening = matches!(status.state, "loading" | "stopped");
        let awaiting_audio = id > 0
            && status.state == "playing"
            && status.audio.iter().any(|t| t.selected)
            && (status.audio_output.is_empty() || status.audio_driver.is_empty())
            && !status.muted
            && status.volume > 0
            && !engine.seeking();
        if awaiting_audio {
            let since = missing_audio_since.get_or_insert_with(Instant::now);
            if !warned_audio && since.elapsed() > Duration::from_secs(3) {
                if engine.options.passthrough {
                    engine.downmix();
                    missing_audio_since = None;
                    report("HDMI audio unavailable. Switched to stereo.".into());
                } else {
                    // A silent scene, a muted track and an unavailable audio
                    // device are different. Never switch a selected dub here.
                    warned_audio = true;
                    report("No audio output. Open Audio and try stereo output.".into());
                }
            }
        } else {
            missing_audio_since = None;
        }
        captions.update(engine, &mut status, &report);
        // Allow the bounded stream read to report its own timeout. A local
        // drive error is misleading when the selected source is a torrent.
        let deadline = if origin.generation.is_some() {
            Duration::from_secs(55)
        } else {
            Duration::from_secs(25)
        };
        let expired = opening
            && started.elapsed() > deadline
            && (started.elapsed() > Duration::from_secs(95)
                || !origin
                    .generation
                    .and_then(open_player_core::torrent::reader)
                    .is_some_and(|r| r.receiving()));
        if status.state == "error" || expired {
            active = None;
            let message = match origin.generation {
                Some(key) => open_player_core::torrent::reader(key)
                    .map_or("Shared video unavailable. Check the connection.", |r| {
                        r.failure_message()
                    }),
                None => {
                    "Couldn’t play this file. Check that the drive is available and the video format is supported."
                }
            };
            let _ = events.send_event(Event::Failure(origin, message.into()));
            continue;
        }
        // A pause or seek is asynchronous. One more check avoids sleeping on
        // the old paused state just after a resume command.
        paused = status.state == "paused"
            && tick
            && !captions.busy()
            && captions.discovery.is_none()
            && !engine.seeking();
        interval = if opening && started.elapsed() < Duration::from_millis(800) {
            // Wake for the first rendered frame without imposing a 160 ms poll
            // on every launch. Back off again for slow or disconnected drives.
            Duration::from_millis(12)
        } else if captions.busy() {
            Duration::from_millis(80)
        } else if opening || status.state == "paused" {
            Duration::from_millis(160)
        } else {
            Duration::from_millis(500)
        };
        if status.state == "ended" {
            // EOF can precede the final asynchronous swap. Leave the video
            // output alive for a short drain before auto-next tears it down.
            // The command channel stays responsive to seek, stop and quit.
            if engine.options.frame_policy == FramePolicy::Keep && !engine.seeking() {
                let now = Instant::now();
                let until = drain_until.get_or_insert(now + Duration::from_millis(80));
                if *until > now {
                    interval = *until - now;
                    continue;
                }
            }
            active = None;
        } else {
            drain_until = None;
        }
        if events.send_event(Event::Status(origin, status)).is_err() {
            break;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use open_player_core::tracks::Choices;

    const TEST_TIMEOUT: Duration = Duration::from_secs(3);

    #[test]
    fn blocked_sidecar_scan_allows_replay_and_keeps_only_the_latest_request() {
        let (entered, started) = mpsc::channel();
        let (release, blocked) = mpsc::channel();
        let worker = SidecarWorker::new(move |_, files| {
            entered.send(thread::current().id()).unwrap();
            if files.is_empty() {
                blocked.recv_timeout(TEST_TIMEOUT).unwrap();
            }
            files
        });
        let movie = PathBuf::from("Coast.mkv");
        let first = worker.submit(movie.clone(), vec![]);
        let scanner = started.recv_timeout(TEST_TIMEOUT).unwrap();
        assert_ne!(scanner, thread::current().id());
        let superseded = worker.submit("Other.mkv".into(), vec![]);
        let newest = worker.submit(movie, vec!["New.srt".into()]);
        assert_eq!(superseded.try_recv(), Err(mpsc::TryRecvError::Disconnected));
        assert_eq!(first.try_recv(), Err(mpsc::TryRecvError::Empty));
        drop(first);
        release.send(()).unwrap();
        assert_eq!(started.recv_timeout(TEST_TIMEOUT).unwrap(), scanner);
        assert_eq!(
            newest.recv_timeout(TEST_TIMEOUT).unwrap(),
            vec![PathBuf::from("New.srt")]
        );
    }

    fn finish_scan(tracks: &mut ExternalTracks, lang: &str) {
        let deadline = Instant::now() + TEST_TIMEOUT;
        while tracks.discovery.is_some() {
            assert!(Instant::now() < deadline, "caption discovery stalled");
            tracks.collect(lang);
            thread::yield_now();
        }
    }

    #[test]
    fn attached_captions_are_ready_before_discovery_and_loaded_only_once() {
        let worker = SidecarWorker::new(|_, mut files| {
            files.push("Coast.ta.vtt".into());
            files
        });
        let explicit = PathBuf::from("Attached.ta.srt");
        let mut tracks = ExternalTracks::default();
        tracks.discover(
            &worker,
            "Coast.mkv".into(),
            vec![explicit.clone()],
            Choices::default(),
            "ta,tam",
        );
        assert_eq!(tracks.queued.pop_front(), Some((explicit, true)));
        finish_scan(&mut tracks, "ta,tam");
        assert_eq!(
            tracks.queued.pop_front(),
            Some(("Coast.ta.vtt".into(), false))
        );
        assert!(tracks.queued.is_empty());
    }

    #[test]
    fn discovery_respects_saved_tracks_language_and_manual_overrides() {
        let worker = SidecarWorker::new(|_, mut files| {
            files.extend([PathBuf::from("Coast.ta.vtt"), PathBuf::from("Coast.fr.srt")]);
            files
        });
        for (subtitles, saved, expected) in [
            (0, None, Some("Coast.ta.vtt")),
            (-2, Some("Coast.fr.srt"), Some("Coast.fr.srt")),
            (-2, Some("Attached.en.srt"), Some("Attached.en.srt")),
            (-1, None, None),
            (1, None, None),
        ] {
            let mut tracks = ExternalTracks::default();
            tracks.discover(
                &worker,
                "Coast.mkv".into(),
                vec!["Attached.en.srt".into()],
                Choices {
                    subtitles,
                    external: saved.map(String::from),
                    ..Default::default()
                },
                "ta,tam",
            );
            finish_scan(&mut tracks, "ta,tam");
            let selected: Vec<_> = tracks
                .queued
                .iter()
                .filter(|(_, select)| *select)
                .map(|(file, _)| file.as_path())
                .collect();
            assert_eq!(selected, expected.map(Path::new).as_slice());
            assert_eq!(tracks.queued.len(), 3);
        }

        let mut tracks = ExternalTracks::default();
        tracks.discover(
            &worker,
            "Coast.mkv".into(),
            vec![],
            Choices::default(),
            "ta",
        );
        tracks.user_selected();
        finish_scan(&mut tracks, "ta");
        assert!(tracks.queued.iter().all(|(_, selected)| !selected));
        tracks.enqueue(vec!["Coast.fr.srt".into()]);
        assert_eq!(tracks.queued.len(), 2);
        assert_eq!(
            tracks.queued.pop_front(),
            Some(("Coast.fr.srt".into(), true))
        );
    }

    #[test]
    fn sidecar_matching_preserves_explicit_order_and_ignores_other_episodes() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Coast.S01E02.mp4");
        let explicit = dir.path().join("Director commentary.en.srt");
        let matching = [
            "Coast.S01E02.srt",
            "Coast.S01E02.ta.vtt",
            "Coast.S01E02.zh-Hant.ass",
        ];
        for name in
            matching
                .into_iter()
                .chain(["Coast.S01E020.srt", "Coast.S01E01.ta.vtt", "Cover.jpg"])
        {
            std::fs::write(dir.path().join(name), []).unwrap();
        }
        let all = sidecars(&source, vec![explicit.clone()]);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0], explicit);
        assert_eq!(all[1], dir.path().join(matching[0]));
        assert!(matching.iter().all(|f| all.contains(&dir.path().join(f))));
    }
}
