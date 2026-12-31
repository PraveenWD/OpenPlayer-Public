use super::*;
use std::io::Write;

fn item(title: &str, folder: &str, audio_only: bool, bytes: &[u8]) -> ServerFile {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(bytes).unwrap();
    ServerFile {
        file,
        title: title.into(),
        folder: folder.into(),
        audio_only,
    }
}

fn code(host: &Room) -> Zeroizing<String> {
    Zeroizing::new(host.status()["code"].as_str().unwrap().to_owned())
}

fn wait_until(done: impl Fn() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done() {
        assert!(Instant::now() < deadline, "session transition timed out");
        thread::sleep(Duration::from_millis(20));
    }
}

fn verify_seeks(reader: &mut Stream, bytes: &[u8]) {
    assert_eq!(reader.size(), bytes.len() as u64);
    let mut buf = [0; 4096];
    for pos in [0, BATCH + 12, 32, bytes.len() - 13, 17, bytes.len()] {
        let n = reader.read_at(pos as u64, &mut buf).unwrap();
        assert_eq!(n, buf.len().min(bytes.len() - pos));
        assert_eq!(&buf[..n], &bytes[pos..pos + n]);
    }
}

#[test]
fn cast_sender_follows_only_a_selected_receiver_and_never_changes_its_clock() {
    let bytes = vec![7u8; BATCH + 200];
    let audio = item("Sound", "", true, &bytes);
    let host = Room::cast_on(audio.file, "Sound", 0, true, nearby::Network::loopback()).unwrap();
    let endpoint = host.test_endpoint().unwrap();
    let first = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    host.renew_code();
    let second = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    first.select_media(1).unwrap();
    second.select_media(1).unwrap();
    assert!(first.audio_only());
    let status = host.status();
    let room = status["room"].as_str().unwrap();
    let id = first.status()["deviceId"].as_u64().unwrap() as u32;
    assert!(host.follow_cast(room, id).is_err());
    assert_eq!(first.cast_tick(31000, false, 1.25), Adjustment::default());
    assert_eq!(second.cast_tick(89000, true, 1.), Adjustment::default());
    wait_until(|| {
        host.status()["syncDevices"]
            .as_array()
            .is_some_and(|r| r.len() == 2)
    });
    assert!(first.follow_cast(room, id).is_err());
    assert!(host.follow_cast("WRONG", id).is_err());
    assert_eq!(host.status()["senderMuted"], false);
    assert_eq!(host.cast_tick(0, true, 1.), Adjustment::default());
    host.follow_cast(room, id).unwrap();
    assert_eq!(host.status()["senderMuted"], true);
    assert_eq!(
        host.cast_tick(5000, true, 1.),
        Adjustment {
            seek: Some(31000),
            pause: Some(true),
            speed: Some(1.25)
        }
    );
    assert_eq!(second.cast_tick(52000, false, 1.), Adjustment::default());
    assert_eq!(first.cast_tick(31000, false, 1.25), Adjustment::default());
    host.follow_cast(room, 0).unwrap();
    assert_eq!(host.status()["senderMuted"], false);
    assert_eq!(host.cast_tick(5000, true, 1.), Adjustment::default());
    host.follow_cast(room, id).unwrap();
    host.disconnect_device(id).unwrap();
    wait_until(|| host.status()["following"].is_null());
    assert_eq!(host.status()["senderMuted"], false);
    wait_until(|| host.cast_tick(5000, true, 1.) == Adjustment::default());
    assert!(second.alive());
    verify_seeks(&mut second.reader().unwrap(), &bytes);
}

#[test]
fn only_the_followed_audio_receiver_mutes_the_sending_title() {
    let video = item("Movie", "", false, &[5; 4096]);
    let host = Room::cast_on(video.file, "Movie", 0, false, nearby::Network::loopback()).unwrap();
    let endpoint = host.test_endpoint().unwrap();
    let screen = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    host.renew_code();
    let headphones = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    screen.select_media(1).unwrap();
    headphones.select_media_for_playback(1, true).unwrap();
    screen.cast_tick(800, true, 1.);
    headphones.cast_tick(800, true, 1.);
    wait_until(|| host.status()["syncDevices"].as_array().unwrap().len() == 2);
    let state = host.status();
    let room = state["room"].as_str().unwrap();
    let listener = headphones.status()["deviceId"].as_u64().unwrap() as u32;
    host.follow_cast(room, screen.status()["deviceId"].as_u64().unwrap() as u32)
        .unwrap();
    assert_eq!(host.status()["senderMuted"], false);
    host.follow_cast(room, listener).unwrap();
    assert_eq!(host.status()["senderMuted"], true);
    assert!(headphones.status().get("senderMuted").is_none());
    // Pausing and seeking leave the route intact. Replaying in video mode
    // restores the sender without requiring the user to pair again.
    host.cast_pause(true);
    assert!(host.cast_seek(1100));
    assert_eq!(host.status()["senderMuted"], true);
    let before = host.changes();
    headphones.select_media(1).unwrap();
    headphones.cast_tick(0, false, 1.);
    wait_until(|| host.changes() != before && host.status()["senderMuted"] == false);
    assert_eq!(host.status()["following"], listener);
    headphones.select_media_for_playback(1, true).unwrap();
    headphones.cast_tick(800, true, 1.);
    wait_until(|| host.status()["senderMuted"] == true);
    host.disconnect_device(listener).unwrap();
    wait_until(|| host.status()["senderMuted"] == false);
    assert!(screen.alive());
}

