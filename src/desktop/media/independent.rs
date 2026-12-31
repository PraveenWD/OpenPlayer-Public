//! Second, independent decoder for the opt-in Android guest integration test.
//! Each guest pairs with a fresh code. The Windows decoder uses null sinks.
use super::{Playback, Player};
use crate::desktop::stream;
use open_player_core::party::{self, Room, ServerFile};
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

fn wait(player: &mut Player, ready: impl Fn(&Playback) -> bool) -> Playback {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let status = player.status();
        if !player.seeking() && ready(&status) {
            return status;
        }
        assert!(
            Instant::now() < end && !matches!(status.state, "error" | "ended"),
            "shared decoder did not settle: {status:?}"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

pub(in crate::desktop) fn verify(host: &Room, extra: ServerFile) {
    let endpoint = host.test_endpoint().unwrap();
    host.renew_code();
    let invite = Zeroizing::new(format!(
        "{}/{}",
        endpoint,
        host.status()["code"].as_str().unwrap()
    ));
    let guest = Room::join_server(&invite).unwrap();
    drop(invite);
    assert_eq!(host.members(), 2);
    assert!(host.status()["code"].is_null());
    assert_eq!(host.status()["devices"].as_array().unwrap().len(), 2);
    guest.select_media(1).unwrap();
    party::replace(Some(guest));
    let uri = stream::new_uri();
    let mut player = Player::new(0, Default::default()).unwrap();
    assert!(player.set("vo", "null") && player.set("ao", "null"));
    player
        .open(Path::new(&uri), 0, false, &Default::default())
        .unwrap();
    wait(&mut player, |s| {
        s.state == "playing" && s.seekable && s.audio.len() == 2 && s.subtitles.len() == 3
    });
    player.pause(true);
    player.seek(34_000);
    wait(&mut player, |s| {
        s.state == "paused" && s.time.abs_diff(34_000) < 90
    });
    player.seek_by(10_000);
    wait(&mut player, |s| s.time.abs_diff(44_000) < 90);
    player.seek_by(-10_000);
    wait(&mut player, |s| s.time.abs_diff(34_000) < 90);
    player.rate(1.25);
    assert!(player.select(true, 2));
    assert!(player.select(false, 1));
    let independent = |s: &Playback| {
        s.state == "paused"
            && s.time.abs_diff(34_000) < 100
            && s.audio.iter().any(|t| t.selected && t.id == 2)
            && s.subtitles.iter().any(|t| t.selected && t.id == 1)
    };
    wait(&mut player, independent);
    // The added title signals the Android guest to start its own controls test.
    host.add_media(vec![extra]).unwrap();
    let start = Instant::now();
    while host.members() == 2 {
        assert!(
            start.elapsed() < Duration::from_secs(150),
            "second guest did not leave"
        );
        let status = player.status();
        assert!(
            independent(&status),
            "another guest disturbed the paused selection: {status:?}"
        );
        assert!((player.real("speed") - 1.25).abs() < 0.001);
        thread::sleep(Duration::from_millis(100));
    }
    assert!(start.elapsed() > Duration::from_secs(1));
    assert_eq!(host.members(), 1);
    player.pause(false);
    wait(&mut player, |s| s.state == "playing" && s.time > 34_500);
    println!(
        "Two independent guests verified, 34 s, 1.25x, audio 2, subtitle 1, +/-10 s and resume after peer left"
    );
    player.stop();
    drop(player);
    party::replace(None);
}
