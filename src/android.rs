//! Catalog and optional local stream adapters. Video and audio decoding stay native.
use jni::{
    JNIEnv,
    objects::{JClass, JString},
    sys::jstring,
};

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_request(
    mut env: JNIEnv,
    _class: JClass,
    input: JString,
) -> jstring {
    let result = match env.get_string(&input) {
        Ok(raw) => crate::bridge::execute(&String::from(raw)),
        Err(_) => return std::ptr::null_mut(),
    };
    env.new_string(result)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
// The native catalogue is also the cache for the packaged interface. No
// remote URL or user-supplied path is accepted by these image operations.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_saveShelf(
    mut env: JNIEnv,
    _: JClass,
    id: i64,
    imdb: JString,
    genres: JString,
    year: JString,
    released: JString,
    full: jni::sys::jboolean,
) {
    let (Ok(m), Ok(g), Ok(y), Ok(d)) = (
        env.get_string(&imdb),
        env.get_string(&genres),
        env.get_string(&year),
        env.get_string(&released),
    ) else {
        return;
    };
    if let Some(db) = crate::bridge::stream_catalog() {
        let _ = db.remember_shelf(
            id,
            &String::from(m),
            &String::from(g),
            &String::from(y),
            &String::from(d),
            full != 0,
        );
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_streamArtwork(
    mut env: JNIEnv,
    _: JClass,
    url: JString,
) -> jni::sys::jbyteArray {
    let bytes = env
        .get_string(&url)
        .ok()
        .map(String::from)
        .and_then(|url| crate::torrent::stream_artwork(&url, || true));
    bytes
        .and_then(|b| env.byte_array_from_slice(&b).ok())
        .map(|data| data.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_shelfImage(
    mut env: JNIEnv,
    _: JClass,
    id: i64,
    role: JString,
) -> jni::sys::jbyteArray {
    let bytes = (|| {
        let name = String::from(env.get_string(&role).ok()?);
        crate::bridge::stream_catalog()?.shelf_image(id, &name)
    })();
    bytes
        .and_then(|(_, bytes)| env.byte_array_from_slice(&bytes).ok())
        .map(|v| v.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_saveShelfImage(
    mut env: JNIEnv,
    _: JClass,
    id: i64,
    imdb: JString,
    role: JString,
    bytes: JByteArray,
) {
    let (Ok(m), Ok(r), Ok(data)) = (
        env.get_string(&imdb),
        env.get_string(&role),
        env.convert_byte_array(bytes),
    ) else {
        return;
    };
    if let Some(db) = crate::bridge::stream_catalog() {
        let _ = db.store_shelf_image(id, &String::from(m), &String::from(r), &data);
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_Catalog_clearShelves(
    _: JNIEnv,
    _: JClass,
    all: jni::sys::jboolean,
) {
    if let Some(db) = crate::bridge::stream_catalog() {
        let _ = if all != 0 {
            db.forget_shelves()
        } else {
            db.clear_shelf_images()
        };
    }
}
// Network transfers carry compressed file bytes only. The JNI adapter never
// has a reference to a decoded frame and never accepts paths from the UI.
use crate::party::{self, Room};
use jni::objects::{JByteArray, JIntArray};
use std::{
    fs::File,
    os::{
        fd::FromRawFd,
        unix::fs::{FileExt, MetadataExt},
    },
    path::Path,
    sync::Mutex,
};
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_scan(
    env: JNIEnv,
    _: JClass,
) -> jstring {
    env.new_string(party::discover().to_string())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_scanServers(
    env: JNIEnv,
    _: JClass,
) -> jstring {
    env.new_string(party::discover_servers().to_string())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_issue(_: JNIEnv, _: JClass, key: i64) {
    with_ticket(key, Room::renew_code);
}
static TICKET: Mutex<i64> = Mutex::new(0);
static READER: Mutex<Option<(i64, party::Stream)>> = Mutex::new(None);
fn current(key: i64) -> bool {
    key > 0 && TICKET.lock().is_ok_and(|serial| *serial == key)
}
// Hold the generation check until the room operation finishes. In particular,
// a cancelled folder worker must never append files to a replacement server.
fn with_ticket<T>(key: i64, action: impl FnOnce(&Room) -> T) -> Option<T> {
    let serial = TICKET.lock().ok()?;
    if key <= 0 || *serial != key {
        return None;
    }
    party::with_room(action)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_reserve(_: JNIEnv, _: JClass) -> i64 {
    if let Ok(mut serial) = TICKET.lock() {
        *serial = serial.wrapping_add(1).max(1);
        party::replace(None);
        return *serial;
    }
    0
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_start(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    fd: i32,
    arg: JString,
    audio_only: jni::sys::jboolean,
    chat: jni::sys::jboolean,
) -> jstring {
    // SAFETY: ParcelFileDescriptor.detachFd transfers ownership of this
    // descriptor, even if the connection request is subsequently cancelled.
    let source = (fd >= 0).then(|| unsafe { File::from_raw_fd(fd) });
    let fail = std::ptr::null_mut();
    if !current(key) {
        return fail;
    }
    let Ok(raw) = env.get_string(&arg) else {
        return fail;
    };
    let value = zeroize::Zeroizing::new(String::from(raw));
    let result = if let Some(file) = source {
        Room::host_media(file, &value, audio_only != 0)
    } else {
        Room::join(&value)
    };
    let Ok(room) = result else { return fail };
    if chat != 0 && room.enable_chat().is_err() {
        return fail;
    }
    activate(&env, key, room)
}

fn activate(env: &JNIEnv, key: i64, room: Room) -> jstring {
    let fail = std::ptr::null_mut();
    let Ok(body) = env.new_string(room.status().to_string()) else {
        return fail;
    };
    let Ok(serial) = TICKET.lock() else {
        return fail;
    };
    if *serial != key {
        return fail;
    }
    party::replace(Some(room));
    body.into_raw()
}

// Only a single display name crosses this boundary. The shared catalog's
// extension checks and title parser work without importing a location.
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_serverItem(
    mut env: JNIEnv,
    _: JClass,
    name: JString,
) -> jstring {
    let fail = std::ptr::null_mut();
    let Ok(raw) = env.get_string(&name) else {
        return fail;
    };
    let name = String::from(raw);
    let audio_only = crate::is_audio(Path::new(&name));
    if name.starts_with('.')
        || name.contains(['/', '\\', ':'])
        || name.chars().any(char::is_control)
        || (!audio_only && !crate::is_video(Path::new(&name)))
    {
        return fail;
    }
    let (title, season, episode) = crate::parse_name(&name);
    let title = match (season, episode) {
        (Some(s), Some(e)) => format!("{title} · S{s:02} E{e:02}"),
        _ => title,
    };
    let title: String = title.chars().take(180).collect();
    env.new_string(serde_json::json!({"title":title.trim(), "audioOnly":audio_only}).to_string())
        .map_or(fail, |s| s.into_raw())
}

// Check both when staging the review list and again immediately before
// advertising. Java's Os.fcntlInt is unavailable before Android 11.
fn server_file(fd: i32) -> Option<(File, u64)> {
    // SAFETY: F_DUPFD_CLOEXEC takes an integer argument. It either returns
    // a new descriptor owned here, or fails without affecting the original.
    let copy = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
    if copy < 0 {
        return None;
    }
    // SAFETY: the successful duplication above transferred ownership.
    let file = unsafe { File::from_raw_fd(copy) };
    // SAFETY: F_GETFL takes no further arguments and file is still live.
    let flags = unsafe { libc::fcntl(copy, libc::F_GETFL) };
    let meta = file.metadata().ok()?;
    if flags < 0
        || flags & libc::O_ACCMODE != libc::O_RDONLY
        || !meta.is_file()
        || meta.nlink() != 1
        || meta.len() == 0
    {
        return None;
    }
    let mut prefix = [0u8; 4096];
    let read = file.read_at(&mut prefix, 0).ok()?;
    party::media_signature(&prefix[..read]).then_some((file, meta.len()))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_serverFileSize(
    _: JNIEnv,
    _: JClass,
    fd: i32,
) -> i64 {
    server_file(fd).map_or(-1, |(_, size)| size as i64)
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct SharedLabel {
    id: u32,
    title: String,
    folder: String,
    audio_only: bool,
    bytes: u64,
}

// Initial shares and live additions use the same file checks. No caller can
// replace a reviewed item by specifying an existing identifier in the batch.
fn reviewed_files(
    env: &mut JNIEnv,
    descriptors: JIntArray,
    manifest: JString,
) -> Option<Vec<party::ServerFile>> {
    let Ok(count @ 1..=128) = env.get_array_length(&descriptors) else {
        return None;
    };
    let raw = env.get_string(&manifest).ok()?;
    let labels: Vec<SharedLabel> = serde_json::from_str(&String::from(raw)).ok()?;
    let mut fds = vec![-1; count as usize];
    if labels.len() != fds.len() || env.get_int_array_region(&descriptors, 0, &mut fds).is_err() {
        return None;
    }
    let mut files = Vec::with_capacity(labels.len());
    for (fd, label) in fds.into_iter().zip(labels) {
        let (file, size) = server_file(fd)?;
        if label.id as usize != files.len() + 1 || size != label.bytes {
            return None;
        }
        files.push(party::ServerFile {
            file,
            title: label.title,
            folder: label.folder,
            audio_only: label.audio_only,
        });
    }
    Some(files)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_hostStream(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    stream: i64,
    title: JString,
    at: i64,
    audio_only: jni::sys::jboolean,
    chat: jni::sys::jboolean,
) -> jstring {
    let fail = std::ptr::null_mut();
    if !current(key) || stream <= 0 || at < -1 || at >= 0 && chat != 0 {
        return fail;
    }
    let Ok(label) = env.get_string(&title).map(String::from) else {
        return fail;
    };
    let Ok(room) = Room::host_stream(
        stream as u64,
        &label,
        (at >= 0).then_some(at),
        audio_only != 0,
    ) else {
        return fail;
    };
    if chat != 0 && room.enable_chat().is_err() {
        return fail;
    }
    activate(&env, key, room)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_hostCast(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    fd: i32,
    title: JString,
    at: i64,
    audio_only: jni::sys::jboolean,
) -> jstring {
    let fail = std::ptr::null_mut();
    if !current(key) {
        return fail;
    }
    let Ok(label) = env.get_string(&title).map(String::from) else {
        return fail;
    };
    let Some((file, _)) = server_file(fd) else {
        return fail;
    };
    let Ok(room) = Room::host_cast_media(file, &label, at, audio_only != 0) else {
        return fail;
    };
    activate(&env, key, room)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_hostServer(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    descriptors: JIntArray,
    manifest: JString,
) -> jstring {
    let fail = std::ptr::null_mut();
    if !current(key) {
        return fail;
    }
    let Some(files) = reviewed_files(&mut env, descriptors, manifest) else {
        return fail;
    };
    if !current(key) {
        return fail;
    }
    let Ok(room) = Room::host_server(files) else {
        return fail;
    };
    activate(&env, key, room)
}

fn server_command(key: i64, op: impl FnOnce(&Room) -> bool) -> jni::sys::jboolean {
    with_ticket(key, |room| {
        room.is_server() && !room.is_guest() && room.alive() && op(room)
    })
    .unwrap_or(false) as jni::sys::jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_addServerMedia(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    descriptors: JIntArray,
    manifest: JString,
) -> jni::sys::jboolean {
    if !current(key) {
        return 0;
    }
    let Some(files) = reviewed_files(&mut env, descriptors, manifest) else {
        return 0;
    };
    server_command(key, |room| room.add_media(files).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_removeServerMedia(
    env: JNIEnv,
    _: JClass,
    key: i64,
    media: JIntArray,
) -> jni::sys::jboolean {
    let Ok(count @ 1..=128) = env.get_array_length(&media) else {
        return 0;
    };
    let mut ids = vec![0; count as usize];
    if env.get_int_array_region(&media, 0, &mut ids).is_err() || ids.iter().any(|&id| id <= 0) {
        return 0;
    }
    let ids: Vec<u32> = ids.into_iter().map(|id| id as u32).collect();
    server_command(key, |room| room.remove_media(&ids).is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_kickServerDevice(
    _: JNIEnv,
    _: JClass,
    key: i64,
    device: i32,
) -> jni::sys::jboolean {
    server_command(key, |room| {
        device > 0 && room.disconnect_device(device as u32).is_ok()
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_cancelServerCode(
    _: JNIEnv,
    _: JClass,
    key: i64,
) -> jni::sys::jboolean {
    server_command(key, |room| room.cancel_code().is_ok())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_joinServer(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    invite: JString,
) -> jstring {
    let fail = std::ptr::null_mut();
    if !current(key) {
        return fail;
    }
    let Ok(raw) = env.get_string(&invite) else {
        return fail;
    };
    let value = zeroize::Zeroizing::new(String::from(raw));
    let Ok(room) = Room::join_server(&value) else {
        return fail;
    };
    activate(&env, key, room)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_followCast(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    room: JString,
    device: i64,
) -> jni::sys::jboolean {
    let Ok(id) = env.get_string(&room).map(String::from) else {
        return 0;
    };
    let Ok(device) = u32::try_from(device) else {
        return 0;
    };
    with_ticket(key, |r| r.follow_cast(&id, device).is_ok()).unwrap_or(false) as u8
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_castPause(
    _: JNIEnv,
    _: JClass,
    key: i64,
    paused: jni::sys::jboolean,
) {
    with_ticket(key, |room| room.cast_pause(paused != 0));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_castSeek(
    _: JNIEnv,
    _: JClass,
    key: i64,
    position: i64,
) {
    with_ticket(key, |room| room.cast_seek(position));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_castTick(
    env: JNIEnv,
    _: JClass,
    key: i64,
    position: i64,
    playing: u8,
    rate: f64,
) -> jstring {
    let Some(data) = with_ticket(key, |r| r.cast_tick(position, playing != 0, rate)) else {
        return std::ptr::null_mut();
    };
    if data == party::Adjustment::default() {
        return std::ptr::null_mut();
    }
    env.new_string(serde_json::json!(data).to_string())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_pollServer(
    env: JNIEnv,
    _: JClass,
    key: i64,
    changes: i64,
) -> jstring {
    // A device can be replaced without changing the count. The generation also
    // covers edits to the catalogue. Negative values request a fresh snapshot.
    let response = with_ticket(key, |room| {
        if !room.is_server() || !room.alive() {
            None
        } else if room.code_changed() || changes < 0 || room.changes() != changes as u64 {
            Some(room.status().to_string())
        } else {
            Some(String::new())
        }
    });
    response
        .flatten()
        .and_then(|s| env.new_string(s).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_selectMedia(
    _: JNIEnv,
    _: JClass,
    key: i64,
    media_id: i32,
    listen_only: u8,
) -> i64 {
    let Ok(mut serial) = TICKET.lock() else {
        return 0;
    };
    if key <= 0
        || *serial != key
        || media_id <= 0
        || party::with_room(|room| {
            room.select_media_for_playback(media_id as u32, listen_only != 0)
                .is_ok()
        }) != Some(true)
    {
        return 0;
    }
    // An old decoder may still have a pending read. Give each selection a
    // different ticket, without dropping the authenticated room.
    *serial = serial.wrapping_add(1).max(1);
    if let Ok(mut reader) = READER.try_lock() {
        *reader = None;
    }
    *serial
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_leave(_: JNIEnv, _: JClass, key: i64) {
    if let Ok(mut serial) = TICKET.lock()
        && *serial == key
    {
        *serial = serial.wrapping_add(1).max(1);
        party::replace(None);
        if let Ok(mut reader) = READER.try_lock() {
            *reader = None;
        }
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_transport(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    message: JString,
) {
    let Ok(raw) = env.get_string(&message) else {
        return;
    };
    let input = String::from(raw);
    if input.len() <= 768
        && let Ok(data) = serde_json::from_str(&input)
    {
        with_ticket(key, |room| room.transport(&data).is_ok());
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_sync(
    env: JNIEnv,
    _: JClass,
    key: i64,
    position: i64,
    playing: u8,
    rate: f64,
    changes: i64,
) -> jstring {
    let data = with_ticket(key, |room| {
        if room.is_server() || !room.alive() {
            return None;
        }
        let mut data = serde_json::json!(room.sync(position, playing != 0, rate));
        if room.code_changed() || changes < 0 || changes as u64 != room.changes() {
            data["party"] = room.status();
        }
        Some(data.to_string())
    })
    .flatten();
    data.and_then(|s| env.new_string(s).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_length(
    _: JNIEnv,
    _: JClass,
    key: i64,
) -> i64 {
    if key < 0 {
        return crate::torrent::reader(key.unsigned_abs()).map_or(-1, |r| r.size() as i64);
    }
    stream_for(key).map_or(-1, |s| s.size() as i64)
}

fn stream_for(key: i64) -> Option<party::Stream> {
    // Keep selectMedia from changing the source between validation and open.
    let serial = TICKET.lock().ok()?;
    if key <= 0 || *serial != key {
        return None;
    }
    party::open_stream().ok()
}
thread_local! {
    static BUFFER: std::cell::RefCell<Vec<u8>>=std::cell::RefCell::new(vec![0;64*1024]);
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_LocalSession_read(
    env: JNIEnv,
    _: JClass,
    key: i64,
    position: i64,
    out: JByteArray,
    off: i32,
    len: i32,
) -> i32 {
    if position < 0 || off < 0 || len < 0 {
        return -1;
    }
    if key < 0 {
        let Some(reader) = crate::torrent::reader(key.unsigned_abs()) else {
            return -1;
        };
        return copy_read(&env, out, off, len, |buffer| {
            reader.read_at(position as u64, buffer)
        });
    }
    if !current(key) {
        return -1;
    }
    let Ok(mut reader) = READER.lock() else {
        return -1;
    };
    if reader.as_ref().is_none_or(|(k, _)| *k != key) {
        let Some(stream) = stream_for(key) else {
            return -1;
        };
        *reader = Some((key, stream));
    }
    let Some((_, stream)) = reader.as_mut() else {
        return -1;
    };
    let result = copy_read(&env, out, off, len, |buffer| {
        stream.read_at(position as u64, buffer)
    });
    if !current(key) {
        *reader = None;
        return -1;
    }
    result
}

fn copy_read(
    env: &JNIEnv,
    out: JByteArray,
    off: i32,
    len: i32,
    read: impl FnOnce(&mut [u8]) -> std::io::Result<usize>,
) -> i32 {
    BUFFER.with(|buf| {
        let mut buf = buf.borrow_mut();
        let size = buf.len().min(len as usize);
        let Ok(n) = read(&mut buf[..size]) else {
            return -1;
        };
        // SAFETY: u8 and jbyte (i8) have identical size and alignment. JNI
        // copies the slice synchronously and checks the target bounds.
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<i8>(), n) };
        if env.set_byte_array_region(&out, off, bytes).is_err() {
            return -1;
        }
        n as i32
    })
}

fn protected(env: &mut JNIEnv, class: &JClass, bytes: &[u8], seal: bool) -> Option<Vec<u8>> {
    use jni::objects::JValue;
    let input = env.byte_array_from_slice(bytes).ok()?;
    let output = env
        .call_static_method(
            class,
            "protect",
            "([BZ)[B",
            &[JValue::Object(&input), JValue::Bool(u8::from(seal))],
        )
        .ok()?
        .l()
        .ok()?;
    if output.is_null() {
        return None;
    }
    env.convert_byte_array(JByteArray::from(output)).ok()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_remember(
    mut env: JNIEnv,
    class: JClass,
    key: i64,
    slot: i32,
) -> i64 {
    let Ok(pending) = PENDING_TORRENT.lock() else {
        return 0;
    };
    let Some(info) = pending.as_ref().filter(|v| v.token() == key as u64) else {
        return 0;
    };
    crate::bridge::stream_catalog()
        .and_then(|mut db| {
            db.remember_stream(info, slot as u32, |b| protected(&mut env, &class, b, true))
                .ok()
        })
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_saveCover(
    mut env: JNIEnv,
    class: JClass,
    id: i64,
    bytes: JByteArray,
) -> jni::sys::jboolean {
    env.convert_byte_array(bytes)
        .ok()
        .and_then(|data| {
            crate::bridge::stream_catalog()?
                .save_stream_cover(id, &data, |v| protected(&mut env, &class, v, true))
        })
        .is_some() as jni::sys::jboolean
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_loadCover(
    mut env: JNIEnv,
    class: JClass,
    id: i64,
) -> jni::sys::jbyteArray {
    crate::bridge::stream_catalog()
        .and_then(|db| db.stream_card(id, |v| protected(&mut env, &class, v, false)))
        .and_then(|(_, bytes)| env.byte_array_from_slice(&bytes).ok())
        .map(|array| array.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn stream_cache_dir(env: &mut JNIEnv, folder: JString) -> Option<std::path::PathBuf> {
    if folder.is_null() {
        return None;
    }
    let path = std::path::PathBuf::from(String::from(env.get_string(&folder).ok()?));
    path.is_absolute().then_some(path)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_reopen(
    mut env: JNIEnv,
    class: JClass,
    id: i64,
    ram: jni::sys::jboolean,
    compact: jni::sys::jboolean,
    folder: JString,
) -> i64 {
    let Some((meta, slot)) = crate::bridge::stream_catalog()
        .and_then(|db| db.saved_stream(id, |b| protected(&mut env, &class, b, false)))
    else {
        return 0;
    };
    let key = meta.token();
    let meta = meta.buffering(ram != 0, compact != 0, stream_cache_dir(&mut env, folder));
    if crate::torrent::start(meta, slot, key).is_err() {
        return 0;
    }
    key as i64
}

static PENDING_TORRENT: Mutex<Option<crate::torrent::Torrent>> = Mutex::new(None);
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_inspect(
    env: JNIEnv,
    _: JClass,
    bytes: JByteArray,
) -> jstring {
    let fail = std::ptr::null_mut();
    if !env
        .get_array_length(&bytes)
        .is_ok_and(|n| n > 0 && n as usize <= crate::torrent::MAX_BYTES)
    {
        return fail;
    }
    let Ok(raw) = env.convert_byte_array(&bytes) else {
        return fail;
    };
    store_stream(&env, crate::torrent::Torrent::parse(&raw), None)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_reserveLookup(
    _: JNIEnv,
    _: JClass,
) -> i64 {
    crate::torrent::new_lookup() as i64
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_cancelLookup(
    _: JNIEnv,
    _: JClass,
    key: i64,
) {
    crate::torrent::cancel_lookup(key as u64);
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_resolve(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    input: JString,
) -> jstring {
    let Ok(text) = env.get_string(&input).map(String::from) else {
        return std::ptr::null_mut();
    };
    let result = crate::torrent::resolve_link(&text, key as u64);
    store_stream(&env, result, Some(key as u64))
}

fn store_stream(
    env: &JNIEnv,
    result: Result<crate::torrent::Torrent, &'static str>,
    lookup: Option<u64>,
) -> jstring {
    let fail = std::ptr::null_mut();
    let response = match result {
        Ok(torrent) => {
            let view = torrent.view();
            let Ok(mut pending) = PENDING_TORRENT.lock() else {
                return fail;
            };
            if lookup.is_some_and(|id| !crate::torrent::lookup_current(id)) {
                return fail;
            }
            *pending = Some(torrent);
            view
        }
        Err(error) => serde_json::json!({"error":error}),
    };
    env.new_string(response.to_string())
        .map_or(fail, |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_begin(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    id: i32,
    ram: jni::sys::jboolean,
    compact: jni::sys::jboolean,
    folder: JString,
) -> jstring {
    let fail = std::ptr::null_mut();
    if key <= 0 || id <= 0 {
        return fail;
    }
    let Ok(mut pending) = PENDING_TORRENT.lock() else {
        return fail;
    };
    let Some(info) = pending.as_ref().filter(|v| v.token() == key as u64) else {
        return fail;
    };
    let Some(title) = info.title(id as u32) else {
        return fail;
    };
    let Ok(label) = env.new_string(title) else {
        return fail;
    };
    let Some(meta) = pending.take() else {
        return fail;
    };
    let meta = meta.buffering(ram != 0, compact != 0, stream_cache_dir(&mut env, folder));
    if crate::torrent::start(meta, id as u32, key as u64).is_err() {
        return fail;
    }
    label.into_raw()
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_setBackground(
    _: JNIEnv,
    _: JClass,
    key: i64,
    away: u8,
) {
    if let Some(reader) = u64::try_from(key).ok().and_then(crate::torrent::reader) {
        reader.background(away != 0);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_seekHint(
    _: JNIEnv,
    _: JClass,
    key: i64,
    offset: i64,
) {
    if let Ok(pos) = u64::try_from(offset)
        && let Some(reader) = u64::try_from(key).ok().and_then(crate::torrent::reader)
    {
        reader.seek_hint(pos);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_tunePlayback(
    _: JNIEnv,
    _: JClass,
    key: i64,
    duration: i64,
    compact: u8,
) {
    if let Some(reader) = u64::try_from(key).ok().and_then(crate::torrent::reader) {
        reader.tune_playback(duration, compact != 0);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_interruptedAtEnd(
    _: JNIEnv,
    _: JClass,
    key: i64,
    position: i64,
    duration: i64,
) -> jni::sys::jboolean {
    u64::try_from(key)
        .ok()
        .and_then(crate::torrent::reader)
        .is_none_or(|reader| reader.interrupted_at_end(position, duration))
        .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_opening(
    env: JNIEnv,
    _: JClass,
    key: i64,
) -> jstring {
    let stage = u64::try_from(key)
        .ok()
        .and_then(crate::torrent::reader)
        .map_or("Opening stream…", |r| r.opening_message());
    env.new_string(stage)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_failure(
    env: JNIEnv,
    _: JClass,
    key: i64,
) -> jstring {
    let reason = u64::try_from(key)
        .ok()
        .and_then(crate::torrent::reader)
        .map_or("Stream unavailable. Try again.", |r| r.failure_message());
    env.new_string(reason)
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_release(
    _: JNIEnv,
    _: JClass,
    key: i64,
) {
    if key <= 0 {
        return;
    }
    if let Ok(mut pending) = PENDING_TORRENT.lock()
        && pending.as_ref().is_some_and(|v| v.token() == key as u64)
    {
        *pending = None;
    }
    crate::torrent::stop(key as u64);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_proxy(
    mut env: JNIEnv,
    class: JClass,
    address: JString,
    user: JString,
    pass: JString,
) -> jstring {
    use crate::torrent;
    use zeroize::Zeroizing;
    let mut apply = || -> Result<(), &'static str> {
        let invalid = "Could not configure the stream proxy.";
        let db = crate::bridge::stream_catalog().ok_or(invalid)?;
        if address.is_null() {
            torrent::restore_proxy(&db, |b| protected(&mut env, &class, b, false));
            return Ok(());
        }
        let endpoint = Zeroizing::new(
            env.get_string(&address)
                .map(String::from)
                .map_err(|_| invalid)?,
        );
        let name = Zeroizing::new(
            env.get_string(&user)
                .map(String::from)
                .map_err(|_| invalid)?,
        );
        let secret = Zeroizing::new(
            env.get_string(&pass)
                .map(String::from)
                .map_err(|_| invalid)?,
        );
        torrent::configure_proxy(&db, &endpoint, &name, &secret, |b| {
            protected(&mut env, &class, b, true)
        })
    };
    let result = apply().err();
    stream_proxy_status(&env, result)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_proxyOnly(
    env: JNIEnv,
    _: JClass,
    enabled: jni::sys::jboolean,
) -> jstring {
    let result = crate::bridge::stream_catalog()
        .ok_or("Could not open stream privacy settings.")
        .and_then(|db| crate::torrent::set_proxy_only(&db, enabled != 0));
    stream_proxy_status(&env, result.err())
}

fn stream_proxy_status(env: &JNIEnv, result: Option<&str>) -> jstring {
    use crate::torrent;
    let json = serde_json::json!({"ready":torrent::proxy_ready(),"only":torrent::proxy_only(),"error":result});
    env.new_string(json.to_string())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_review(
    mut env: JNIEnv,
    class: JClass,
    id: i64,
) -> jstring {
    let saved = crate::bridge::stream_catalog()
        .and_then(|db| db.saved_stream(id, |b| protected(&mut env, &class, b, false)));
    let result = saved
        .and_then(|(mut info, slot)| info.review_slot(slot).then_some(info))
        .ok_or(crate::torrent::PROXY_REQUIRED);
    store_stream(&env, result, None)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_magnetOnce(
    mut env: JNIEnv,
    _: JClass,
    key: i64,
    input: JString,
) -> jstring {
    let Ok(text) = env.get_string(&input).map(String::from) else {
        return std::ptr::null_mut();
    };
    let result = crate::torrent::resolve_magnet_once(&text, key as u64);
    store_stream(&env, result, Some(key as u64))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_openplayer_app_TorrentStream_route(
    _: JNIEnv,
    _: JClass,
    key: i64,
    slot: i32,
    allow: jni::sys::jboolean,
) -> jni::sys::jboolean {
    let Ok(mut pending) = PENDING_TORRENT.lock() else {
        return 0;
    };
    let Some(info) = pending
        .as_mut()
        .filter(|v| v.token() == key as u64 && v.title(slot as u32).is_some())
    else {
        return 0;
    };
    u8::from(info.choose_route(allow != 0).is_ok())
}