#[test]
fn synced_cast_pauses_and_resumes_only_the_paired_screen_and_honours_local_pause() {
    let media = item("Test", "", false, &[1; 4096]);
    let host = Room::cast_on(media.file, "Test", 0, false, nearby::Network::loopback()).unwrap();
    let endpoint = host.test_endpoint().unwrap();
    let first = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    host.renew_code();
    let other = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    first.select_media(1).unwrap();
    other.select_media(1).unwrap();
    first.cast_tick(15000, true, 1.);
    other.cast_tick(52000, true, 1.);
    let device = first.status()["deviceId"].as_u64().unwrap() as u32;
    let status = host.status();
    let room = status["room"].as_str().unwrap();
    wait_until(|| host.status()["syncDevices"].as_array().unwrap().len() == 2);
    host.follow_cast(room, device).unwrap();
    host.cast_pause(true);
    assert_eq!(host.cast_tick(15000, false, 1.), Adjustment::default());
    wait_until(|| first.cast_tick(15000, true, 1.).pause == Some(true));
    first.cast_tick(15000, false, 1.);
    wait_until(|| host.cast_tick(15000, true, 1.).pause == Some(true));
    assert_eq!(other.cast_tick(52000, true, 1.), Adjustment::default());
    host.cast_pause(false);
    assert_eq!(host.cast_tick(15000, true, 1.), Adjustment::default());
    wait_until(|| first.cast_tick(15000, false, 1.).pause == Some(false));
    first.cast_tick(15000, true, 1.);
    wait_until(|| host.cast_tick(15000, false, 1.).pause == Some(false));
    first.cast_pause(true);
    first.cast_tick(16000, false, 1.);
    wait_until(|| host.cast_tick(16000, true, 1.).pause == Some(true));
    host.cast_pause(false);
    std::thread::sleep(PULSE * 2);
    assert_eq!(first.cast_tick(16000, false, 1.), Adjustment::default());
    host.follow_cast(room, 0).unwrap();
    host.cast_pause(true);
    assert_eq!(other.cast_tick(52000, true, 1.), Adjustment::default());
    assert!(first.alive() && other.alive());
}

#[test]
fn replaying_cast_discards_queued_and_in_flight_controls_for_the_previous_decoder() {
    let media = item("Replay", "", false, &[2; 4096]);
    let host = Room::cast_on(media.file, "Replay", 0, false, nearby::Network::loopback()).unwrap();
    let guest = Room::connect(Kind::Server, host.test_endpoint().unwrap(), code(&host)).unwrap();
    guest.select_media(1).unwrap();
    guest.cast_tick(22_000, true, 1.);
    let (_, old) = guest.state.server_heartbeat().unwrap();
    guest.state.receive_cast_seek(old, 45_000).unwrap();
    guest.state.receive_cast_pause(old, true).unwrap();
    guest.select_media(1).unwrap();
    assert_eq!(guest.state.server_heartbeat().unwrap().0, "ping");
    assert_eq!(guest.cast_tick(0, true, 1.), Adjustment::default());
    guest.state.receive_cast_seek(old, 50_000).unwrap();
    guest.state.receive_cast_pause(old, true).unwrap();
    assert_eq!(guest.cast_tick(500, true, 1.), Adjustment::default());
    let (_, new) = guest.state.server_heartbeat().unwrap();
    guest.state.receive_cast_seek(new, 10_000).unwrap();
    assert_eq!(guest.cast_tick(550, true, 1.).seek, Some(10_000));
    assert!(guest.alive());
}

#[test]
fn new_cast_decoder_rejects_controls_still_queued_at_sender() {
    let media = item("Replay", "", false, &[2; 4096]);
    let host = Room::cast_on(media.file, "Replay", 0, false, nearby::Network::loopback()).unwrap();
    let guest = Room::connect(Kind::Server, host.test_endpoint().unwrap(), code(&host)).unwrap();
    guest.select_media(1).unwrap();
    let device = device_id(&guest);
    guest.cast_tick(22_000, true, 1.);
    wait_until(|| host.status()["syncDevices"].as_array().unwrap().len() == 1);
    host.follow_cast(host.status()["room"].as_str().unwrap(), device)
        .unwrap();
    // Only idle pings remain while the paired decoder is closed.
    thread::sleep(Duration::from_millis(3800));
    assert!(host.cast_seek(45_000));
    host.cast_pause(true);
    guest.select_media(1).unwrap();
    assert_eq!(guest.cast_tick(0, true, 1.), Adjustment::default());
    wait_until(|| {
        host.cast_tick(45_000, false, 1.)
            .seek
            .is_some_and(|p| p < 3000)
    });
    assert_eq!(guest.cast_tick(500, true, 1.), Adjustment::default());
    assert_eq!(host.status()["following"], device);
    assert!(host.cast_seek(12_000));
    wait_until(|| guest.cast_tick(1000, true, 1.).seek == Some(12_000));
}

