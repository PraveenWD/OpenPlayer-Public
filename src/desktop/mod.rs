mod browse;
mod covers;
mod engine;
mod headphones;
mod interface;
mod local_server;
mod media;
mod online;
mod picture;
mod probe;
mod render;
mod runtime;
mod settings;
mod stream;
#[cfg(test)]
mod tests;
mod torrent_picker;
mod theme {
    // Shared palette includes reserved colors for optional metadata.
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/theme.rs"));
}
mod thumbnail;
mod ui;
mod view;

use engine::Command;
use open_player_core::{
    AUDIO_EXTENSIONS, Catalog, EXTENSIONS, Source, is_audio, is_video, local_list,
};
use render::Canvas;
use std::{
    env,
    error::Error,
    path::{Path, PathBuf},
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{ElementState, Event as TaoEvent, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, Theme, Window, WindowBuilder},
};
use ui::{Action, App};
use walkdir::WalkDir;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Selection {
    Picked,
    Folder,
    Launch,
}

enum Event {
    Interface(String),
    Nearby(serde_json::Value),
    Torrent(u64, torrent_picker::Picked),
    Server(u64, Box<local_server::Reply>),
    Streams(Box<probe::Found>),
    Room(u64, i64, Result<Box<open_player_core::party::Room>, String>),
    Files(Vec<PathBuf>, Selection),
    Scan(bool),
    LibraryChecked(open_player_core::local_list::refresh::Report),
    Imported(Option<i64>, usize, usize),
    Listed(Option<i64>, usize, String),
    Captions(i64, Vec<PathBuf>),
    SnapshotPath(i64, PathBuf),
    SnapshotSaved(i64),
    Thumbnail(i64, Option<render::Pixels>),
    Preview(i64, i64, Option<render::Pixels>),
    Status(engine::PlaybackId, media::Playback),
    StreamArt(engine::PlaybackId, String),
    ReviewStream(i64),
    Cue(i64, u32, Option<(i64, u32)>),
    PosterMatch(online::PosterResult),
    Facts(u64, Option<open_player_core::facts::Details>, bool),
    Failure(engine::PlaybackId, String),
    Error(String),
    Shutdown,
}

fn data_directory() -> Result<PathBuf, Box<dyn Error>> {
    let path = env::var_os("LOCALAPPDATA").ok_or("Local app data folder unavailable")?;
    let dir = PathBuf::from(path).join("OpenPlayer");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A disabled child receives video, while all input belongs to the host.
fn video_surface(window: &Window) -> Result<isize, std::io::Error> {
    let size = window.inner_size();
    const BLACK_RECTANGLE: u32 = 4;
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            windows_sys::w!("STATIC"),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE | WS_DISABLED | BLACK_RECTANGLE,
            0,
            0,
            size.width as i32,
            size.height as i32,
            window.hwnd() as _,
            null_mut(),
            null_mut(),
            null_mut(),
        )
    };
    if hwnd.is_null() {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(hwnd as isize)
    }
}

fn collect(paths: Vec<PathBuf>) -> (Vec<Source>, usize) {
    collect_media(paths, false)
}

fn collect_media(paths: Vec<PathBuf>, explicit_files: bool) -> (Vec<Source>, usize) {
    let mut result = Vec::new();
    let mut skipped = 0;
    for root in paths {
        for entry in WalkDir::new(root).follow_links(false).sort_by_file_name() {
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            // A folder scan never opts the user into importing their music.
            if entry.file_type().is_file()
                && (is_video(entry.path())
                    || explicit_files && entry.depth() == 0 && is_audio(entry.path()))
            {
                let path = entry.into_path();
                let Ok(path) = std::path::absolute(path) else {
                    skipped += 1;
                    continue;
                };
                result.push(Source {
                    name: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    location: path.to_string_lossy().into_owned(),
                });
            }
        }
    }
    (result, skipped)
}

