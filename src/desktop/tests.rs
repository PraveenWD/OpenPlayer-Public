use super::*;
use std::sync::mpsc;
use tao::platform::{run_return::EventLoopExtRunReturn, windows::EventLoopBuilderExtWindows};

#[test]
fn protected_stream_card_and_selection_reopen_without_network_access() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("saved.sqlite");
    let mut db = Catalog::open(&path).unwrap();
    let info = open_player_core::torrent::Torrent::parse(
        b"d4:infod6:lengthi1000e4:name9:Delta.mkv12:piece lengthi16384e6:pieces20:01234567890123456789ee",
    ).unwrap();
    let seal = |b: &[u8]| super::torrent_picker::protect(b, true);
    let open = |b: &[u8]| super::torrent_picker::protect(b, false);
    let id = db.remember_stream(&info, 1, seal).unwrap();
    let cover = include_bytes!("../../Ui/assets/open-player.png");
    db.save_stream_cover(id, cover, seal).unwrap();
    drop(db);
    let db = Catalog::open(&path).unwrap();
    let (restored, slot) = db.saved_stream(id, open).unwrap();
    assert_eq!(slot, 1);
    assert_eq!(restored.view()["once"], false);
    let (mime, pixels) = db.stream_cover(id, open).unwrap();
    assert_eq!(mime, "image/png");
    assert_eq!(pixels.as_slice(), cover);
    db.clear_shelf_images().unwrap();
    assert!(db.stream_cover(id, open).is_none());
    assert!(db.saved_stream(id, open).is_some());
}

#[test]
fn folder_import_is_recursive_and_ignores_non_video_files() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("Season 1");
    std::fs::create_dir(&sub).unwrap();
    for filename in [
        "கடல்.S01E02.mkv",
        "கடல்.S01E01.MP4",
        "கடல்.S01E01.srt",
        "poster.png",
    ] {
        std::fs::write(sub.join(filename), []).unwrap();
    }
    let (sources, skipped) = collect(vec![dir.path().to_path_buf()]);
    assert_eq!(skipped, 0);
    assert_eq!(sources.len(), 2);
    assert!(sources.iter().all(|s| Path::new(&s.location).is_absolute()));
}

#[test]
#[ignore = "requires Windows DirectComposition and OPEN_PLAYER_CAPTURE"]
fn render_preview() {
    let out = PathBuf::from(env::var_os("OPEN_PLAYER_CAPTURE").expect("set OPEN_PLAYER_CAPTURE"));
    std::fs::create_dir_all(&out).unwrap();
    let events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let canvas = Canvas::new(window.hwnd(), 1280, 720).unwrap();
    let mut catalog = Catalog::open(Path::new(":memory:")).unwrap();
    let (send, _) = mpsc::channel();
    let mut app = App::new(catalog, send, events.create_proxy()).unwrap();
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("welcome.png")).unwrap();

    catalog = Catalog::open(Path::new(":memory:")).unwrap();
    let files = [
        "Night Train",
        "Waterline",
        "North",
        "Sea.S01E02",
        "Sea.S01E01",
        "Last Tide",
    ]
    .map(|s| Source {
        location: format!("{s}.mp4"),
        name: format!("{s}.mp4"),
    });
    let ids = catalog.import(&files).unwrap();
    catalog.progress(ids[5], 3267000, 7920000, false).unwrap();
    let (send, commands) = mpsc::channel();
    let mut app = App::new(catalog, send, events.create_proxy()).unwrap();
    if let Some(root) = env::var_os("OPEN_PLAYER_ART_TESTS") {
        let root = PathBuf::from(root);
        for (n, &id) in ids.iter().enumerate() {
            let path = root.join(format!("{}.mp4", n + 1));
            let pixels = thread::spawn(move || {
                thumbnail::read(&path).or_else(|| thumbnail::keyframe(&path, 1000))
            })
            .join()
            .unwrap()
            .expect("Windows thumbnail fixture unavailable");
            app.images.insert(id, canvas.upload(&pixels).unwrap());
        }
    }
    app.images
        .entry(ids[5])
        .or_insert_with(|| canvas.backdrop.clone());
    app.focus = Action::Card(0);
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("library.png")).unwrap();
    app.go_tile(1, 0);
    assert_eq!(app.browser.position(), Some((1, 0)));
    assert!(app.move_title(1, 0));
    assert_eq!(app.browser.position(), Some((1, 1)));
    std::thread::sleep(Duration::from_millis(550));
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("focus.png")).unwrap();
    app.leave_collection();
    app.tab = ui::Tab::Library;
    app.filtered = (0..app.rows.len()).collect();
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("posters.png")).unwrap();
    let tabs: Vec<_> = app
        .hits
        .iter()
        .filter_map(|hit| match hit.action {
            Action::Tab(tab) => Some(tab),
            _ => None,
        })
        .collect();
    use ui::Tab::*;
    assert_eq!(tabs, [Library, Search, Home, Shows, Movies]);
    app.poster = Some(1);
    app.selected = app.rows[app.filtered[1]].current;
    app.focus = Action::Card(1);
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("expanded.png")).unwrap();
    assert_eq!(
        app.hits
            .iter()
            .filter(|hit| matches!(hit.action, Action::Watch(_)))
            .count(),
        1
    );
    app.poster = None;
    app.settings = Some(0);
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("settings.png")).unwrap();
    app.settings = None;
    app.detail = true;
    app.selected = 1;
    canvas.begin();
    app.draw(&canvas);
    canvas.capture(&out.join("episodes.png")).unwrap();
    app.selected = 0;
    app.active = Some(ids[5]);
    app.focus = Action::Pause;
    app.status = media::Playback {
        state: "paused",
        width: 3840,
        height: 2160,
        volume: 75,
        time: 3267000,
        duration: 7920000,
        ..Default::default()
    };
    canvas.begin();
    canvas.image(&canvas.backdrop, render::rect(0., 0., 1280., 720.), 0., 1.);
    app.draw(&canvas);
    canvas.capture(&out.join("playback.png")).unwrap();

    // Fixture uses the same bitmap as the background to demonstrate the
    // geometry of a seek bubble. The real Windows extractor has its own test.
    app.seek_preview = Some(3_267_000);
    app.preview = Some((3_267_000, Some(canvas.backdrop.clone())));
    app.focus = Action::Seek;
    canvas.begin();
    canvas.image(&canvas.backdrop, render::rect(0., 0., 1280., 720.), 0., 1.);
    app.draw(&canvas);
    canvas.capture(&out.join("timeline.png")).unwrap();
    assert_eq!(
        app.hits.iter().filter(|h| h.action == Action::Seek).count(),
        1
    );
    // The fallback UI uses the same decoder command without repurposing a
    // subtitle or audio ID. Ordinary films do not gain another control.
    let video_menu = Action::Menu(ui::Menu::Video);
    assert!(!app.hits.iter().any(|hit| hit.action == video_menu));
    app.seek_preview = None;
    app.status.video = [1, 2]
        .map(|id| media::Track {
            id,
            name: format!("Video {id}"),
            selected: id == 1,
        })
        .to_vec();
    canvas.begin();
    app.draw(&canvas);
    assert!(app.hits.iter().any(|hit| hit.action == video_menu));
    app.activate(video_menu, &window);
    assert_eq!(app.focus, Action::Track(1));
    app.draw(&canvas);
    assert!(app.hits.iter().any(|hit| hit.action == Action::Track(2)));
    canvas.present().unwrap();
    app.activate(Action::Track(2), &window);
    assert!(
        matches!(commands.try_recv(), Ok(Command::VideoTrack { item, track: 2 }) if item == ids[5])
    );
    // Even with the controls hidden, send relative actions intact for the
    // decoder. An explicit slider destination must still be absolute.
    app.controls = false;
    app.status.seekable = true;
    app.seek_by(10_000);
    app.seek_by(-10_000);
    app.seek(40_000);
    for expected in [10_000, -10_000] {
        assert!(matches!(
            commands.try_recv(),
            Ok(Command::SeekBy { id, delta }) if id == ids[5] && delta == expected
        ));
    }
    assert!(matches!(commands.try_recv(), Ok(Command::Seek(40_000))));
}

