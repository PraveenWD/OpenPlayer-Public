//! A paused, silent still for formats missing from the Windows thumbnail
//! providers. No output window, temporary screenshot, or playback clock.
use super::{Api, Handle, INT64, c, path_string};
use crate::desktop::{render::Pixels, runtime, thumbnail};
use std::{
    ffi::{CStr, c_char, c_int},
    path::Path,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

// Layouts from mpv/client.h. Only read the member selected by the format tag.
#[repr(C)]
union Value {
    number: i64,
    text: *const c_char,
    fields: *const Fields,
    bytes: *const Bytes,
}
#[repr(C)]
struct Node {
    value: Value,
    format: c_int,
}
#[repr(C)]
struct Fields {
    len: c_int,
    values: *const Node,
    keys: *const *const c_char,
}
#[repr(C)]
struct Bytes {
    data: *const u8,
    len: usize,
}

struct Reader<'a>(&'a Api, Handle);
impl Drop for Reader<'_> {
    fn drop(&mut self) {
        // SAFETY: The reader owns the handle on this worker until this point.
        unsafe { (self.0.terminate_destroy)(self.1) };
    }
}

// SAFETY: The node must be a live result of mpv_command_ret from this client.
unsafe fn pixels(result: &Node, bound: usize, limit: usize) -> Option<Pixels> {
    const STRING: c_int = 1;
    const MAP: c_int = 8;
    const BYTE_ARRAY: c_int = 9;
    if result.format != MAP {
        return None;
    }
    // SAFETY: For a map, each non-null key has one node at the same index.
    // mpv owns this memory until free_node_contents after this copy.
    let map = unsafe { result.value.fields.as_ref()? };
    if !(5..=32).contains(&map.len) || map.keys.is_null() || map.values.is_null() {
        return None;
    }
    let field = |key: &CStr, expected| {
        (0..map.len as usize).find_map(|i| unsafe {
            let name = *map.keys.add(i);
            let val = &*map.values.add(i);
            (!name.is_null() && CStr::from_ptr(name) == key && val.format == expected)
                .then_some(&val.value)
        })
    };
    // SAFETY: Each union member is read only after matching its type.
    let number = |k| usize::try_from(unsafe { field(k, INT64)?.number }).ok();
    let (w, h, stride) = (number(c"w")?, number(c"h")?, number(c"stride")?);
    let format = unsafe { field(c"format", STRING)?.text };
    if format.is_null()
        || unsafe { CStr::from_ptr(format) } != c"bgr0"
        || !(1..=bound).contains(&w)
        || !(1..=bound).contains(&h)
        || !(4 * w..=4 * w + 256).contains(&stride)
    {
        return None;
    }
    let bytes = unsafe { field(c"data", BYTE_ARRAY)?.bytes.as_ref()? };
    if bytes.data.is_null() || bytes.len < stride * h {
        return None;
    }
    // SAFETY: The dimensions and stride are bounded by a fixed output size.
    let data = unsafe { std::slice::from_raw_parts(bytes.data, stride * h) };
    let longest = w.max(h);
    let scale = limit.min(longest);
    let (width, height) = ((w * scale / longest).max(1), (h * scale / longest).max(1));
    let mut bgra = Vec::with_capacity(4 * width * height);
    for y in 0..height {
        let line = &data[(y * h / height) * stride..][..4 * w];
        if width == w {
            bgra.extend_from_slice(line);
        } else {
            for x in 0..width {
                let p = (x * w / width) * 4;
                bgra.extend_from_slice(&line[p..p + 4]);
            }
        }
    }
    for p in bgra.as_chunks_mut::<4>().0 {
        p[3] = 255;
    }
    Some(Pixels {
        width: width as u32,
        height: height as u32,
        bgra,
    })
}

// Opening logos can outlast an entire initial buffer. Measure attempts in
// *decoded movie time*, never in time spent stalled on the same frame.
// After the first few seconds back off to at most two reads per minute.
#[derive(Default)]
struct PosterSamples {
    last_ms: Option<i64>,
    attempts: usize,
}