#[test]
fn synced_cast_keeps_pause_and_resume_through_a_decoder_gap() {
    let media = item("Buffer", "", false, &[2; 4096]);
    let host = Room::cast_on(media.file, "Buffer", 0, false, nearby::Network::loopback()).unwrap();
    let receiver = Room::connect(Kind::Server, host.test_endpoint().unwrap(), code(&host)).unwrap();
    receiver.select_media(1).unwrap();
    let device = device_id(&receiver);
    let status = host.status();
    let room = status["room"].as_str().unwrap();
    receiver.cast_tick(15_000, true, 1.);
    wait_until(|| host.status()["syncDevices"].as_array().unwrap().len() == 1);
    host.follow_cast(room, device).unwrap();
    assert!(host.cast_seek(55_000));
    wait_until(|| receiver.cast_tick(15_000, true, 1.).seek == Some(55_000));

    // Media3 stops publishing ticks while a seek buffers. Once the clock
    // expires, the active link must still accept a pause but not correct drift.
    thread::sleep(Duration::from_millis(3800));
    host.cast_pause(true);
    assert_eq!(host.status()["following"], device);
    assert_eq!(host.cast_tick(55_000, false, 1.), Adjustment::default());
    wait_until(|| receiver.cast_tick(55_000, true, 1.).pause == Some(true));
    receiver.cast_tick(55_000, false, 1.);
    wait_until(|| host.cast_tick(55_000, true, 1.).pause == Some(true));

    // Deliver resume just before a second gap, and consume it on recovery.
    host.cast_pause(false);
    thread::sleep(Duration::from_millis(3800));
    wait_until(|| receiver.cast_tick(55_000, false, 1.).pause == Some(false));
    receiver.cast_tick(55_000, true, 1.);
    wait_until(|| host.cast_tick(55_000, false, 1.).pause == Some(false));
    assert_eq!(host.status()["following"], device);
}

#[test]
fn synced_cast_seeks_both_ways_without_rewinding_to_a_stale_clock() {
    let media = item("Clip", "", false, &[2; 4096]);
    let host = Room::cast_on(media.file, "Clip", 0, false, nearby::Network::loopback()).unwrap();
    let endpoint = host.test_endpoint().unwrap();
    let receiver = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    host.renew_code();
    let independent = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
    receiver.select_media(1).unwrap();
    independent.select_media(1).unwrap();
    let status = host.status();
    let room = status["room"].as_str().unwrap();
    receiver.cast_tick(15_000, false, 1.);
    independent.cast_tick(42_000, true, 1.);
    wait_until(|| host.status()["syncDevices"].as_array().unwrap().len() == 2);
    host.follow_cast(room, device_id(&receiver)).unwrap();
    let mut pos = 15_000;
    for target in [25_000, 15_000, 63_400, 0] {
        assert!(host.cast_seek(target));
        assert_eq!(host.cast_tick(target, false, 1.), Adjustment::default());
        wait_until(|| receiver.cast_tick(pos, false, 1.).seek == Some(target));
        // The decoder may still be reporting its old position after a seek.
        receiver.cast_tick(pos, false, 1.);
        thread::sleep(PULSE);
        assert_eq!(host.cast_tick(target, false, 1.), Adjustment::default());
        pos = target;
        receiver.cast_tick(pos, false, 1.);
        wait_until(|| host.cast_tick(90_000, false, 1.).seek == Some(target));
        assert_eq!(
            independent.cast_tick(42_000, true, 1.),
            Adjustment::default()
        );
    }
    assert!(host.cast_seek(10_000));
    assert!(host.cast_seek(20_000));
    wait_until(|| receiver.cast_tick(0, false, 1.).seek == Some(20_000));
    receiver.cast_tick(20_000, false, 1.);
    wait_until(|| host.cast_tick(0, false, 1.).seek == Some(20_000));
    // A receiver's own seek returns through its clock, without an echo.
    assert!(!receiver.cast_seek(32_000));
    receiver.cast_tick(32_000, true, 1.);
    wait_until(|| {
        host.cast_tick(20_000, true, 1.)
            .seek
            .is_some_and(|t| (32_000..33_000).contains(&t))
    });
    assert!(host.cast_seek(8_000));
    wait_until(|| receiver.cast_tick(32_000, true, 1.).seek == Some(8_000));
    receiver.cast_tick(8_000, true, 1.);
    wait_until(|| {
        host.cast_tick(32_000, true, 1.)
            .seek
            .is_some_and(|t| (8_000..9_000).contains(&t))
    });
    assert!(!host.cast_seek(-1));
    host.follow_cast(room, 0).unwrap();
    assert!(!host.cast_seek(99_000));
    assert_eq!(receiver.cast_tick(8_000, true, 1.), Adjustment::default());
    assert!(receiver.alive() && independent.alive());
}

#[test]
fn cast_keeps_original_bytes_and_independent_readers() {
    let bytes: Vec<u8> = (0..3 * BATCH + 137)
        .map(|i| ((i * 37 + i / 17) % 251) as u8)
        .collect();
    let start = 479_120;
    let file = || item("Only this title", "", false, &bytes).file;
    assert!(Room::cast_on(file(), "Film", -1, false, nearby::Network::loopback()).is_err());
    let host = Room::cast_on(
        file(),
        "Film · S2 E3",
        start,
        false,
        nearby::Network::loopback(),
    )
    .unwrap();
    let socket = host.test_endpoint().unwrap();
    let first = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    host.renew_code();
    let second = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    assert!(
        host.add_media(vec![item("Other", "", false, &bytes)])
            .is_err()
    );
    assert!(host.remove_media(&[1]).is_err());
    for guest in [&first, &second] {
        assert_eq!(guest.cast_position(), Some(start));
        let state = guest.status();
        assert_eq!(state["items"][0]["castAt"], start);
        assert_eq!(state["items"][0]["title"], "Film · S2 E3");
        assert_eq!(state["items"].as_array().unwrap().len(), 1);
        assert!(state["castSourceId"].is_null());
        assert!(guest.select_media(2).is_err());
        guest.select_media(1).unwrap();
    }
    let mut a = first.reader().unwrap();
    let mut b = second.reader().unwrap();
    let mut out = vec![0u8; bytes.len()];
    let mut offset = 0;
    while offset < out.len() {
        let read = a.read_at(offset as u64, &mut out[offset..]).unwrap();
        assert!(read > 0);
        offset += read;
    }
    assert!(out == bytes);
    verify_seeks(&mut b, &bytes);
    drop(a);
    drop(first);
    verify_seeks(&mut b, &bytes);
    println!(
        "Cast: {} source bytes compared, 0 changed. Two paired receivers, independent seeks, one disconnected.",
        out.len()
    );
}