#[test]
#[ignore = "requires Windows media features and OPEN_PLAYER_SAMPLE"]
fn seek_preview() {
    let path = PathBuf::from(env::var_os("OPEN_PLAYER_SAMPLE").expect("set OPEN_PLAYER_SAMPLE"));
    let frame = thumbnail::keyframe(&std::path::absolute(path).unwrap(), 8000).expect("No frame");
    assert!(frame.bgra.len() > 4000);
    let src = PathBuf::from(env::var_os("OPEN_PLAYER_SAMPLE").unwrap());
    let large = thumbnail::backdrop(&src, false).expect("No backdrop");
    let small = thumbnail::backdrop(&src, true).expect("No compact backdrop");
    assert!(large.width.max(large.height) <= 1280);
    assert!(small.width.max(small.height) <= 768);
    assert!(large.width >= small.width && small.width >= frame.width);
    println!(
        "{}×{} backdrop, {}×{} compact",
        large.width, large.height, small.width, small.height
    );
    assert_eq!(frame.bgra.len(), (frame.width * frame.height * 4) as usize);
    println!("{} × {} preview", frame.width, frame.height);
}

#[test]
#[ignore = "requires libmpv-2.dll and OPEN_PLAYER_SAMPLE pointing at a local clip"]
fn decoder_probe() {
    let path = PathBuf::from(env::var_os("OPEN_PLAYER_SAMPLE").expect("set OPEN_PLAYER_SAMPLE"));
    let path = std::path::absolute(path).unwrap();
    #[cfg(feature = "session-tests")]
    let (_local_host, path) = if env::var_os("OPEN_PLAYER_ROOM_TEST").is_some() {
        use open_player_core::party::{self, Room};
        let host = Room::loopback(std::fs::File::open(&path).unwrap(), "Room fixture").unwrap();
        let invite = format!(
            "{}/{}",
            host.test_endpoint().unwrap(),
            host.status()["code"].as_str().unwrap()
        );
        party::replace(Some(Room::join(&invite).unwrap()));
        (Some(host), PathBuf::from(super::stream::URI))
    } else {
        (None, path)
    };
    let mut events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let surface = video_surface(&window).unwrap();
    let size = window.inner_size();
    // A hidden swapchain does not reproduce desktop composition stalls.
    // Exercise the visible window and real interface on an explicit request.
    let with_interface = env::var_os("OPEN_PLAYER_PROBE_INTERFACE").is_some();
    let profile = with_interface.then(|| tempfile::tempdir().unwrap());
    let mut frontend = profile.as_ref().map(|dir| {
        interface::Interface::new(&window, events.create_proxy(), dir.path().to_owned(), None)
            .unwrap()
    });
    let mut canvas =
        (!with_interface).then(|| Canvas::new(window.hwnd(), size.width, size.height).unwrap());
    let commands = engine::spawn(surface, events.create_proxy());
    let mut db = Catalog::open(Path::new(":memory:")).unwrap();
    #[cfg(all(debug_assertions, feature = "session-tests"))]
    let source = env::var("OPEN_PLAYER_STREAM_TEST").ok();
    #[cfg(not(all(debug_assertions, feature = "session-tests")))]
    let source: Option<String> = None;
    let (id, path) = if let Some(link) = source {
        #[cfg(all(debug_assertions, feature = "session-tests"))]
        {
            use open_player_core::torrent::probe;
            let meta = probe::inspect(&link).expect("Invalid loopback fixture");
            let id = db
                .remember_stream(&meta, 1, |b| super::torrent_picker::protect(b, true))
                .unwrap();
            let (saved, slot) = db
                .saved_stream(id, |b| super::torrent_picker::protect(b, false))
                .unwrap();
            assert!(saved.check_route().is_err());
            let uri = PathBuf::from(super::stream::new_uri());
            probe::start(saved, slot, super::stream::generation(&uri).unwrap()).unwrap();
            (id, uri)
        }
        #[cfg(not(all(debug_assertions, feature = "session-tests")))]
        unreachable!("stream test unavailable: {}", link.is_empty())
    } else {
        let id = db
            .import(&[Source {
                location: path.to_string_lossy().into_owned(),
                name: path.file_name().unwrap().to_string_lossy().into_owned(),
            }])
            .unwrap()[0];
        (id, path)
    };
    let mut app = App::new(db, commands.clone(), events.create_proxy()).unwrap();
    app.active = Some(id);
    if with_interface {
        app.embedded = true;
        window.set_title("Open Player · Playback measurement");
        // Request a composited surface without taking the user's keyboard
        // focus or moving the measurement window above other applications.
        // SAFETY: the native window belongs to this thread and remains alive
        // throughout the test. Both size and position are left unchanged.
        let shown = unsafe {
            SetWindowPos(
                window.hwnd() as _,
                HWND_BOTTOM,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE,
            )
        };
        assert_ne!(shown, 0, "the composition window did not open");
    }
    let interactive = env::var_os("OPEN_PLAYER_CHECK_CONTROLS").is_some();
    let snapshot = env::var_os("OPEN_PLAYER_TEST_PNG").map(PathBuf::from);
    let mut options = settings::Preferences::default().options(false);
    if let Ok(mode) = env::var("OPEN_PLAYER_PROBE_TIMING") {
        options.frame_policy = match mode.as_str() {
            "keep" => media::FramePolicy::Keep,
            "auto" => media::FramePolicy::AutoSync,
            "device" => media::FramePolicy::Device,
            _ => panic!("Unknown frame timing policy"),
        };
    }
    if let Ok(mode) = env::var("OPEN_PLAYER_PROBE_DEINTERLACE") {
        options.deinterlace = match mode.as_str() {
            "On" => 1,
            "Off" => 2,
            _ => 0,
        };
    }
    if env::var_os("OPEN_PLAYER_PROBE_DIRECT").is_some() {
        options.decoder = media::Decoder::DirectGpu;
    } else if env::var_os("OPEN_PLAYER_PROBE_SOFTWARE").is_some() {
        options.decoder = media::Decoder::Software;
    }
    if let Ok(mode) = env::var("OPEN_PLAYER_PROBE_SPATIAL") {
        options.spatial = match mode.as_str() {
            "fixed" => 1,
            "tracked" => 2,
            _ => 0,
        };
    }
    if env::var_os("OPEN_PLAYER_PROBE_LOW_MEMORY").is_some() {
        options.low_memory = true;
    }
    if snapshot.is_some() {
        options.aspect = 1;
        options.zoom = 1;
        options.gain = 1;
        options.picture = [3, 4, 5, 1, 0];
        options.channels = 4;
        options.encoding = 1;
    }
    let mut phase = 0;
    let mut saw_stream_art = false;
    let mut last = media::Playback::default();
    let mut problem = None;
    // Align the host sampler with the active playback window. Only this
    // one marker uses wall time. All measured durations use monotonic time.
    let origin = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis();
    let begin = Instant::now();
    println!("probe_start_ms={origin}");
    let mut closing = false;
    let mut shutdown = false;
    commands
        .send(Command::Play {
            id,
            file: path,
            start: 0,
            captions: vec![],
            choices: Default::default(),
            options: Box::new(options),
            rate: env::var("OPEN_PLAYER_PROBE_RATE")
                .ok()
                .map(|s| s.parse::<f64>().expect("playback rate"))
                .unwrap_or(1.),
            fit: 0,
            preview: false,
        })
        .unwrap();
    if env::var_os("OPEN_PLAYER_PROBE_SILENT").is_some() {
        commands.send(Command::Volume(0)).unwrap();
    }
    let limit = env::var("OPEN_PLAYER_PROBE_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(15);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(150));
        if matches!(
            &event,
            TaoEvent::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
        ) {
            window.set_visible(false);
            problem = Some("The visible playback check was closed.".into());
        }
        if let TaoEvent::UserEvent(ev) = event {
            match ev {
                Event::StreamArt(origin, data) if origin.id == id => {
                    let png = data_encoding::BASE64.decode(data.as_bytes()).unwrap();
                    assert!(png.starts_with(b"\x89PNG") && png.len() <= 600 * 1024);
                    println!("stream poster decoded in memory, {} bytes", png.len());
                    saw_stream_art = true;
                }
                Event::Status(_, ref status) => {
                    if status.width > 0 {
                        last = status.clone();
                    }
                    println!(
                        "elapsed_ms={} {}",
                        begin.elapsed().as_millis(),
                        serde_json::to_string(status).unwrap()
                    );
                    if interactive {
                        match phase {
                            0 if status.time > 1200 => {
                                app.send(Command::Pause(true));
                                app.send(Command::Seek(12000));
                                phase = 1;
                            }
                            1 if status.state == "paused" && (status.time - 12000).abs() < 1600 => {
                                if let Some(audio) = status
                                    .audio
                                    .iter()
                                    .find(|track| track.id >= 0 && !track.selected)
                                {
                                    app.send(Command::Track(true, audio.id));
                                }
                                if let Some(path) = snapshot.as_ref() {
                                    app.send(Command::Snapshot(id, path.clone()));
                                }
                                app.send(Command::Delay(50));
                                app.send(Command::Pause(false));
                                if let Some(paths) = env::var_os("OPEN_PLAYER_CAPTIONS") {
                                    app.send(Command::Subtitle(env::split_paths(&paths).collect()));
                                }
                                phase = 2;
                            }
                            2 if status.state == "playing" && status.time > 12500 => phase = 3,
                            _ => {}
                        }
                    }
                    if let Some(web) = frontend.as_mut() {
                        web.changed(false);
                    }
                    app.event(ev, canvas.as_ref(), &window);
                    if let Some(canvas) = canvas.as_mut() {
                        canvas.show_panel(app.controls, true).unwrap();
                        if app.controls {
                            canvas.begin();
                            app.draw(canvas);
                            canvas.present().unwrap();
                        }
                    }
                }
                Event::Interface(body) => {
                    if let Some(web) = frontend.as_mut() {
                        web.receive(&body, &mut app, &window);
                    }
                }
                Event::Streams(result) => {
                    if let Some(web) = frontend.as_mut() {
                        web.streams(result, &app);
                    }
                }
                Event::Error(e) | Event::Failure(_, e) => problem = Some(e),
                Event::Shutdown => {
                    shutdown = true;
                    *flow = ControlFlow::Exit;
                    return;
                }
                _ => {}
            }
        }
        app.tick(&window, false);
        if let Some(web) = frontend.as_mut() {
            web.flush(&app);
        }
        if !closing
            && (problem.is_some() || begin.elapsed().as_secs() >= limit || app.active.is_none())
        {
            closing = true;
            let _ = commands.send(Command::Quit);
        }
        if begin.elapsed().as_secs() > limit + 12 {
            *flow = ControlFlow::Exit;
        }
    });
    if let Some(web) = frontend {
        assert!(web.loading_until().is_none(), "the interface did not load");
    }
    if super::stream::streaming() {
        super::stream::invalidate()
    }
    assert!(shutdown, "decoder did not shut down cleanly");
    if env::var_os("OPEN_PLAYER_CHECK_STREAM_POSTER").is_some() {
        assert!(saw_stream_art, "missing stream poster");
    }
    assert!(problem.is_none(), "{problem:?}");
    assert!(
        last.width > 0 && last.height > 0 && last.frame > 0,
        "{last:?}"
    );
    if interactive {
        assert_eq!(phase, 3, "pause, seek or resume failed");
        assert_eq!(last.delay, 50, "subtitle delay was lost");
        if let Some(path) = snapshot {
            let bytes = std::fs::read(path).expect("Snapshot missing");
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
            assert_eq!(
                last.chapters.first().map(|item| item.1.as_str()),
                Some("Opening")
            );
            assert_eq!(last.chapters.get(1).map(|item| item.0), Some(10000));
        }
        if let Some(paths) = env::var_os("OPEN_PLAYER_CAPTIONS") {
            for path in env::split_paths(&paths) {
                let name = path.file_name().unwrap().to_string_lossy();
                let subtitle = open_player_core::Subtitle {
                    name: name.into_owned(),
                    location: String::new(),
                };
                let expected = open_player_core::tracks::Descriptor {
                    language: subtitle.language().unwrap_or_default().into(),
                    title: subtitle.name,
                    ..Default::default()
                }
                .label(false, 1)
                .name;
                assert!(
                    last.subtitles
                        .iter()
                        .any(|t| t.name == format!("{expected} · File")),
                    "missing caption {expected} in {:?}",
                    last.subtitles
                );
            }
        }
    }
}