fn import_selection(db: &mut Catalog, paths: Vec<PathBuf>, selection: Selection) -> Event {
    // Never expand a playlist from a recursive scan, a command-line argument
    // or another playlist. Keep the list document out of the media engine.
    let (lists, media): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .partition(|path| selection != Selection::Folder && local_list::accepts(path));
    let play = match selection {
        Selection::Picked => true,
        Selection::Folder => false,
        Selection::Launch => lists.is_empty() && media.len() == 1 && !media[0].is_dir(),
    };
    let (sources, mut skipped) = collect_media(media, selection != Selection::Folder);
    let Ok(ids) = db.import(&sources) else {
        return Event::Error("Could not update your library.".into());
    };
    let first = if play { ids.first().copied() } else { None };
    if selection != Selection::Picked || lists.is_empty() {
        return Event::Imported(first, ids.len(), skipped + lists.len());
    }
    let mut saved = 0;
    let mut items = 0;
    const MAX_SELECTED_LISTS: usize = 16;
    skipped += lists.len().saturating_sub(MAX_SELECTED_LISTS);
    for path in lists.iter().take(MAX_SELECTED_LISTS) {
        match local_list::import(db, path) {
            Ok(report) => {
                saved += 1;
                items += report.items;
                skipped += report.skipped;
            }
            Err(_) => skipped += 1,
        }
    }
    let mut message = match saved {
        0 => "Couldn’t import the playlist. Choose a local list with relative media paths.".into(),
        1 => format!(
            "Playlist ready · {items} item{}",
            if items == 1 { "" } else { "s" }
        ),
        n => format!("{n} playlists ready · {items} items"),
    };
    if skipped > 0 && saved > 0 {
        message.push_str(&format!(" · {skipped} skipped"));
    }
    if ids.is_empty() && saved == 0 {
        Event::Error(message)
    } else {
        Event::Listed(first, ids.len() + items, message)
    }
}

fn import(
    paths: Vec<PathBuf>,
    selection: Selection,
    database: PathBuf,
    proxy: EventLoopProxy<Event>,
) {
    thread::spawn(move || {
        let event = match Catalog::open(&database) {
            Ok(mut db) => import_selection(&mut db, paths, selection),
            Err(_) => Event::Error("Could not open your library.".into()),
        };
        let _ = proxy.send_event(event);
    });
}

fn scan(filter: bool, database: PathBuf, proxy: EventLoopProxy<Event>) {
    thread::spawn(move || {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{
            FOLDERID_Videos, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
        };
        // The user-selected Windows Videos library only. Never traverse the entire profile.
        let folder = unsafe {
            SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DONT_VERIFY, None)
                .ok()
                .and_then(|p| {
                    let path = p.to_string().ok().map(PathBuf::from);
                    CoTaskMemFree(Some(p.as_ptr().cast()));
                    path
                })
        };
        let Some(folder) = folder.filter(|p| p.is_dir() && !p.to_string_lossy().starts_with(r"\\"))
        else {
            let _ = proxy.send_event(Event::Error(
                "Videos is unavailable. Choose a local folder instead.".into(),
            ));
            return;
        };
        let (mut sources, skipped) = collect(vec![folder.clone()]);
        if filter {
            sources.retain(|source| {
                let path = Path::new(&source.location);
                open_player_core::discovery::Candidate {
                    name: source.name.clone(),
                    folder: path
                        .parent()
                        .and_then(|p| p.strip_prefix(&folder).ok())
                        .unwrap_or(Path::new(""))
                        .to_string_lossy()
                        .into_owned(),
                    duration: 0,
                    bytes: path.metadata().map_or(0, |s| s.len()),
                }
                .include()
            });
        }
        let event = match Catalog::open(&database).and_then(|mut db| db.import(&sources)) {
            Ok(ids) => Event::Imported(None, ids.len(), skipped),
            Err(_) => Event::Error("Unable to scan the Videos folder.".into()),
        };
        let _ = proxy.send_event(event);
    });
}

fn pick(action: Action, target: Option<i64>, proxy: EventLoopProxy<Event>) {
    thread::spawn(move || {
        let picker = rfd::FileDialog::new();
        let event = match action {
            Action::Open => picker
                .add_filter(
                    "Media and playlists",
                    &[EXTENSIONS, AUDIO_EXTENSIONS, local_list::EXTENSIONS].concat(),
                )
                .add_filter("Video", EXTENSIONS)
                .add_filter("Audio", AUDIO_EXTENSIONS)
                .add_filter("Playlists", local_list::EXTENSIONS)
                .pick_files()
                .map(|files| Event::Files(files, Selection::Picked)),
            Action::Folder => picker
                .pick_folder()
                .map(|folder| Event::Files(vec![folder], Selection::Folder)),
            Action::AddSubtitle => picker
                .add_filter("Subtitles", &["srt", "vtt", "ass", "ssa", "sub"])
                .pick_files()
                .and_then(|files| target.map(|id| Event::Captions(id, files))),
            _ => None,
        };
        if let Some(event) = event {
            let _ = proxy.send_event(event);
        }
    });
}