#[test]
fn loopback_server_selection_is_per_guest_and_pinned_per_reader() {
    let movie: Vec<u8> = (0..2 * BATCH + 173).map(|i| (i % 123) as u8).collect();
    let audio: Vec<u8> = (0..2 * BATCH + 341)
        .map(|i| (128 + i % 123) as u8)
        .collect();
    let host = Room::loopback_server(vec![
        item(r"C:\private\Film", r"C:\private", false, &movie),
        item("பாடல்\n", r"Music\Tamil/Live", true, &audio),
    ])
    .unwrap();
    let socket = host.test_endpoint().unwrap();
    assert!(host.is_server() && !host.is_guest());
    assert!(host.select_media(1).is_err());
    assert!(host.reader().is_err());
    let status = host.status();
    assert_eq!(status["server"], true);
    assert_eq!(status["role"], "host");
    assert_eq!(status["members"], 0);
    assert!(nearby::valid_id(status["room"].as_str().unwrap()));
    assert_eq!(
        status["items"],
        serde_json::json!([
            {"id":1,"title":"Film","folder":"","audioOnly":false,"bytes":movie.len()},
            {"id":2,"title":"பாடல்","folder":"Music/Tamil/Live","audioOnly":true,"bytes":audio.len()}
        ])
    );
    assert!(!status.to_string().contains("private"));

    for route in ["/session", "/media/1", "/video"] {
        tests::assert_plaintext_rejected(socket, route);
    }
    let pin = code(&host);
    assert!(Room::connect(Kind::Party, socket, pin.clone()).is_err());
    assert_eq!(code(&host).as_str(), pin.as_str());
    let wrong = if pin.as_str() == "00000000" {
        "11111111"
    } else {
        "00000000"
    };
    assert!(Room::connect(Kind::Server, socket, Zeroizing::new(wrong.into())).is_err());
    assert_eq!(host.members(), 0);
    let first = Room::connect(Kind::Server, socket, pin.clone()).unwrap();
    assert!(host.status()["code"].is_null());
    assert!(Room::connect(Kind::Server, socket, pin).is_err());
    assert_eq!(host.members(), 1);
    assert!(first.is_server() && first.is_guest());
    assert_eq!(
        first.status(),
        serde_json::json!({
            "server":true,"role":"guest","room":status["room"],"items":status["items"],
            "deviceId":host.status()["devices"][0],"changes":0
        })
    );
    assert!(first.reader().is_err());
    first.select_media(1).unwrap();
    assert_eq!(first.title(), "Film");
    assert!(!first.audio_only());
    let mut old_reader = first.reader().unwrap();
    first.select_media(2).unwrap();
    for id in [0, 3, 129, u32::MAX] {
        assert!(first.select_media(id).is_err());
    }
    assert!(first.audio_only());
    assert_eq!(first.title(), "பாடல்");
    let mut new_reader = first.reader().unwrap();

    assert!(host.code_changed());
    assert!(!host.code_changed());
    host.renew_code();
    assert!(host.code_changed());
    let second = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    assert_eq!(host.status()["members"], 2);
    assert!(second.reader().is_err());
    second.select_media(1).unwrap();
    let mut other_device = second.reader().unwrap();
    assert_eq!(host.sync(11_000, true, 1.5), Adjustment::default());
    assert_eq!(first.sync(200_000, false, 0.5), Adjustment::default());
    assert_eq!(second.sync(1_000, true, 1.0), Adjustment::default());

    // Every decoder seeks outside its own cache after the selection changes.
    thread::scope(|scope| {
        scope.spawn(|| verify_seeks(&mut old_reader, &movie));
        scope.spawn(|| verify_seeks(&mut new_reader, &audio));
        scope.spawn(|| verify_seeks(&mut other_device, &movie));
    });
    drop(second);
    wait_until(|| host.members() == 1);
    assert!(other_device.read_at(17, &mut [0]).is_err());
    assert_eq!(new_reader.read_at(17, &mut [0]).unwrap(), 1);
    drop(host);
    wait_until(|| !first.alive());
    assert!(first.select_media(1).is_err());
    assert!(first.reader().is_err());
    assert!(old_reader.read_at(17, &mut [0]).is_err());
    assert!(new_reader.read_at(17, &mut [0]).is_err());
}