#[test]
#[ignore = "requires the packaged interface and a local video with two audio tracks"]
fn packaged_controls() {
    let path = PathBuf::from(env::var_os("OPEN_PLAYER_SAMPLE").expect("set OPEN_PLAYER_SAMPLE"));
    let mut events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let surface = video_surface(&window).unwrap();
    let profile = env::temp_dir()
        .join("OpenPlayerTests")
        .join(std::process::id().to_string());
    let mut view =
        interface::Interface::new(&window, events.create_proxy(), profile, None).unwrap();
    let commands = engine::spawn(surface, events.create_proxy());
    let mut db = Catalog::open(Path::new(":memory:")).unwrap();
    db.import(&[Source {
        location: path.to_string_lossy().into_owned(),
        name: "Test.S01E01.mkv".into(),
    }])
    .unwrap();
    let mut app = App::new(db, commands.clone(), events.create_proxy()).unwrap();
    app.embedded = true;
    let start = Instant::now();
    let mut phase = 0;
    let mut shutdown = false;
    let mut closing = false;
    let mut error = None;
    events.run_return(|event,_,flow|{
        *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(75));
        if let TaoEvent::UserEvent(ev)=event {
            match ev {
                Event::Streams(result)=>view.streams(result,&app),
                Event::Interface(body)=>{
                    println!("ui -> {body}");
                    view.receive(&body,&mut app,&window);
                }
                Event::Shutdown=>{shutdown=true;*flow=ControlFlow::Exit;return;}
                Event::Failure(_,msg)|Event::Error(msg)=>error=Some(msg),
                _=>{view.changed(false);app.event(ev,None,&window);}
            }
        }
        app.tick(&window,false);
        view.flush(&app);
        let js=match phase{
            0 if view.loading_until().is_none()=>Some(r#"
            (function wait(){
                const b=document.querySelector('[aria-label="Settings"]');
                if (!b)return setTimeout(wait,40);
                b.click();
                setTimeout(async()=>{
                   const keys=new Set();
                   let low;
                   for (const group of document.querySelectorAll('.settings-group')) {
                       if(group.getAttribute('aria-expanded')!=='true')group.click();
                       await new Promise(resolve=>setTimeout(resolve,60));
                       const rows=group.parentElement.querySelectorAll('.setting-row[data-setting]');
                       for (const row of rows) {
                           if(row.textContent.includes('Playback statistics'))throw new Error("Retired overlay");
                           keys.add(row.dataset.setting);
                           if(row.dataset.setting==='low')low=group;
                       }
                   }
                   if(keys.size<24||!low)throw new Error("Incomplete settings");
                   if(low.getAttribute('aria-expanded')!=='true')low.click();
                   setTimeout(()=>document.querySelector('[data-setting="low"]').click(),80);
                },150);
            })()"#),
            1 if app.prefs.enabled(settings::Setting::Low)=>Some(r#"
                document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}));
                setTimeout(()=>document.querySelector('[data-start]').click(),120);
            "#),
            2 if app.status.time>400 && app.status.state=="playing"=>Some(r#"
            (function wait(){
                const b=document.querySelector('[aria-label="Pause"]');
                if (!b || !document.body.classList.contains('playing')) return setTimeout(wait,40);
                b.click();
            })()"#),
            3 if app.status.state=="paused"=>Some(r#"
                document.querySelector('[aria-label="Forward 10 seconds"]').click();
            "#),
            4 if app.status.time>9900 && app.status.state=="paused"=>Some(r#"
                document.querySelector('[aria-label="Close video"]').click();
            "#),
            5 if app.active.is_none()=>Some(r#"
                (function wait(){
                    const item=document.querySelector('[data-start]');
                    if(!item||!item.textContent.includes('Resume'))return setTimeout(wait,40);
                    window.ipc.postMessage(JSON.stringify({action:'setting',key:'low',index:0}));
                })()
            "#),
            _=>None
        };
        if let Some(js)=js{
            phase+=1;
            println!("packaged UI phase {phase}");
            view.view.evaluate_script(js).unwrap();
        }
        if !closing && (error.is_some()||start.elapsed().as_secs()>24||(phase==6&&!app.prefs.enabled(settings::Setting::Low))){
            closing=true;
            let _=commands.send(Command::Quit);
        }
        if start.elapsed().as_secs()>35{*flow=ControlFlow::Exit;}
    });
    assert!(shutdown && error.is_none(), "{error:?}");
    assert_eq!(
        phase, 6,
        "packaged interface test stalled, status {:?}",
        app.status
    );
    assert!(app.items[0].position > 9900);
    assert!(!app.prefs.enabled(settings::Setting::Low));
}
#[test]
#[ignore = "requires WebView2, the packaged native media libraries and OPEN_PLAYER_TRACKS"]
fn preview_and_track_choices() {
    let path = PathBuf::from(env::var_os("OPEN_PLAYER_TRACKS").unwrap());
    let mut events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let surface = video_surface(&window).unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut ui = interface::Interface::new(
        &window,
        events.create_proxy(),
        profile.path().to_owned(),
        None,
    )
    .unwrap();
    let commands = engine::spawn(surface, events.create_proxy());
    let mut db = Catalog::open(Path::new(":memory:")).unwrap();
    let id = db
        .import(&[Source {
            location: path.to_string_lossy().into_owned(),
            name: "Language.S01E01.mkv".into(),
        }])
        .unwrap()[0];
    db.progress(id, 4500, 60000, false).unwrap();
    let mut app = App::new(db, commands.clone(), events.create_proxy()).unwrap();
    app.embedded = true;
    let start = Instant::now();
    let mut phase = 0;
    let mut closing = false;
    let mut stopped = false;
    let mut error = None;
    let mut manual = None;
    let selected = |p: &media::Playback| {
        p.audio
            .iter()
            .any(|t| t.id == 4 && t.selected && t.name == "English 5.1 (192kbps)")
            && p.subtitles
                .iter()
                .any(|t| t.id == 1 && t.selected && t.name == "English [CC]")
    };
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(70));
        if let TaoEvent::UserEvent(ev) = event {
            match ev {
                Event::Streams(result) => ui.streams(result, &app),
                Event::Interface(body) => ui.receive(&body, &mut app, &window),
                Event::Shutdown => {
                    stopped = true;
                    *flow = ControlFlow::Exit;
                    return;
                }
                Event::Failure(_, msg) | Event::Error(msg) => error = Some(msg),
                _ => {
                    ui.changed(false);
                    app.event(ev, None, &window);
                }
            }
        }
        app.tick(&window, false);
        ui.flush(&app);
        let prefs = app.db.choices(id).unwrap();
        let js = match phase {
            0 if ui.loading_until().is_none() => Some(
                r#"
                window.press=function press(selector){
                    const b=document.querySelector(selector);
                    if(b)b.click();else setTimeout(()=>press(selector),50);
                };
                press('.hero-actions .secondary');
            "#,
            ),
            1 if app.sample
                && app.status.state == "playing"
                && app.status.frame > 0
                && !app.status.muted
                && !app.status.audio_output.is_empty() =>
            {
                println!(
                    "preview decoder={} audio={} output={} time={}",
                    app.status.decoder,
                    app.status.audio_source,
                    app.status.audio_output,
                    app.status.time
                );
                Some(r#"press('[aria-label="Mute preview"]')"#)
            }
            2 if app.sample && app.status.muted => {
                Some(r#"press('[aria-label="Unmute preview"]')"#)
            }
            3 if app.sample && !app.status.muted => Some("press('.language-card[data-track-card=audio]')"),
            4 if app.active.is_none() => Some(r#"press('[data-kind=audio] [data-track="4"]')"#),
            5 if app.active.is_none() && prefs.audio == 4 => {
                Some(r#"press('.track-close');setTimeout(()=>{press('[data-track-card=subtitles]');press('[data-kind=subtitles] [data-track="1"]')},180)"#)
            }
            6 if app.active.is_none() && prefs.subtitles == 1 => {
                assert_eq!(app.db.items().unwrap()[0].position, 4500);
                manual = Some(Instant::now());
                Some("press('.track-close')")
            }
            7 if manual.is_some_and(|t: Instant| t.elapsed() > Duration::from_millis(3500)) => {
                // Returning from track selection restores the existing preview,
                // without starting the full title or advancing its bookmark.
                assert!(app.sample && app.active == Some(id));
                assert_eq!((prefs.audio, prefs.subtitles), (4, 1));
                assert_eq!(app.db.items().unwrap()[0].position, 4500);
                Some("press('[data-detail-play]')")
            }
            8 if app.active == Some(id)
                && !app.sample
                && app.status.state == "playing"
                && selected(&app.status)
                && !app.status.audio_output.is_empty() =>
            {
                println!(
                    "manual playback resumed at {} ms with track 4 and captions 1",
                    app.status.time
                );
                Some(r#"press('[aria-label="Close video"]')"#)
            }
            _ => None,
        };
        if let Some(script) = js {
            phase += 1;
            ui.view.evaluate_script(script).unwrap();
        }
        if !closing
            && (error.is_some()
                || start.elapsed().as_secs() > 42
                || (phase == 9 && app.active.is_none()))
        {
            closing = true;
            let _ = commands.send(Command::Quit);
        }
        if start.elapsed().as_secs() > 52 {
            *flow = ControlFlow::Exit;
        }
    });
    assert!(stopped && error.is_none(), "{error:?}");
    assert_eq!(
        phase, 9,
        "preview or language test stalled, {:?}",
        app.status
    );
}

#[cfg(all(debug_assertions, feature = "session-tests"))]
fn fixture_stream(at: Option<i64>) -> Option<open_player_core::party::Room> {
    use open_player_core::{party::Room, torrent};
    let link = env::var("OPEN_PLAYER_STREAM_TEST").ok()?;
    let key = 53;
    let meta = torrent::probe::inspect(&link).expect("local stream fixture");
    torrent::probe::start(meta, 1, key).unwrap();
    let reader = torrent::reader(key).unwrap();
    assert!(reader.read_at(0, &mut [0; 128]).unwrap() > 0);
    let room = Room::loopback_stream(key, "Night Drive", at).unwrap();
    assert!(!room.status().to_string().contains(&link));
    if at.is_some() {
        // Release the sender exactly as when a different local movie opens.
        torrent::stop(key);
        assert!(torrent::reader(key).is_none());
    }
    Some(room)
}

#[test]
#[cfg(feature = "session-tests")]
#[ignore = "loopback helper for the Android integration test"]
fn emulator_host() {
    use open_player_core::party::Room;
    let path = PathBuf::from(env::var_os("OPEN_PLAYER_SAMPLE").expect("set OPEN_PLAYER_SAMPLE"));
    let invitation = PathBuf::from(env::var_os("OPEN_PLAYER_TEST_INVITATION").unwrap());
    let local = || Room::loopback(std::fs::File::open(path).unwrap(), "Shared fixture").unwrap();
    #[cfg(debug_assertions)]
    let room = fixture_stream(None).unwrap_or_else(local);
    #[cfg(not(debug_assertions))]
    let room = local();
    // 10.0.2.2 is the Android emulator route to the host loopback adapter.
    let code = zeroize::Zeroizing::new(format!(
        "10.0.2.2:{}/{}",
        room.test_endpoint().unwrap().port(),
        room.status()["code"].as_str().unwrap()
    ));
    std::fs::write(&invitation, code.as_bytes()).unwrap();
    drop(code);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(100) && room.members() == 0 {
        thread::sleep(Duration::from_millis(60));
    }
    let joined = room.members() > 0;
    let _ = std::fs::remove_file(&invitation);
    assert!(joined, "no emulator joined");
    let start = Instant::now();
    while room.members() > 0 && start.elapsed() < Duration::from_secs(40) {
        let t = start.elapsed().as_millis() as i64;
        if t < 13000 {
            room.sync(2500 + t, true, 1.);
        } else {
            room.sync(18000, false, 1.);
        }
        thread::sleep(Duration::from_millis(120));
    }
    assert!(start.elapsed() > Duration::from_secs(4));
    assert_eq!(room.members(), 0);
}

#[test]
fn embedded_black_bars_only_affect_artwork() {
    let mut frame = render::Pixels {
        width: 160,
        height: 120,
        bgra: vec![0; 160 * 120 * 4],
    };
    for row in 12..108 {
        frame.bgra[row * 640..(row + 1) * 640].fill(230)
    }
    let cropped = thumbnail::trim_bars(frame);
    assert_eq!(
        (cropped.width, cropped.height, cropped.bgra.len()),
        (160, 96, 160 * 96 * 4)
    );
    assert!(cropped.bgra.iter().all(|v| *v == 230));
    let dark = render::Pixels {
        width: 160,
        height: 120,
        bgra: vec![0; 160 * 120 * 4],
    };
    assert_eq!(thumbnail::trim_bars(dark).height, 120);
}

#[test]
#[ignore = "requires WebView2, online title details and the OPEN_PLAYER_COVER_FIXTURES sample"]
fn library_refresh_and_title_match_through_webview() {
    // Only the two public test titles and this throwaway library are in scope.
    let root = tempfile::tempdir().unwrap();
    let fixture = PathBuf::from(env::var_os("OPEN_PLAYER_COVER_FIXTURES").unwrap());
    let keep = root.path().join("Interstellar.2014.mp4");
    let gone = root.path().join("Removed.2014.mp4");
    std::fs::copy(fixture.join("sample.mp4"), &keep).unwrap();
    std::fs::copy(&keep, &gone).unwrap();
    let (sources, _) = collect(vec![root.path().to_path_buf()]);
    let mut db = Catalog::open(Path::new(":memory:")).unwrap();
    db.import(&sources).unwrap();
    assert_eq!(db.items().unwrap().len(), 2);
    std::fs::remove_file(&gone).unwrap();

    let mut events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let mut view = interface::Interface::new(
        &window,
        events.create_proxy(),
        root.path().join("profile"),
        None,
    )
    .unwrap();
    let (commands, _rx) = mpsc::channel();
    let mut app = App::new(db, commands, events.create_proxy()).unwrap();
    app.embedded = true;
    app.prefs.set(settings::Setting::Online, 0);
    app.prefs.set(settings::Setting::Previews, 0);
    let start = Instant::now();
    let mut phase = 0;
    let mut drawn = false;
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(60));
        if let TaoEvent::UserEvent(ev) = event {
            match ev {
                Event::Interface(msg) if msg == "poster-drawn" => drawn = true,
                Event::Interface(msg) => view.receive(&msg, &mut app, &window),
                Event::LibraryChecked(report) => view.library_checked(report, &mut app, &window),
                Event::PosterMatch(result) => view.poster_result(result, &mut app),
                Event::Streams(result) => view.streams(result, &app),
                _ => {
                    view.changed(false);
                    app.event(ev, None, &window);
                }
            }
        }
        app.tick(&window, false);
        view.flush(&app);
        let js = match phase {
            0 if view.loading_until().is_none() => Some(
                r#"(function refresh(){
                    if(!document.querySelector('button.hero-name'))return setTimeout(refresh,60);
                    document.body.dispatchEvent(new KeyboardEvent('keydown',{key:'F5',code:'F5',bubbles:true,cancelable:true}));
                })()"#
            ),
            1 if app.items.len() == 1 => Some(r#"
                (function interact(step) {
                    const button=name=>[...document.querySelectorAll('button')].find(
                        b=>b.textContent.trim()===name || b.getAttribute('aria-label')===name);
                    const next=[
                        ()=>document.querySelector('button.hero-name'),
                        ()=>button('More options'),
                        ()=>button('Fix title match'),
                        ()=>button('Turn on online title details'),
                        ()=>document.getElementById('match-id'),
                        ()=>button('Use this ID'),
                        ()=>document.querySelector('.detail .matched-art.loaded:not([hidden])')
                    ][step]();
                    if (next && !next.disabled) {
                        if (step===4) {
                            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(
                                next,'https://www.imdb.com/title/tt0816692/?ref_=share');
                            next.dispatchEvent(new Event('input',{bubbles:true}));
                        } else if (step===6) {
                            return window.ipc.postMessage('poster-drawn');
                        } else next.click();
                        step++;
                    }
                    setTimeout(()=>interact(step),100);
                })(0)
            "#),
            _ => None,
        };
        if let Some(js) = js {
            view.view.evaluate_script(js).unwrap();
            phase += 1;
        }
        let matched = app.items.len() == 1 && app.items[0].metadata_id.as_deref() == Some("tt0816692");
        let facts = app.online.details.as_ref().is_some_and(|d|
            d.id == "tt0816692" && !d.cast.is_empty() && !d.description.is_empty());
        if matched && facts && drawn {
            phase = 3;
            *flow = ControlFlow::Exit;
        } else if start.elapsed() > Duration::from_secs(65) {
            println!("stage {phase}, saved ID {matched}, details {facts}, poster {drawn}");
            *flow = ControlFlow::Exit;
        }
    });
    assert_eq!(phase, 3);
    assert!(keep.is_file());
    assert!(app.active.is_none());
}