impl PosterSamples {
    fn due(&mut self, position_ms: i64) -> bool {
        const INTERVALS: [u64; 8] = [650, 1_500, 3_000, 5_000, 7_000, 10_000, 15_000, 20_000];
        if position_ms < 0 || self.attempts >= 16 {
            return false;
        }
        let step = INTERVALS.get(self.attempts).copied().unwrap_or(30_000);
        if position_ms.abs_diff(self.last_ms.unwrap_or_default()) < step {
            return false;
        }
        self.attempts += 1;
        self.last_ms = Some(position_ms);
        true
    }
}

/// One async request at a time. mpv returns only this player's decoded
/// image, never the window, desktop, controls or subtitle overlay.
#[derive(Default)]
pub(super) struct Poster {
    pending: Option<u64>,
    samples: PosterSamples,
    compact: bool,
    done: bool,
    image: Option<Pixels>,
}
impl Poster {
    pub(super) fn request(
        &mut self,
        api: &Api,
        handle: Handle,
        generation: u64,
        position_ms: i64,
        compact: bool,
    ) -> Option<Pixels> {
        if self.done || self.pending.is_some() {
            return None;
        }
        if let Some(image) = self.image.take() {
            self.done = true;
            return Some(image);
        }
        if !self.samples.due(position_ms) {
            return None;
        }
        self.compact = compact;
        let args = [
            c"screenshot-raw".as_ptr(),
            c"video".as_ptr(),
            c"bgr0".as_ptr(),
            ptr::null(),
        ];
        // SAFETY: mpv copies these NUL-terminated arguments during this call.
        if unsafe { (api.command_async)(handle, generation, args.as_ptr()) } >= 0 {
            self.pending = Some(generation)
        }
        None
    }
    pub(super) fn reply(&mut self, event: &super::Event) {
        if self.pending != Some(event.user_data) {
            return;
        }
        self.pending = None;
        if event.error < 0 || event.data.is_null() {
            return;
        }
        // SAFETY: mpv_event_command starts with a borrowed mpv_node.
        // Copy a small image now, before the next call to mpv_wait_event.
        if let Some(frame) = unsafe {
            pixels(
                &*event.data.cast::<Node>(),
                4096,
                if self.compact { 256 } else { 448 },
            )
        }
        .map(thumbnail::trim_bars)
        .filter(|pic| thumbnail::frame_score(pic) > 0)
        {
            self.image = Some(frame);
        }
    }
}