#[test]
fn loopback_server_bounded_catalog_and_public_stream_api() {
    assert!(Room::loopback_server(Vec::new()).is_err());
    assert!(Room::loopback_server(vec![item("Empty", "", false, &[])]).is_err());
    let mut files: Vec<_> = (1..=129)
        .map(|id| item(&"🎵".repeat(200), &"音".repeat(200), true, &[id]))
        .collect();
    let excess = files.pop().unwrap();
    let mut over = (0..128)
        .map(|_| ServerFile {
            file: excess.file.try_clone().unwrap(),
            title: "Unused".into(),
            folder: String::new(),
            audio_only: false,
        })
        .collect::<Vec<_>>();
    over.push(excess);
    assert!(Room::loopback_server(over).is_err());
    let host = Room::loopback_server(files).unwrap();
    let socket = host.test_endpoint().unwrap();
    #[cfg(feature = "session-tests")]
    let guest = Room::join_server(&format!("{socket}/{}", code(&host).as_str())).unwrap();
    #[cfg(not(feature = "session-tests"))]
    let guest = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    let items = &guest.status()["items"];
    assert_eq!(items.as_array().unwrap().len(), 128);
    assert_eq!(items[127]["title"].as_str().unwrap().chars().count(), 180);
    assert_eq!(items[127]["folder"].as_str().unwrap().chars().count(), 180);
    replace(Some(guest));
    assert!(open_stream().is_err());
    with_room(|r| r.select_media(128)).unwrap().unwrap();
    let mut last = open_stream().unwrap();
    with_room(|r| r.select_media(1)).unwrap().unwrap();
    let mut first = open_stream().unwrap();
    let mut byte = [0];
    assert_eq!(last.read_at(0, &mut byte).unwrap(), 1);
    assert_eq!(byte, [128]);
    assert_eq!(first.read_at(0, &mut byte).unwrap(), 1);
    assert_eq!(byte, [1]);
    assert!(
        host.add_media(vec![item("Too many", "Shared", false, b"x")])
            .is_err()
    );
    host.remove_media(&[128]).unwrap();
    host.add_media(vec![item("New title", "Shared", false, b"x")])
        .unwrap();
    wait_until(|| with_room(|r| r.has_media(129)).unwrap());
    assert!(last.read_at(0, &mut byte).is_err());
    with_room(|r| r.select_media(129)).unwrap().unwrap();
    assert_eq!(open_stream().unwrap().read_at(0, &mut byte).unwrap(), 1);
    assert_eq!(byte, [b'x']);
    assert_eq!(first.read_at(0, &mut byte).unwrap(), 1);
    assert_eq!(byte, [1]);
    replace(None);
    assert!(last.read_at(0, &mut byte).is_err());
    assert!(open_stream().is_err());
    wait_until(|| host.members() == 0);
}

fn device_id(guest: &Room) -> u32 {
    let status = guest.status();
    for private in ["devices", "members", "code", "address"] {
        assert!(status.get(private).is_none());
    }
    let id = u32::try_from(status["deviceId"].as_u64().unwrap()).unwrap();
    assert!(id > 0);
    id
}

fn paired_cast_and_share(data: &[u8]) -> (Room, Room, Room, Room) {
    let share = Room::loopback_server(vec![item("Clip", "Test", false, data)]).unwrap();
    let cast = Room::cast_on(
        item("Cast", "", false, data).file,
        "Cast",
        0,
        false,
        nearby::Network::loopback(),
    )
    .unwrap();
    let join = |host: &Room| {
        let guest = Room::connect(Kind::Server, host.test_endpoint().unwrap(), code(host)).unwrap();
        guest.select_media(1).unwrap();
        guest
    };
    let watching = join(&cast);
    let browsing = join(&share);
    (cast, share, watching, browsing)
}

#[test]
#[ignore = "11 minute loopback check across two real pairing code expiry windows"]
fn paired_cast_and_share_outlive_multiple_pairing_windows() {
    let data: Vec<u8> = (0..BATCH * 2 + 432).map(|i| (i % 251) as u8).collect();
    let (cast, share, watching, browsing) = paired_cast_and_share(&data);
    let party = Room::on(
        item("Movie", "", false, &data).file,
        "Movie",
        false,
        nearby::Network::loopback(),
    )
    .unwrap();
    let invited = Room::connect(Kind::Party, party.test_endpoint().unwrap(), code(&party)).unwrap();
    let mut party_movie = invited.reader().unwrap();
    let mut movie = watching.reader().unwrap();
    let mut clip = browsing.reader().unwrap();
    let start = Instant::now();
    let mut rounds = 0;
    for window in 1..=2 {
        for host in [&cast, &share, &party] {
            host.renew_code();
            assert!(host.status()["code"].is_string());
        }
        let issued = Instant::now();
        loop {
            for (host, guest) in [(&cast, &watching), (&share, &browsing), (&party, &invited)] {
                assert!(guest.alive() && host.alive());
                assert_eq!(host.members(), 1);
            }
            verify_seeks(&mut movie, &data);
            verify_seeks(&mut clip, &data);
            verify_seeks(&mut party_movie, &data);
            rounds += 1;
            if rounds % 12 == 1 {
                eprintln!(
                    "{}s: Cast, Local Share and Watch Party readers verified, round {rounds}",
                    start.elapsed().as_secs()
                );
            }
            if issued.elapsed() >= Duration::from_secs(330) {
                break;
            }
            thread::sleep(Duration::from_secs(5));
        }
        for host in [&cast, &share, &party] {
            assert!(host.status()["code"].is_null());
        }
        eprintln!("Window {window} expired with three receivers still connected");
    }
    cast.disconnect_device(device_id(&watching)).unwrap();
    share.disconnect_device(device_id(&browsing)).unwrap();
    drop(party);
    wait_until(|| !watching.alive() && !browsing.alive() && !invited.alive());
    assert!(party_movie.read_at(0, &mut [0; 1]).is_err());
    assert!(movie.read_at(0, &mut [0; 1]).is_err());
    assert!(clip.read_at(0, &mut [0; 1]).is_err());
    eprintln!(
        "{}s: {rounds} rounds, all three readers revoked",
        start.elapsed().as_secs()
    );
}