fn create_window<T>(
    event_loop: &tao::event_loop::EventLoop<T>,
    visible: bool,
) -> Result<Window, Box<dyn Error>> {
    let window = WindowBuilder::new()
        .with_title("Open Player")
        .with_window_icon(Icon::from_resource(1, None).ok())
        .with_taskbar_icon(Icon::from_resource(1, None).ok())
        .with_visible(visible)
        .with_inner_size(LogicalSize::new(1120., 680.))
        .with_min_inner_size(LogicalSize::new(720., 420.))
        .with_theme(Some(Theme::Dark))
        .build(event_loop)?;
    Ok(window)
}

pub fn run() -> Result<(), Box<dyn Error>> {
    // Use the same identity as both installer shortcuts before the first
    // native window is created so the taskbar can associate the running app.
    // SAFETY: this static, null-terminated string lives for the process.
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(
            windows::core::w!("org.openplayer.app"),
        );
    }
    let database = data_directory()?.join("library.sqlite");
    let mut event_loop = EventLoopBuilder::<Event>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = create_window(&event_loop, false)?;
    let size = window.inner_size();
    let surface = video_surface(&window)?;
    let commands = engine::spawn(surface, proxy.clone());
    let mut app = App::new(Catalog::open(&database)?, commands, proxy.clone())?;
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let mut frontend = interface::Interface::new(
        &window,
        proxy.clone(),
        data_directory()?.join("Interface"),
        paths.is_empty().then_some(&app),
    )
    .ok();
    let mut canvas = if frontend.is_none() {
        Some(Canvas::new(window.hwnd(), size.width, size.height)?)
    } else {
        None
    };
    app.embedded = frontend.is_some();
    if !paths.is_empty() {
        let _ = proxy.send_event(Event::Files(paths, Selection::Launch));
    } else if app.prefs.enabled(settings::Setting::Scan) {
        app.scan(&window);
    }
    let mut quit_deadline = None;
    let mut minimized = false;
    let mut surface_rect = None;
    let mut surface_size = size;
    let mut failure = None;
    window.set_visible(true);
    window.request_redraw();

    use tao::platform::run_return::EventLoopExtRunReturn;
    event_loop.run_return(|event, _, flow| {
        *flow = ControlFlow::Wait;
        if matches!(event, TaoEvent::UserEvent(Event::Shutdown))
            || quit_deadline.is_some_and(|deadline| Instant::now() >= deadline)
        {
            // The decoder has released its child windows (or its grace period
            // expired). A hidden WebView can finish a nested dispatch without
            // another paint to wake Tao's GetMessageW loop. Wake this UI
            // thread explicitly so it returns and drops the app normally.
            *flow = ControlFlow::Exit;
            unsafe { PostQuitMessage(0) };
            return;
        }
        if let Some(deadline) = quit_deadline {
            *flow = ControlFlow::WaitUntil(deadline);
            return;
        }
        match event {
            TaoEvent::WindowEvent { event, .. } => match event {
                WindowEvent::CloseRequested => {
                    app.save_progress(false);
                    window.set_visible(false);
                    open_player_core::party::replace(None);
                    app.send(Command::Quit);
                    let deadline = Instant::now() + Duration::from_secs(5);
                    quit_deadline = Some(deadline);
                    *flow = ControlFlow::WaitUntil(deadline);
                    return;
                }
                WindowEvent::Resized(size) => {
                    minimized = size.width == 0 || size.height == 0;
                    if minimized && app.sample {
                        app.stop(&window);
                    }
                    if !minimized {
                        surface_rect = None;
                        surface_size = size;
                        if let Some(canvas) = canvas.as_mut()
                            && let Err(e) = canvas.resize(size.width, size.height)
                        {
                            failure = Some(e);
                        }
                        window.request_redraw();
                    }
                }
                WindowEvent::DroppedFile(path) => {
                    if app.active.is_some() && is_caption(&path) {
                        app.attach(vec![path], &window);
                    } else {
                        let selection = if local_list::accepts(&path) || !path.is_dir() {
                            Selection::Picked
                        } else {
                            Selection::Folder
                        };
                        let _ = proxy.send_event(Event::Files(vec![path], selection));
                    }
                }
                WindowEvent::Focused(false) if frontend.is_some() => {
                    app.cancel_hold(&window);
                    // Keyboard focus often moves from this window to one of
                    // its own embedded controls. The view handles genuine
                    // deactivation. Only preview samples stop on minimize.
                    // A full stream retains its reader while another app has focus.
                }
                _ if frontend.is_some() => {}
                WindowEvent::ModifiersChanged(m) => app.ctrl = m.control_key(),
                WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. } => {
                    app.cancel_hold(&window)
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    app.key(&event, &window);
                }
                WindowEvent::ReceivedImeText(text) => app.input(&text, &window),
                WindowEvent::CursorMoved { position, .. } => {
                    let Some(canvas) = canvas.as_ref() else {
                        return;
                    };
                    app.pointer(
                        position.x as f32 / canvas.scale,
                        position.y as f32 / canvas.scale,
                        &window,
                    );
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => app.click(state, &window),
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Right,
                    ..
                } => app.back(&window),
                WindowEvent::MouseWheel { delta, .. } => {
                    let y = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(p) => p.y as f32,
                        _ => 0.,
                    };
                    if y != 0. {
                        app.wheel(y > 0., &window);
                    }
                }
                _ => {}
            },
            TaoEvent::UserEvent(Event::LibraryChecked(report)) => {
                if let Some(view) = frontend.as_mut() {
                    view.library_checked(report, &mut app, &window)
                }
            }
            TaoEvent::UserEvent(Event::Scan(filter)) => {
                scan(filter, database.clone(), proxy.clone());
            }
            TaoEvent::UserEvent(Event::Files(paths, selection)) => {
                app.notify("Reading your files…", &window);
                import(paths, selection, database.clone(), proxy.clone());
            }
            TaoEvent::UserEvent(Event::Listed(first, count, message)) => {
                app.event(Event::Imported(first, count, 0), canvas.as_ref(), &window);
                app.notify(message, &window);
                if let Some(view) = frontend.as_mut() {
                    view.changed(true);
                }
            }
            TaoEvent::UserEvent(Event::PosterMatch(result)) => {
                if let Some(view) = frontend.as_mut() {
                    view.poster_result(result, &mut app)
                }
            }
            TaoEvent::UserEvent(Event::Server(ticket, reply)) => {
                if let Some(view) = frontend.as_mut() {
                    view.server_reply(ticket, *reply, &mut app)
                }
            }
            TaoEvent::UserEvent(Event::Torrent(serial, reply)) => {
                if let Some(view) = frontend.as_mut() {
                    view.torrent_selected(serial, reply);
                }
            }
            TaoEvent::UserEvent(Event::Nearby(rooms)) => {
                if let Some(view) = frontend.as_mut() {
                    view.nearby(rooms);
                }
            }
            TaoEvent::UserEvent(Event::Room(seq, id, session)) => {
                if let Some(view) = frontend.as_mut() {
                    view.room_ready(seq, id, session, &mut app, &window);
                }
            }
            TaoEvent::UserEvent(Event::ReviewStream(id)) => {
                if let Some(view) = frontend.as_ref()
                    && (app.active.is_none() || app.sample)
                {
                    view.review_stream(id);
                }
            }
            TaoEvent::UserEvent(Event::StreamArt(origin, image)) => {
                if let Some(view) = frontend.as_ref()
                    && origin.matches(app.active, app.sample)
                {
                    view.stream_art(origin.id, image);
                }
            }
            TaoEvent::UserEvent(Event::Cue(id, request, stamp)) => {
                if let Some(view) = frontend.as_ref()
                    && app.active == Some(id)
                    && !app.sample
                {
                    view.cue(id, request, stamp);
                }
            }
            TaoEvent::UserEvent(Event::Streams(result)) => {
                if let Some(view) = frontend.as_mut() {
                    view.streams(result, &app)
                }
            }
            TaoEvent::UserEvent(Event::Captions(id, paths)) => {
                app.attach_to(id, paths, &window);
                if let Some(view) = frontend.as_mut() {
                    view.refresh_languages(id, &app);
                }
            }
            TaoEvent::UserEvent(Event::Interface(raw)) => {
                if let Some(view) = frontend.as_mut() {
                    view.receive(&raw, &mut app, &window)
                }
            }
            TaoEvent::UserEvent(event) => {
                if let Some(view) = frontend.as_mut() {
                    view.changed(matches!(event, Event::Imported(..)));
                }
                app.event(event, canvas.as_ref(), &window)
            }
            TaoEvent::RedrawRequested(_) if !minimized && canvas.is_some() => {
                let canvas = canvas.as_mut().unwrap();
                let visible = app.active.is_none() || app.controls || app.notice.is_some();
                let result = canvas
                    .show_panel(visible, app.active.is_some())
                    .and_then(|_| {
                        if visible {
                            canvas.begin();
                            app.draw(canvas);
                            canvas.present()?;
                        }
                        Ok(())
                    });
                if let Err(e) = result {
                    failure = Some(e);
                }
            }
            _ => {}
        }
        if let Some(e) = &failure {
            let size = window.inner_size();
            app.drop_images();
            match Canvas::new(window.hwnd(), size.width, size.height) {
                Ok(new) => {
                    canvas = Some(new);
                    failure = None;
                    window.request_redraw();
                }
                Err(_) => {
                    eprintln!("Graphics device error: {e}");
                    app.save_progress(false);
                    app.send(Command::Quit);
                    quit_deadline = Some(Instant::now() + Duration::from_secs(5));
                }
            }
        }
        // Position the existing HWND behind a transparent rectangle. No
        // second decoder, frame readback or duplicated audio during credits.
        if !minimized {
            let size = surface_size;
            let [x, y, w, h] = app.credits_rect.unwrap_or([0, 0, 10000, 10000]);
            let scale =
                |n: u32, span: u32| ((u64::from(n) * u64::from(span) + 5000) / 10000) as i32;
            let rect = [
                scale(x, size.width),
                scale(y, size.height),
                scale(w, size.width).max(1),
                scale(h, size.height).max(1),
            ];
            if surface_rect != Some(rect) {
                unsafe {
                    MoveWindow(surface as _, rect[0], rect[1], rect[2], rect[3], 1);
                }
                surface_rect = Some(rect);
            }
        }
        let mut next = app.tick(&window, minimized);
        if let Some(view) = frontend.as_mut() {
            if let Some(at) = view.sync_room(&mut app, &window) {
                next = Some(next.map_or(at, |n| n.min(at)));
            }
            view.flush(&app);
            if let Some(until) = view.loading_until() {
                if Instant::now() >= until {
                    frontend = None;
                    app.embedded = false;
                    let size = window.inner_size();
                    match Canvas::new(window.hwnd(), size.width, size.height) {
                        Ok(gpu) => canvas = Some(gpu),
                        Err(e) => failure = Some(e),
                    }
                    window.request_redraw();
                } else {
                    next = Some(next.map_or(until, |n| n.min(until)));
                }
            }
        }
        if let Some(next) = next {
            *flow = ControlFlow::WaitUntil(next);
        }
    });
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(())
}