pub(in crate::desktop) fn decode(
    path: &Path,
    hero: bool,
    low: bool,
    playing: &AtomicBool,
) -> Option<Pixels> {
    if playing.load(Ordering::Relaxed)
        || path.to_str()?.starts_with(['\\', '/'])
        || !open_player_core::is_video(path)
    {
        return None;
    }
    let filename = c(&path_string(path).ok()?);
    let api = Api::load(&runtime::playback().ok()?).ok()?;
    let bound = match (hero, low) {
        (true, false) => 1280,
        (true, true) => 768,
        (false, false) => 448,
        (false, true) => 288,
    };
    // SAFETY: All calls use the client ABI, live NUL-terminated parameters,
    // and one owned handle. The frame is copied before freeing the result.
    unsafe {
        if (api.client_api_version)() >> 16 != 2 || playing.load(Ordering::Relaxed) {
            return None;
        }
        let command_ret = api
            ._module
            .get::<unsafe extern "C" fn(Handle, *const *const c_char, *mut Node) -> c_int>(
                b"mpv_command_ret",
            )
            .ok()?;
        let free = api
            ._module
            .get::<unsafe extern "C" fn(*mut Node)>(b"mpv_free_node_contents")
            .ok()?;
        let ctx = (api.create)();
        if ctx.is_null() {
            return None;
        }
        let _reader = Reader(&api, ctx);
        let filter = format!(
            "scale=w={bound}:h={bound}:force_original_aspect_ratio=decrease:force_divisible_by=2:reset_sar=1"
        );
        for (name, value) in [
            ("config", "no"),
            ("terminal", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("osc", "no"),
            ("access-references", "no"),
            ("ordered-chapters", "no"),
            ("load-unsafe-playlists", "no"),
            ("autoload-files", "no"),
            ("demuxer-lavf-o", "protocol_whitelist=file"),
            ("audio", "no"),
            ("sub", "no"),
            ("pause", "yes"),
            ("vo", "null"),
            ("idle", "yes"),
            ("keep-open", "yes"),
            ("osd-level", "0"),
            ("hwdec", "no"),
            ("vd-lavc-threads", if low { "1" } else { "2" }),
            ("cache", "no"),
            ("demuxer-readahead-secs", "0"),
            ("demuxer-max-bytes", "4MiB"),
            ("demuxer-max-back-bytes", "0"),
            ("hr-seek", "no"),
            ("start", "20%"),
            ("vf", filter.as_str()),
        ] {
            if (api.set_option_string)(ctx, c(name).as_ptr(), c(value).as_ptr()) < 0 {
                return None;
            }
        }
        let load = [
            c"loadfile".as_ptr(),
            filename.as_ptr(),
            c"replace".as_ptr(),
            ptr::null(),
        ];
        if (api.initialize)(ctx) < 0 || (api.command)(ctx, load.as_ptr()) < 0 {
            return None;
        }
        let until = Instant::now() + Duration::from_secs(2);
        let grab = [
            c"screenshot-raw".as_ptr(),
            c"video".as_ptr(),
            c"bgr0".as_ptr(),
            ptr::null(),
        ];
        // The first position is set by start above. Subsequent keyframes
        // share this paused handle and the original two-second deadline.
        thumbnail::best_frame(low, false, |percent| {
            if playing.load(Ordering::Relaxed) || Instant::now() >= until {
                return None;
            }
            if percent != 20 {
                let position = c(&percent.to_string());
                let seek = [
                    c"seek".as_ptr(),
                    position.as_ptr(),
                    c"absolute-percent+keyframes".as_ptr(),
                    ptr::null(),
                ];
                if (api.command)(ctx, seek.as_ptr()) < 0 {
                    return None;
                }
            }
            while !playing.load(Ordering::Relaxed) && Instant::now() < until {
                match (api.wait_event)(ctx, 0.04).as_ref()?.kind {
                    1 | 7 => return None, // shutdown or end of file
                    21 => break,          // playback restart after load or seek
                    _ => continue,
                }
            }
            if playing.load(Ordering::Relaxed) || Instant::now() >= until {
                return None;
            }
            let mut node = Node {
                value: Value { number: 0 },
                format: 0,
            };
            if command_ret(ctx, grab.as_ptr(), &mut node) < 0 {
                return None;
            }
            let image = pixels(&node, bound, bound);
            free(&mut node);
            image
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_budget_survives_black_intros_and_stalled_playback() {
        let mut samples = PosterSamples::default();
        assert!(!samples.due(0));
        assert!(samples.due(700));
        for _ in 0..1_000 {
            assert!(!samples.due(700));
        }
        let positions: Vec<_> = (800..=360_000)
            .step_by(100)
            .filter(|&ms| samples.due(ms))
            .collect();
        assert!(positions.iter().any(|&ms| (16_000..=19_000).contains(&ms)));
        assert!(positions.iter().any(|&ms| ms > 120_000));
        assert_eq!(positions.len(), 15);
        assert!(!samples.due(i64::MAX));
    }

    #[test]
    fn resume_and_backward_seek_can_capture_a_different_frame() {
        let mut samples = PosterSamples::default();
        assert!(samples.due(34_000));
        assert!(!samples.due(34_100));
        assert!(samples.due(24_100));
    }
    #[test]
    #[ignore = "requires a local video and the playback runtime"]
    fn fallback_still_is_bounded_and_silent() {
        let path = std::path::absolute(std::env::var_os("OPEN_PLAYER_TRACKS").unwrap()).unwrap();
        let busy = AtomicBool::new(true);
        assert!(decode(&path, true, false, &busy).is_none());
        busy.store(false, Ordering::Relaxed);
        for (hero, low, maximum) in [(true, false, 1280), (false, true, 288)] {
            let p = decode(&path, hero, low, &busy).expect("decoded frame");
            assert!(p.width.max(p.height) <= maximum);
            assert_eq!(p.bgra.len(), p.width as usize * p.height as usize * 4);
            assert!(p.bgra.as_chunks::<4>().0.iter().all(|v| v[3] == 255));
            assert!(p.bgra.as_chunks::<4>().0.iter().any(|v| v[1] > 48));
        }
    }
}