#[test]
fn watch_party_survives_a_late_host_heartbeat() {
    let data = vec![81; BATCH * 2 + 77];
    let host = Room::on(
        item("Movie", "", false, &data).file,
        "Movie",
        false,
        nearby::Network::loopback(),
    )
    .unwrap();
    let guest = Room::connect(Kind::Party, host.test_endpoint().unwrap(), code(&host)).unwrap();
    let mut player = guest.reader().unwrap();
    verify_seeks(&mut player, &data);
    {
        // Pause the clock publisher for longer than the old handshake limit.
        let _busy = host.state.clock.lock().unwrap();
        thread::sleep(TIMEOUT + PULSE * 4);
    }
    thread::sleep(PULSE * 2);
    assert!(guest.alive() && host.alive());
    verify_seeks(&mut player, &data);
    drop(host);
    wait_until(|| !guest.alive());
}

#[test]
fn six_paired_receivers_read_independent_offsets_and_stop_together() {
    let data: Vec<u8> = (0..6 * 1024 * 1024 + 311)
        .map(|i| (i % 251) as u8)
        .collect();
    for count in [1, 3, 6] {
        let host = Room::loopback_server(vec![item("Movie", "", false, &data)]).unwrap();
        let endpoint = host.test_endpoint().unwrap();
        let mut guests = Vec::with_capacity(count);
        for id in 0..count {
            if id > 0 {
                host.renew_code();
            }
            let guest = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
            guest.select_media(1).unwrap();
            guests.push(guest);
        }
        assert_eq!(host.members(), count);
        let start_read = std::sync::Barrier::new(count + 1);
        let (elapsed, timings) = thread::scope(|scope| {
            let mut readers = Vec::with_capacity(count);
            for (device, guest) in guests.iter().enumerate() {
                let gate = &start_read;
                let movie = &data;
                readers.push(scope.spawn(move || {
                    let prepared = guest.reader();
                    let mut buf = vec![0; 64 * 1024];
                    gate.wait();
                    let mut player = prepared.unwrap();
                    let start = Instant::now();
                    let mut first = None;
                    let mut longest = Duration::ZERO;
                    let offset = device * 987_653;
                    for (mut pos, end) in [(offset, movie.len()), (0, offset)] {
                        while pos < end {
                            let ask = buf.len().min(end - pos);
                            let read = Instant::now();
                            let n = player.read_at(pos as u64, &mut buf[..ask]).unwrap();
                            let wait = read.elapsed();
                            longest = longest.max(wait);
                            first.get_or_insert(wait);
                            assert!(n > 0);
                            assert_eq!(&buf[..n], &movie[pos..pos + n]);
                            pos += n;
                        }
                    }
                    (first.unwrap(), longest, start.elapsed())
                }));
            }
            let start = Instant::now();
            start_read.wait();
            let timings: Vec<_> = readers.into_iter().map(|reader| reader.join().unwrap()).collect();
            (start.elapsed(), timings)
        });
        let megabits = data.len() as f64 * 8. / 1_000_000.;
        let first = timings.iter().map(|v| v.0).max().unwrap();
        let longest = timings.iter().map(|v| v.1).max().unwrap();
        let slowest = timings.iter().map(|v| v.2).max().unwrap();
        eprintln!(
            "Loopback {count}: {} verified bytes in {elapsed:?}; aggregate {:.1} Mbps; slowest receiver {:.1} Mbps; slowest first 64 KiB read {first:?}; longest 64 KiB read {longest:?}",
            count * data.len(),
            megabits * count as f64 / elapsed.as_secs_f64(),
            megabits / slowest.as_secs_f64()
        );
        assert_eq!(host.members(), count);
        drop(host);
        wait_until(|| guests.iter().all(|guest| !guest.alive()));
    }
}

#[test]
fn local_share_and_cast_each_stop_at_six_paired_receivers() {
    let data = vec![82; BATCH + 77];
    for cast in [false, true] {
        let movie = item("Movie", "", false, &data);
        let host = if cast {
            Room::cast_on(movie.file, "Movie", 0, false, nearby::Network::loopback()).unwrap()
        } else {
            Room::loopback_server(vec![movie]).unwrap()
        };
        let endpoint = host.test_endpoint().unwrap();
        let mut guests = Vec::new();
        for _ in 0..6 {
            host.renew_code();
            guests.push(Room::connect(Kind::Server, endpoint, code(&host)).unwrap());
        }
        assert_eq!(host.members(), 6);
        host.renew_code();
        assert!(Room::connect(Kind::Server, endpoint, code(&host)).is_err());
        assert_eq!(host.members(), 6);
        host.disconnect_device(device_id(&guests[0])).unwrap();
        wait_until(|| !guests[0].alive() && host.members() == 5);
        host.renew_code();
        let replacement = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
        replacement.select_media(1).unwrap();
        verify_seeks(&mut replacement.reader().unwrap(), &data);
        assert_eq!(host.members(), 6);
    }
}