fn is_caption(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        ["srt", "ass", "ssa", "vtt", "sub"]
            .iter()
            .any(|v| s.eq_ignore_ascii_case(v))
    })
}

#[cfg(test)]
mod selection_tests {
    use super::*;

    #[test]
    fn local_list_folder_scans_stay_video_only_and_explicit_audio_plays() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("Movie.mkv");
        let song = temp.path().join("Song.Mp3");
        let playlist = temp.path().join("Set.m3u");
        std::fs::write(&video, []).unwrap();
        std::fs::write(&song, []).unwrap();
        std::fs::write(&playlist, "Song.Mp3\nMovie.mkv\n").unwrap();

        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let root = temp.path().to_path_buf();
        assert_eq!(collect(vec![root.clone()]).0.len(), 1);
        assert!(matches!(
            import_selection(&mut db, vec![root], Selection::Folder),
            Event::Imported(None, 1, 0)
        ));
        assert!(matches!(
            import_selection(&mut db, vec![playlist.clone()], Selection::Launch),
            Event::Imported(None, 0, 1)
        ));
        assert_eq!(db.playlists().unwrap().len(), 1);
        assert_eq!(db.items().unwrap().len(), 1);
        let Event::Imported(Some(movie_id), 1, 0) =
            import_selection(&mut db, vec![video], Selection::Picked)
        else {
            panic!("Explicit video selection must still start playback");
        };
        let Event::Imported(Some(song_id), 1, 0) =
            import_selection(&mut db, vec![song], Selection::Picked)
        else {
            panic!("Explicit audio selection must start playback");
        };
        assert!(matches!(
            import_selection(&mut db, vec![playlist], Selection::Picked),
            Event::Listed(None, 2, _)
        ));
        assert_eq!(db.playlists().unwrap()[1].ids, [song_id, movie_id]);
        assert_eq!(db.items().unwrap().len(), 2);
    }
}
