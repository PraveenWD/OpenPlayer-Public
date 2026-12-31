//! libmpv's read-only stream ABI. The decoder uses a private local scheme.
//! Connection details never appear in media URLs or command strings.
use open_player_core::{party, torrent};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::path::Path;
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
pub const URI: &str = "opsession://selected-video";
// A guest has one synthetic library ID. Bind each decoder to a distinct
// opening so that a delayed mpv open, read, EOF or failure cannot cross a
// media switch, even when the same guest selects the same title twice.
static GENERATION: AtomicU64 = AtomicU64::new(0);
pub(super) fn new_uri() -> String {
    let generation = GENERATION.fetch_add(1, Ordering::AcqRel) + 1;
    torrent::stop(generation - 1);
    format!("{URI}/{generation}")
}
pub(super) fn invalidate() {
    torrent::stop(GENERATION.fetch_add(1, Ordering::AcqRel));
}
pub(super) fn current_reader() -> Option<torrent::Reader> {
    torrent::reader(GENERATION.load(Ordering::Acquire))
}
pub(super) fn current_ticket() -> Option<u64> {
    let key = GENERATION.load(Ordering::Acquire);
    torrent::reader(key).map(|_| key)
}
pub(super) fn streaming() -> bool {
    current_reader().is_some()
}
pub(super) fn is_current(generation: u64) -> bool {
    generation == GENERATION.load(Ordering::Acquire) || cfg!(test) && generation == 0
}
fn parse(uri: &str) -> Option<u64> {
    // The decoder probe creates an isolated loopback Watch Party with no UI.
    #[cfg(test)]
    if uri == URI {
        return Some(0);
    }
    let suffix = uri.strip_prefix(URI)?.strip_prefix('/')?;
    if suffix.starts_with('0') || !suffix.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    suffix.parse().ok()
}
pub(super) fn generation(file: &Path) -> Option<u64> {
    parse(file.to_str()?)
}

type Cookie = *mut c_void;
pub type Open = unsafe extern "C" fn(Cookie, *mut c_char, *mut Info) -> c_int;
#[repr(C)]
pub struct Info {
    cookie: Cookie,
    read: Option<unsafe extern "C" fn(Cookie, *mut c_char, u64) -> i64>,
    seek: Option<unsafe extern "C" fn(Cookie, i64) -> i64>,
    size: Option<unsafe extern "C" fn(Cookie) -> i64>,
    close: Option<unsafe extern "C" fn(Cookie)>,
    cancel: Option<unsafe extern "C" fn(Cookie)>,
}
enum Input {
    Party(party::Stream),
    Torrent(torrent::Reader),
}
impl Input {
    fn size(&self) -> u64 {
        match self {
            Self::Party(v) => v.size(),
            Self::Torrent(v) => v.size(),
        }
    }
    fn read_at(&mut self, pos: u64, out: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Party(v) => v.read_at(pos, out),
            Self::Torrent(v) => v.read_at(pos, out),
        }
    }
}
struct Cursor {
    generation: u64,
    stream: Input,
    position: u64,
}
pub unsafe extern "C" fn open(_: Cookie, uri: *mut c_char, info: *mut Info) -> c_int {
    if uri.is_null() || info.is_null() {
        return -1;
    }
    // SAFETY: mpv passes a NUL-terminated URI and a writable callback table.
    let Some(generation) = unsafe { CStr::from_ptr(uri) }.to_str().ok().and_then(parse) else {
        return -1;
    };
    // new_uri runs while the selected media is pinned by the same room lock.
    if !is_current(generation) {
        return -1;
    }
    let Some(stream) = torrent::reader(generation).map(Input::Torrent).or_else(|| {
        party::with_room(|room| {
            if !is_current(generation) || generation == 0 && room.is_server() {
                return None;
            }
            room.reader().ok().map(Input::Party)
        })
        .flatten()
    }) else {
        return -1;
    };
    let state = Box::new(Mutex::new(Cursor {
        generation,
        stream,
        position: 0,
    }));
    unsafe {
        info.write(Info {
            cookie: Box::into_raw(state).cast(),
            read: Some(read),
            seek: Some(seek),
            size: Some(size),
            close: Some(close),
            cancel: None,
        })
    }
    0
}
// SAFETY: each cookie is created by open above. mpv completes all reads
// before closing a stream and invokes close exactly once.
unsafe extern "C" fn read(cookie: Cookie, buf: *mut c_char, n: u64) -> i64 {
    if n == 0 {
        return 0;
    }
    if buf.is_null() || cookie.is_null() {
        return -1;
    }
    let out =
        unsafe { std::slice::from_raw_parts_mut(buf.cast::<u8>(), n.min(512 * 1024) as usize) };
    let Ok(mut cursor) = unsafe { &*cookie.cast::<Mutex<Cursor>>() }.lock() else {
        return -1;
    };
    if !is_current(cursor.generation) {
        return -1;
    }
    let at = cursor.position;
    let Ok(n) = cursor.stream.read_at(at, out) else {
        return -1;
    };
    if !is_current(cursor.generation) {
        return -1;
    }
    cursor.position += n as u64;
    n as i64
}
unsafe extern "C" fn size(cookie: Cookie) -> i64 {
    unsafe { &*cookie.cast::<Mutex<Cursor>>() }
        .lock()
        .ok()
        .filter(|c| is_current(c.generation))
        .map_or(-1, |c| c.stream.size() as i64)
}
unsafe extern "C" fn seek(cookie: Cookie, offset: i64) -> i64 {
    let Ok(mut cursor) = unsafe { &*cookie.cast::<Mutex<Cursor>>() }.lock() else {
        return -1;
    };
    if !is_current(cursor.generation) || offset < 0 || offset as u64 > cursor.stream.size() {
        return -1;
    }
    if let Input::Torrent(reader) = &cursor.stream {
        reader.seek_hint(offset as u64);
    }
    cursor.position = offset as u64;
    offset
}
unsafe extern "C" fn close(cookie: Cookie) {
    unsafe { drop(Box::from_raw(cookie.cast::<Mutex<Cursor>>())) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guest_decoders_use_canonical_unique_openings() {
        for bad in [
            "0",
            "01",
            "+1",
            "",
            "12/2",
            "1?x=1",
            "1#x",
            "1 ",
            "-1",
            "18446744073709551616",
        ] {
            assert_eq!(parse(&format!("{URI}/{bad}")), None);
        }
        assert_eq!(parse("file:///1"), None);
        let first = new_uri();
        let second = new_uri();
        let old = generation(Path::new(&first)).unwrap();
        let current = generation(Path::new(&second)).unwrap();
        assert_ne!(old, current);
        assert!(!is_current(old));
        assert!(is_current(current));
        invalidate();
        assert!(!is_current(current));
    }
}