#[test]
#[ignore = "requires a local sample folder, WebView2 and OPEN_PLAYER_CAPTURE"]
fn capture_packaged_library() {
    use std::sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    };
    use webview2_com::{
        CapturePreviewCompletedHandler,
        Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
    };
    use windows::{
        Win32::{
            System::Com::{STGM_CREATE, STGM_SHARE_EXCLUSIVE, STGM_WRITE},
            UI::Shell::SHCreateStreamOnFileW,
        },
        core::HSTRING,
    };
    use wry::WebViewExtWindows;
    let series = env::var_os("OPEN_PLAYER_SERIES_TEST").is_some();
    let languages = env::var_os("OPEN_PLAYER_LANGUAGE_TEST").is_some();
    let variety = env::var("OPEN_PLAYER_LANGUAGE_TEST").as_deref() == Ok("2");
    let pin = env::var("OPEN_PLAYER_SCENE")
        .ok()
        .and_then(|t| t.parse::<i64>().ok());
    let out = PathBuf::from(env::var_os("OPEN_PLAYER_CAPTURE").unwrap()).join(if variety {
        "windows-multilingual.png"
    } else if languages {
        "windows-languages.png"
    } else if pin.is_some() {
        "windows-pinned.png"
    } else if series {
        "windows-series.png"
    } else {
        "windows-home.png"
    });
    let root = std::path::absolute(env::var_os("OPEN_PLAYER_CAPTURE_LIBRARY").unwrap()).unwrap();
    let (files, _) = collect(vec![root]);
    assert!(files.len() >= if languages { 1 } else { 3 });
    let mut events = EventLoopBuilder::<Event>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = create_window(&events, false).unwrap();
    let profile = tempfile::tempdir().unwrap();
    let mut web = interface::Interface::new(
        &window,
        events.create_proxy(),
        profile.path().to_owned(),
        None,
    )
    .unwrap();
    let mut db = Catalog::open(Path::new(":memory:")).unwrap();
    db.import(&files).unwrap();
    if let Some(position) = pin {
        let id = db
            .items()
            .unwrap()
            .into_iter()
            .find(|i| i.season == Some(1) && i.episode == Some(2))
            .unwrap()
            .id;
        db.set_scene(id, Some(position)).unwrap();
    }
    let (tx, _rx) = mpsc::channel();
    let mut app = App::new(db, tx, events.create_proxy()).unwrap();
    app.embedded = true;
    let begin = Instant::now();
    let completed = Arc::new(AtomicU8::new(0));
    let mut loaded = false;
    let mut ready = None;
    let mut running = false;
    events.run_return(|event,_,flow|{
        *flow=ControlFlow::WaitUntil(Instant::now()+Duration::from_millis(50));
        if let TaoEvent::UserEvent(ev)=event{
            match ev {
                Event::Interface(ref text) if text=="capture-ready"=>{ready=Some(Instant::now());}
                Event::Interface(ref text) if text.starts_with("capture-")=>println!("{text}"),
                Event::Streams(result)=>web.streams(result,&app),
                Event::Interface(body)=>web.receive(&body,&mut app,&window),
                _=>app.event(ev,None,&window)
            }
        }
        web.flush(&app);
        if !loaded && web.loading_until().is_none(){
            loaded=true;
            if languages {
                if variety {web.view.evaluate_script("window.variety=true").unwrap();}
                web.view.evaluate_script(r#"(function check(){
                    const dialog=document.querySelector('.language-popup');
                    if(!dialog){
                        if(document.querySelector('.detail'))document.querySelector('.title-tool[aria-haspopup=dialog]')?.click();
                        else document.querySelector('.hero-actions .secondary')?.click();
                        return setTimeout(check,50);
                    }
                    if(dialog.querySelector(".track-status"))return setTimeout(check,50);
                    const kind=window.checkedAudio?'subtitles':'audio';
                    const track=window.checkedAudio?1:window.variety?2:4;
                    const expected=window.checkedAudio?(window.variety?'Tamil [CC]':'English [CC]'):(window.variety?'English 7.1':'English 5.1 (192kbps)');
                    const choice=dialog.querySelector('[data-kind="'+kind+'"] [data-track="'+track+'"]');
                    if(dialog.querySelectorAll('[data-kind]').length!==1||
                        !choice?.textContent.includes(expected)||/www\.|https?:/i.test(dialog.textContent)){
                        window.ipc.postMessage('capture-rejected fixture');return;
                    }
                    if(choice.getAttribute('aria-pressed')!=='true'){choice.click();return setTimeout(check,100)}
                    if(!window.checkedAudio){
                        window.checkedAudio=true;
                        dialog.querySelector('.language-tabs button:last-child').click();
                        return setTimeout(check,100);
                    }
                    window.ipc.postMessage("capture-ready");
                })()"#).unwrap();
            } else if series {
                web.view.evaluate_script(r#"(function check(){
                    if(!document.querySelector(".episodes")){
                        document.querySelector(".hero-actions .secondary")?.click();
                        return setTimeout(check,100);
                    }
                    const stage=document.querySelector(".series-art[data-ready=true]");
                    const imgs=[...document.querySelectorAll(".episode img.art")];
                    if(!stage?.querySelector(".character")?.naturalWidth||imgs.filter(i=>i.naturalWidth>0).length<3)return setTimeout(check,100);
                    window.ipc.postMessage("capture-"+stage.dataset.framing);
                    window.ipc.postMessage("capture-ready");
                })()"#).unwrap();
            } else {
            web.view.evaluate_script(r#"(function check(){
                const images=[...document.querySelectorAll("img.art")];
                if(images.length<3||!images[0].naturalWidth||images.filter(i=>i.naturalWidth>0).length<3)return setTimeout(check,100);
                window.ipc.postMessage("capture-ready");
            })()"#).unwrap();
            }
        }
        if !running && ready.is_some_and(|t:Instant|t.elapsed()>Duration::from_millis(1200)) {
            running=true;
            let done=completed.clone();
            // SAFETY: The WebView2 controller and stream belong to this UI thread.
            unsafe {
                let sink=SHCreateStreamOnFileW(&HSTRING::from(out.as_os_str()),(STGM_CREATE|STGM_WRITE|STGM_SHARE_EXCLUSIVE).0).unwrap();
                let callback=CapturePreviewCompletedHandler::create(Box::new(move |status|{
                    done.store(if status.is_ok(){1}else{2},Ordering::Release);
                    Ok(())
                }));
                web.view.webview().CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,&sink,&callback).unwrap();
            }
        }
        if begin.elapsed()>Duration::from_secs(34) || completed.load(Ordering::Acquire)>0 {
            *flow=ControlFlow::Exit;
        }
    });
    assert_eq!(
        completed.load(Ordering::Acquire),
        1,
        "packaged library could not be captured (loaded={loaded}, running={running})"
    );
    assert!(out.metadata().unwrap().len() > 30_000);
    if languages {
        assert!(app.active.is_none() && !app.sample);
        assert!(!matches!(_rx.try_recv(), Ok(Command::Play { .. })));
        let saved = app.db.choices(app.items[0].id).unwrap();
        assert_eq!(
            (saved.audio, saved.subtitles),
            (if variety { 2 } else { 4 }, 1)
        );
        assert_eq!(app.items[0].position, 0);
    }
}