#[test]
fn six_paired_receivers_seek_forward_ten_seconds_on_loopback() {
    // Use a known synthetic byte rate to translate a ten-second forward seek
    // into an unambiguous range without depending on a media codec.
    const BYTES_PER_SECOND: usize = 512 * 1024;
    const SEEK_BYTES: usize = 10 * BYTES_PER_SECOND;
    let data: Vec<u8> = (0..7 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let host = Room::loopback_server(vec![item("Movie", "", false, &data)]).unwrap();
    let endpoint = host.test_endpoint().unwrap();
    let mut guests = Vec::with_capacity(6);
    for _ in 0..6 {
        host.renew_code();
        let guest = Room::connect(Kind::Server, endpoint, code(&host)).unwrap();
        guest.select_media(1).unwrap();
        guests.push(guest);
    }
    let seek_ready = std::sync::Barrier::new(6);
    let waits = thread::scope(|scope| {
        let mut readers = Vec::with_capacity(6);
        for (id, guest) in guests.iter().enumerate() {
            let seek_ready = &seek_ready;
            let data = &data;
            readers.push(scope.spawn(move || {
                let mut buffer = vec![0; 64 * 1024];
                let start = id * 71_117;
                let prepared = guest.reader().and_then(|mut player| {
                    let n = player.read_at(start as u64, &mut buffer)?;
                    Ok((player, n))
                });
                // Release every peer even when a warm-up read fails.
                seek_ready.wait();
                let (mut player, n) = prepared.unwrap();
                assert_eq!(n, buffer.len());
                assert_eq!(&buffer[..], &data[start..start + n]);
                let at = start + SEEK_BYTES;
                let requested = Instant::now();
                let n = player.read_at(at as u64, &mut buffer).unwrap();
                let waited = requested.elapsed();
                assert_eq!(n, buffer.len());
                assert_eq!(&buffer[..], &data[at..at + n]);
                waited
            }));
        }
        readers.into_iter().map(|reader| reader.join().unwrap()).collect::<Vec<_>>()
    });
    let mut sorted = waits.clone();
    sorted.sort();
    eprintln!("Six simultaneous synthetic +10-second seeks, completed first 64 KiB reads: {waits:?}; slowest {:?}", sorted[5]);
    assert_eq!(host.members(), 6);
}

#[test]
fn paired_cast_and_share_survive_a_delayed_heartbeat_in_either_direction() {
    let data = vec![31u8; BATCH + 432];
    let (cast, share, watching, browsing) = paired_cast_and_share(&data);
    let mut movie = watching.reader().unwrap();
    let mut clip = browsing.reader().unwrap();
    verify_seeks(&mut movie, &data);
    verify_seeks(&mut clip, &data);
    // Delay the Cast response and the Local Share request independently.
    // The original sockets and open decoders must still work afterwards.
    {
        let _response = cast.state.inventory().unwrap();
        let _request = browsing.state.inventory().unwrap();
        thread::sleep(TIMEOUT + PULSE * 4);
    }
    thread::sleep(PULSE * 2);
    assert!(watching.alive() && browsing.alive());
    verify_seeks(&mut movie, &data);
    verify_seeks(&mut clip, &data);
    cast.disconnect_device(device_id(&watching)).unwrap();
    share.disconnect_device(device_id(&browsing)).unwrap();
    wait_until(|| !watching.alive() && !browsing.alive());
    assert!(movie.read_at(0, &mut [0; 1]).is_err());
    assert!(clip.read_at(0, &mut [0; 1]).is_err());
}

#[test]
fn live_server_revoke_one_device_preserves_others_and_requires_new_pairing() {
    let bytes = vec![125; 2 * BATCH + 51];
    let host = Room::loopback_server(vec![
        item("First", "A", false, &bytes),
        item("Second", "B", true, &bytes),
    ])
    .unwrap();
    let socket = host.test_endpoint().unwrap();
    let first = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    let a = device_id(&first);
    host.renew_code();
    let second = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    let b = device_id(&second);
    assert_ne!(a, b);
    assert_eq!(host.status()["devices"], serde_json::json!([a, b]));
    first.select_media(1).unwrap();
    second.select_media(2).unwrap();
    let mut removed = first.reader().unwrap();
    let mut kept = second.reader().unwrap();
    assert_eq!(removed.read_at(0, &mut [0]).unwrap(), 1);
    assert_eq!(kept.read_at(0, &mut [0]).unwrap(), 1);

    let before = host.changes();
    assert!(first.disconnect_device(b).is_err());
    assert!(first.remove_media(&[1]).is_err());
    assert!(
        first
            .add_media(vec![item("Other", "A", false, b"x")])
            .is_err()
    );
    assert!(first.cancel_code().is_err());
    assert!(host.disconnect_device(0).is_err());
    assert_eq!(host.changes(), before);
    host.disconnect_device(a).unwrap();
    assert!(host.disconnect_device(a).is_err());
    assert_eq!(host.members(), 1);
    assert_eq!(host.status()["devices"], serde_json::json!([b]));
    assert!(host.changes() > before);
    wait_until(|| !first.alive());
    // A cached hit and a fresh range request both fail once the control
    // channel is revoked. The other decoder is still seeking independently.
    assert!(removed.read_at(1, &mut [0]).is_err());
    assert!(removed.read_at(BATCH as u64, &mut [0]).is_err());
    assert!(first.reader().is_err());
    verify_seeks(&mut kept, &bytes);

    host.renew_code();
    let pin = code(&host);
    host.cancel_code().unwrap();
    assert!(host.status()["code"].is_null());
    assert!(Room::connect(Kind::Server, socket, pin).is_err());
    assert_eq!(host.members(), 1);
    host.renew_code();
    let next = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    let c = device_id(&next);
    assert!(c > a && c > b);
    assert_eq!(host.status()["devices"], serde_json::json!([b, c]));
    assert!(host.disconnect_device(a).is_err());
    verify_seeks(&mut kept, &bytes);
    assert!(next.alive());
}

#[test]
fn live_server_folders_refresh_playing_guests_and_never_rebind_a_reader() {
    let removed = vec![11; BATCH + 1234];
    let kept = vec![23; 2 * BATCH + 1234];
    let added = vec![71; 2 * BATCH + 1234];
    let host = Room::loopback_server(vec![
        item("Removed 1", "Series", false, &removed),
        item("Removed 2", "Series", false, &removed),
        item("Kept", "Music", true, &kept),
    ])
    .unwrap();
    let socket = host.test_endpoint().unwrap();
    let a = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    host.renew_code();
    let b = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    a.select_media(1).unwrap();
    b.select_media(3).unwrap();
    let mut old = a.reader().unwrap();
    let mut live = b.reader().unwrap();
    assert_eq!(old.read_at(0, &mut [0]).unwrap(), 1);
    assert_eq!(live.read_at(0, &mut [0]).unwrap(), 1);
    let before = host.changes();
    for invalid in [&[][..], &[0], &[1, 99], &[2, 2], &[1, 2, 3]] {
        assert!(host.remove_media(invalid).is_err());
    }
    assert!(host.add_media(Vec::new()).is_err());
    assert!(
        host.add_media(vec![
            item("OK", "Folder", false, b"y"),
            item("Empty", "Folder", true, &[])
        ])
        .is_err()
    );
    assert_eq!(host.changes(), before);
    assert!(host.has_media(1) && host.has_media(2) && host.has_media(3));
    host.remove_media(&[2, 1]).unwrap();
    assert!(!host.has_media(1));
    // Host refuses brand-new ranges immediately, even ahead of the next
    // guest heartbeat. Cached blocks become unavailable on refresh too.
    assert!(old.read_at(BATCH as u64, &mut [0]).is_err());
    host.add_media(vec![item("Added", "Videos", false, &added)])
        .unwrap();
    assert!(host.changes() >= before + 2);
    wait_until(|| a.has_media(4) && b.has_media(4));
    for guest in [&a, &b] {
        assert!(guest.changes() > 0);
        assert_eq!(guest.status()["items"], host.status()["items"]);
        assert!(!guest.has_media(1));
        assert!(!guest.has_media(2));
        assert!(guest.has_media(3));
        assert!(guest.select_media(1).is_err());
    }
    assert!(old.read_at(1, &mut [0]).is_err());
    assert!(a.reader().is_err());
    assert!(a.title().is_empty());
    assert_eq!(b.title(), "Kept");
    assert!(b.audio_only());
    verify_seeks(&mut live, &kept);
    a.select_media(4).unwrap();
    assert_eq!(a.title(), "Added");
    verify_seeks(&mut a.reader().unwrap(), &added);

    host.remove_media(&[4]).unwrap();
    host.add_media(vec![item("Replacement", "Videos", false, b"replacement")])
        .unwrap();
    wait_until(|| a.has_media(5) && b.has_media(5));
    assert!(a.reader().is_err());
    assert!(!host.has_media(4));
    host.renew_code();
    let fresh = Room::connect(Kind::Server, socket, code(&host)).unwrap();
    assert_eq!(fresh.status()["items"], host.status()["items"]);
    fresh.select_media(5).unwrap();
    assert_eq!(fresh.reader().unwrap().size(), 11);
    verify_seeks(&mut live, &kept);
    assert_eq!(host.members(), 3);
}

#[cfg(windows)]
#[test]
fn audio_only_cast_streams_pcm_and_supports_forward_and_backward_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fixture.wav");
    let rate = 48_000_u16;
    let samples: Vec<u8> = (0..u32::from(rate) * 5)
        .flat_map(|i| ((i.wrapping_mul(73) % 2000) as i16 - 1000).to_le_bytes())
        .collect();
    let mut data = b"RIFF".to_vec();
    data.extend((36 + samples.len() as u32).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(u32::from(rate).to_le_bytes());
    data.extend((u32::from(rate) * 2).to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend((samples.len() as u32).to_le_bytes());
    data.extend(&samples);
    std::fs::write(&path, &data).unwrap();

    let audio = windows_audio::Audio::open(path).unwrap();
    let host = Room::publish(
        Kind::Server,
        nearby::Network::loopback(),
        Some(1500),
        |room| Catalog::audio(room, "Synthetic cast movie", audio),
    )
    .unwrap();
    let guest = Room::connect(Kind::Server, host.test_endpoint().unwrap(), code(&host)).unwrap();
    guest.select_media(1).unwrap();
    assert!(guest.audio_only());
    assert_eq!(guest.cast_position(), Some(1500));
    assert_eq!(guest.status()["items"][0]["title"], "Synthetic cast movie");
    let mut reader = guest.reader().unwrap();
    let mut buf = [0u8; 1021];
    // Exercise initial headers, distant seek, backwards seek, sequential bytes
    // and an unaligned request through the existing range transport.
    for pos in [0, 300_123, 80_007, 81_028, data.len() - 9] {
        let count = reader.read_at(pos as u64, &mut buf).unwrap();
        assert_eq!(&buf[..count], &data[pos..(pos + count)], "range at {pos}");
    }
}