#[test]
#[cfg(feature = "session-tests")]
#[ignore = "isolated Android guest reads two independent files from a paired local server"]
fn emulator_local_server() {
    use open_player_core::party::{Room, ServerFile};
    let fixture = |var: &str, title: &str, audio_only: bool| ServerFile {
        file: std::fs::File::open(PathBuf::from(env::var_os(var).expect("missing fixture")))
            .unwrap(),
        title: title.into(),
        folder: "Screenings".into(),
        audio_only,
    };
    let local = || {
        Room::loopback_server(vec![
            fixture("OPEN_PLAYER_SAMPLE", "Coast · S1 E1", false),
            fixture("OPEN_PLAYER_AUDIO_TEST", "Morning Walk", true),
        ])
        .unwrap()
    };
    #[cfg(debug_assertions)]
    let room = fixture_stream(Some(4200)).unwrap_or_else(local);
    #[cfg(not(debug_assertions))]
    let room = local();
    let invitation = PathBuf::from(env::var_os("OPEN_PLAYER_TEST_INVITATION").unwrap());
    let message = zeroize::Zeroizing::new(format!(
        "10.0.2.2:{}/{}/{}",
        room.test_endpoint().unwrap().port(),
        room.status()["code"].as_str().unwrap(),
        room.status()["room"].as_str().unwrap()
    ));
    std::fs::write(&invitation, message.as_bytes()).unwrap();
    drop(message);
    let timeout = Instant::now();
    while room.members() == 0 && timeout.elapsed() < Duration::from_secs(120) {
        thread::sleep(Duration::from_millis(100));
    }
    let _ = std::fs::remove_file(&invitation);
    assert_eq!(room.members(), 1);
    assert!(room.status()["code"].is_null());
    if env::var_os("OPEN_PLAYER_TEST_IDLE_BROWSER").is_some() {
        // This guest never opens a decoder. A new invitation expiring while
        // the guest is backgrounded must not close its existing connection.
        room.renew_code();
        assert!(room.status()["code"].is_string());
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(305) {
            assert_eq!(room.members(), 1);
            thread::sleep(Duration::from_secs(1));
        }
        assert!(room.status()["code"].is_null());
        room.add_media(vec![fixture("OPEN_PLAYER_SAMPLE", "New arrival", false)])
            .unwrap();
        println!("Pairing code expired, catalogue updated with the original guest connected");
    }
    if env::var_os("OPEN_PLAYER_TEST_INDEPENDENT_GUEST").is_some() {
        media::independent::verify(&room, fixture("OPEN_PLAYER_SAMPLE", "Second view", false));
    }
    if env::var_os("OPEN_PLAYER_TEST_SYNC_CAST").is_some() {
        let start = Instant::now();
        let device = loop {
            if let Some(device) = room.status()["syncDevices"][0].as_u64() {
                break u32::try_from(device).unwrap();
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "no receiver clock"
            );
            thread::sleep(Duration::from_millis(100));
        };
        let status = room.status();
        room.follow_cast(status["room"].as_str().unwrap(), device)
            .unwrap();
        // First let the Android test observe actual decoded video. Wait for a
        // fresh echo of each state, not just delivery of the transport message.
        thread::sleep(Duration::from_millis(1850));
        for pause in [true, false] {
            room.cast_pause(pause);
            let start = Instant::now();
            while room.cast_tick(5200, pause, 1.0).pause != Some(pause) {
                assert!(
                    start.elapsed() < Duration::from_secs(5),
                    "no pause/resume echo"
                );
                thread::sleep(Duration::from_millis(60));
            }
            assert_eq!(room.status()["following"], device);
            println!("Android receiver paused={pause} in {:?}", start.elapsed());
            thread::sleep(Duration::from_millis(900));
            if pause {
                // A paused seek must move the receiver without unpausing it.
                for target in [35_000, 15_000] {
                    let start = Instant::now();
                    assert!(room.cast_seek(target));
                    while room.cast_tick(0, false, 1.0).seek != Some(target) {
                        assert!(start.elapsed() < Duration::from_secs(10), "no seek echo");
                        thread::sleep(Duration::from_millis(60));
                    }
                    println!("Android receiver seek={target} in {:?}", start.elapsed());
                    thread::sleep(Duration::from_millis(700));
                }
            }
        }
    }
    let timeout = Instant::now();
    while room.members() > 0 && timeout.elapsed() < Duration::from_secs(95) {
        thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(room.members(), 0);
}
