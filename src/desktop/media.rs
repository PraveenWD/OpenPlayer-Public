//! The native playback ABI. Player objects stay on the decoder worker.
mod filters;
#[cfg(all(test, feature = "session-tests"))]
pub(super) mod independent;
pub(super) mod still;
pub(super) use filters::CUSTOM_EQ;
use libloading::os::windows::{
    LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, Library,
};
use serde::Serialize;
use std::{
    cell::OnceCell,
    collections::HashSet,
    ffi::{CStr, CString, c_char, c_int, c_uint, c_void},
    path::Path,
};

type Handle = *mut c_void;
const FLAG: c_int = 3;
const INT64: c_int = 4;
const DOUBLE: c_int = 5;

#[repr(C)]
struct Event {
    kind: c_int,
    error: c_int,
    user_data: u64,
    data: *const c_void,
}

#[repr(C)]
struct Hook {
    name: *const c_char,
    id: u64,
}

const PRELOAD: u64 = 1;

// Leave headroom for the 2x gesture. Windows may report 59 for a 59.94 Hz
// display, so allow one Hz for rounding. No changes to timing or content.
fn exceeds_refresh(source_fps: f64, refresh_hz: u32) -> bool {
    refresh_hz > 1 && source_fps.is_finite() && source_fps * 2. > f64::from(refresh_hz) + 1.
}

// A visible child swapchain can block on desktop composition even with
// Present(0). Choose immediate blits only for high-rate SDR presentation.
// Preserve the normal flip chain for HDR, unknown outputs and normal films.
fn needs_blit(surface: isize, fps: f64) -> bool {
    use windows::{
        Win32::{
            Foundation::HWND,
            Graphics::{
                Dxgi::{
                    Common::DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709, CreateDXGIFactory1,
                    IDXGIFactory1, IDXGIOutput6,
                },
                Gdi::{
                    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW, GetMonitorInfoW,
                    MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromWindow,
                },
            },
        },
        core::{Interface, PCWSTR},
    };
    if !fps.is_finite() || fps <= 0. {
        return false;
    }
    // SAFETY: The event loop owns the window throughout playback. The display
    // name is read only after a successful query, and all DXGI interfaces are
    // scoped to the decoder thread. A hot-unplug leaves the default in place.
    unsafe {
        let monitor = MonitorFromWindow(HWND(surface as *mut c_void), MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
            return false;
        }
        let mut mode = DEVMODEW {
            dmSize: size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        if !EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
        .as_bool()
            || !exceeds_refresh(fps, mode.dmDisplayFrequency)
        {
            return false;
        }
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return false;
        };
        for index in 0..32 {
            let Ok(adapter) = factory.EnumAdapters1(index) else {
                break;
            };
            for port in 0..32 {
                let Ok(output) = adapter.EnumOutputs(port) else {
                    break;
                };
                let Ok(desc) = output.cast::<IDXGIOutput6>().and_then(|o| o.GetDesc1()) else {
                    continue;
                };
                if desc.Monitor == monitor {
                    return desc.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709;
                }
            }
        }
    }
    false
}

macro_rules! client {
    ($($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) -> $ret,)+
            _module: Library,
        }
        impl Api {
            fn load(path:&Path) -> Result<Self, libloading::Error> {
                // SAFETY: Only load an absolute path. Signatures follow mpv/client.h.
                // The module stays alive until after terminate_destroy returns.
                unsafe {
                    let module = Library::load_with_flags(
                        path, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS
                    )?;
                    Ok(Self {
                        $($name:*module.get(concat!("mpv_",stringify!($name)).as_bytes())?,)+
                        _module:module,
                    })
                }
            }
        }
    }
}

client! {
    client_api_version() -> c_uint;
    create() -> Handle;
    initialize(Handle) -> c_int;
    hook_add(Handle,u64,*const c_char,c_int) -> c_int;
    hook_continue(Handle,u64) -> c_int;
    stream_cb_add_ro(Handle,*const c_char,*mut c_void,super::stream::Open) -> c_int;
    set_option_string(Handle,*const c_char,*const c_char) -> c_int;
    set_option(Handle,*const c_char,c_int,*mut c_void) -> c_int;
    command(Handle,*const *const c_char) -> c_int;
    command_async(Handle,u64,*const *const c_char) -> c_int;
    set_property_string(Handle,*const c_char,*const c_char) -> c_int;
    get_property(Handle,*const c_char,c_int,*mut c_void) -> c_int;
    get_property_string(Handle,*const c_char) -> *mut c_char;
    wait_event(Handle,f64) -> *const Event;
    free(*mut c_void) -> ();
    terminate_destroy(Handle) -> ();
}

#[derive(Serialize, Debug, Default, Clone)]
pub struct Track {
    pub id: i32,
    pub name: String,
    pub selected: bool,
}

fn video_name(number: usize, width: i64, height: i64, fps: f64) -> String {
    let mut name = format!("Video {number}");
    if width > 0 && height > 0 {
        name.push_str(&format!(" · {width} × {height}"));
    }
    if fps.is_finite() && fps >= 0.001 {
        let value = format!("{fps:.3}");
        name.push_str(" · ");
        name.push_str(value.trim_end_matches('0').trim_end_matches('.'));
        name.push_str(" fps");
    }
    name
}

fn thumbnail_stream(codec: &str, fps: f64, title: &str) -> bool {
    // Some containers store a trick-play preview as a regular video stream.
    // Motion JPEG cameras can still have a genuine, full-rate video track.
    matches!(
        title.trim().to_ascii_lowercase().as_str(),
        "thumbnail"
            | "thumbnails"
            | "timed thumbnails"
            | "storyboard"
            | "trick play"
            | "trickplay"
            | "album art"
            | "cover art"
            | "front cover"
    ) || (fps <= 1. && matches!(codec, "mjpeg" | "png" | "bmp" | "webp" | "tiff"))
}

#[derive(serde::Deserialize)]
struct DecoderEntry {
    codec: String,
}

#[derive(Serialize, Debug, Default, Clone)]
pub struct Playback {
    pub width: u32,
    pub height: u32,
    pub frame: i64,
    pub source_fps: f64,
    pub display_fps: f64,
    pub frame_timing: &'static str,
    #[serde(skip)]
    pub light_available: bool,
    pub picture_filter: &'static str,
    pub pixel_format: String,
    /// Current difference between the playback clocks, when both are running.
    pub av_sync_ms: Option<f64>,
    pub measured_speed: Option<f64>,
    pub decoder_drops: Option<i64>,
    pub renderer_drops: Option<i64>,
    pub audio_source: String,
    pub lost: Option<i64>,
    pub audio_driver: String,
    pub audio_pts_ms: Option<i64>,
    pub decoder: String,
    pub transfer: String,
    /// The renderer's target can differ from the file when tone mapping.
    pub target_transfer: String,
    pub audio_output: String,
    pub spatial: String,
    pub muted: bool,
    pub state: &'static str,
    pub buffering: bool,
    pub time: i64,
    pub audio_delay: i64,
    pub duration: i64,
    pub seekable: bool,
    #[serde(rename = "repeatRange", skip_serializing_if = "Option::is_none")]
    pub repeat_range: Option<[i64; 2]>,
    pub volume: i32,
    pub delay: i64,
    pub video: Vec<Track>,
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
    pub chapters: Vec<(i64, String)>,
}

pub(super) fn valid_repeat_range([start, end]: [i64; 2], duration: i64) -> bool {
    start >= 0 && end > start && end <= duration && end - start >= 500
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FramePolicy {
    #[default]
    Device,
    Keep,
    AutoSync,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Decoder {
    #[default]
    Auto,
    Software,
    DirectGpu,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub listen_only: bool,
    pub mute_preview: bool,
    pub mute_cast: bool,
    pub advanced_light: bool,
    pub boost_sound: bool,
    pub prefer_atmos: bool,
    pub low_memory: bool,
    pub frame_policy: FramePolicy,
    pub pitch: bool,
    pub rotation: usize,
    pub crop: usize,
    pub flip: usize,
    pub deinterlace: usize,
    pub equalizer: usize,
    pub preamp_db: i8,
    pub bands_db: [i8; 10],
    pub compressor: usize,
    pub normalization: usize,
    pub repair: [usize; 6],
    pub gain: usize,
    pub channels: usize,
    pub spatial: usize,
    pub aspect: usize,
    pub zoom: usize,
    pub picture: [usize; 5],
    pub denoise: usize,
    pub enhance: usize,
    pub encoding: usize,
    pub styling: usize,
    pub ink: usize,
    pub margin: usize,
    pub placement: usize,
    pub alignment: usize,
    pub outline: usize,
    pub font: usize,
    pub background: usize,
    pub decoder: Decoder,
    pub passthrough: bool,
    pub stereo: bool,
    pub audio_language: String,
    pub subtitle_language: String,
    pub no_subtitles: bool,
    pub subtitle_size: u32,
}

const LIGHT_SCALING: [(&str, &str); 7] = [
    ("scale", "bilinear"),
    ("dscale", "bilinear"),
    ("cscale", "bilinear"),
    ("hdr-compute-peak", "no"),
    ("correct-downscaling", "no"),
    ("linear-downscaling", "no"),
    ("sigmoid-upscaling", "no"),
];

fn transfer_name(gamma: &str) -> String {
    match gamma {
        "pq" => "HDR · PQ".into(),
        "hlg" => "HDR · HLG".into(),
        "srgb" | "bt.1886" | "bt.709" | "gamma1.8" | "gamma2.2" | "gamma2.4" | "gamma2.6"
        | "gamma2.8" => format!("SDR · {gamma}"),
        "auto" | "unknown" | "unspecified" | "" => String::new(),
        other => other.into(),
    }
}

/// A decoder may temporarily have no timestamp while it rebuilds the queue
/// after a seek. Preserve the last position until a real timestamp arrives.
/// A reported zero is valid, for example when restarting a chapter.
#[derive(Default)]
struct TimelinePosition {
    ms: i64,
    pending_until: Option<std::time::Instant>,
}

impl TimelinePosition {
    fn new(ms: i64) -> Self {
        Self {
            ms,
            pending_until: None,
        }
    }

    fn requested(&mut self, target: i64) {
        self.ms = target;
        // MPV_EVENT_PLAYBACK_RESTART normally releases this immediately.
        // Bound the wait if a demuxer ignores a seek or an event is lost.
        self.pending_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
    }

    fn update(&mut self, seconds: Option<f64>) -> i64 {
        if self
            .pending_until
            .is_some_and(|until| std::time::Instant::now() < until)
        {
            // time-pos can still report the previous frame between two
            // consecutive key presses. Keep the last accepted destination.
            return self.ms;
        }
        self.pending_until = None;
        if let Some(value) = seconds {
            self.ms = (value.max(0.) * 1000.).round() as i64;
        }
        self.ms
    }

    fn relative(&mut self, seconds: Option<f64>, delta: i64, duration: i64) -> i64 {
        self.update(seconds)
            .saturating_add(delta)
            .clamp(0, duration)
    }
}

/// Compare progress on the media timeline with elapsed monotonic time.
/// This can reveal slow playback even when the drop counters stay at zero.
#[derive(Default)]
struct MediaClock {
    base: Option<(std::time::Instant, i64)>,
    measured: Option<f64>,
}

impl MediaClock {
    fn sample(&mut self, now: std::time::Instant, position: i64) -> Option<f64> {
        let (start, first) = *self.base.get_or_insert((now, position));
        let elapsed = now.duration_since(start).as_secs_f64();
        if position < first {
            self.base = Some((now, position));
            self.measured = None;
        } else if elapsed >= 2. {
            self.measured = Some((position - first) as f64 / 1000. / elapsed);
            self.base = Some((now, position));
        }
        self.measured
    }
}

/// Only Auto sync can switch to late-frame recovery. Keep never discards
/// pictures in order to catch up, even during a sustained overload.
#[derive(Default)]
struct FramePacing {
    policy: FramePolicy,
    recovering: bool,
    stable: Option<std::time::Instant>,
    next: Option<std::time::Instant>,
    lighter: bool,
}

impl FramePacing {
    fn label(&self) -> &'static str {
        match self.policy {
            FramePolicy::Device => "Device default",
            FramePolicy::Keep => "Keep every frame",
            FramePolicy::AutoSync if self.recovering => "Catching up to audio",
            FramePolicy::AutoSync => "Auto sync",
        }
    }

    fn change(&mut self, difference_ms: Option<f64>, now: std::time::Instant) -> Option<bool> {
        if self.policy != FramePolicy::AutoSync {
            return None;
        }
        let Some(lag) = difference_ms.filter(|x| x.is_finite()) else {
            self.stable = None;
            return None;
        };
        // A negative reading means the picture is early. Skipping would make it worse.
        if !self.recovering {
            return (lag > 45.).then_some(true);
        }
        // Hysteresis avoids repeatedly reconfiguring the output on a busy device.
        if lag.abs() > 16. {
            self.stable = None;
            return None;
        }
        let first = *self.stable.get_or_insert(now);
        (now.duration_since(first) >= std::time::Duration::from_millis(600)).then_some(false)
    }
}

pub struct Player {
    api: Api,
    handle: Handle,
    poster: still::Poster,
    network_key: Option<u64>,
    started: bool,
    ready: bool,
    presented: bool,
    error: bool,
    pub(super) options: Options,
    picture_shader: Option<tempfile::NamedTempFile>,
    prefer_atmos: bool,
    light_active: bool,
    cached: Option<Playback>,
    video_codecs: OnceCell<HashSet<String>>,
    metadata_retries: u8,
    clock_epoch: u32,
    headphones: super::headphones::Headphones,
    pacing: FramePacing,
    position: TimelinePosition,
    repeat_range: Option<[i64; 2]>,
    media_clock: MediaClock,
    surface: isize,
    waiting_for_tracks: Option<std::time::Instant>,
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: We own the client and no references escape this thread.
        unsafe { (self.api.terminate_destroy)(self.handle) };
    }
}

fn path_string(path: &Path) -> Result<String, String> {
    if !path.is_absolute() {
        return Err(
            "The file is unavailable. Reconnect the drive or choose the file again.".into(),
        );
    }
    let text = path
        .to_str()
        .ok_or_else(|| "The file name is not valid Unicode.".to_string())?;
    if path.is_file() {
        return Ok(text.to_owned());
    }
    // Windows can enumerate a cloud-backed, removable or long path during a
    // folder scan while the ordinary Win32 spelling still fails this quick
    // metadata probe. Give the extended spelling a chance before rejecting it.
    #[cfg(windows)]
    {
        let extended = if text.starts_with(r"\\?\") {
            text.to_owned()
        } else if let Some(unc) = text.strip_prefix(r"\\") {
            format!(r"\\?\UNC\{unc}")
        } else {
            format!(r"\\?\{text}")
        };
        if Path::new(&extended).is_file() {
            return Ok(extended);
        }
        // A provider may hydrate the file only when the playback engine opens
        // it. If its parent is still present, let mpv make that one open
        // attempt instead of rejecting a title that was just indexed.
        if path.parent().is_some_and(|parent| parent.is_dir()) && path.extension().is_some() {
            return Ok(text.to_owned());
        }
    }
    Err("The file is unavailable. Reconnect the drive or choose the file again.".into())
}

fn c(s: &str) -> CString {
    CString::new(s).expect("internal option or property contains NUL")
}

// mpv uses a cubic software-volume curve. Preserve its existing travel up
// to unity. Above unity, match the linear Android boost (200% is +6 dB).
fn engine_volume(percent: i32) -> f64 {
    if percent <= 100 {
        return f64::from(percent.max(0));
    }
    100.0 * (f64::from(percent.min(200)) / 100.0).cbrt()
}
fn volume_percent(engine: f64) -> i32 {
    let percent = if engine > 100.0 {
        100.0 * (engine / 100.0).powi(3)
    } else {
        engine
    };
    percent.round().clamp(0.0, 200.0) as i32
}

impl Player {
    pub fn new(surface: isize, options: Options) -> Result<Self, String> {
        let api = Api::load(&super::runtime::playback()?)
            .map_err(|_| "Unable to load the 64-bit playback library.")?;
        if unsafe { (api.client_api_version)() } >> 16 != 2 {
            return Err("This playback library is incompatible with Open Player.".into());
        }
        let handle = unsafe { (api.create)() };
        if handle.is_null() {
            return Err("Could not create the playback engine.".into());
        }
        let mut player = Self {
            api,
            handle,
            poster: Default::default(),
            network_key: None,
            started: false,
            ready: false,
            presented: false,
            error: false,
            options,
            picture_shader: None,
            prefer_atmos: false,
            light_active: false,
            cached: None,
            video_codecs: OnceCell::new(),
            metadata_retries: 0,
            clock_epoch: 0,
            headphones: Default::default(),
            pacing: Default::default(),
            position: Default::default(),
            repeat_range: None,
            media_clock: Default::default(),
            surface,
            waiting_for_tracks: None,
        };
        let mut wid = surface as i64;
        // SAFETY: wid is the host-owned child HWND. The event loop continues
        // pumping messages until this worker has been shut down.
        if unsafe {
            (player.api.set_option)(
                handle,
                c"wid".as_ptr(),
                INT64,
                (&mut wid as *mut i64).cast(),
            )
        } < 0
        {
            return Err("This video output is unavailable.".into());
        }
        for (name, value) in [
            ("config", "no"),
            ("terminal", "no"),
            ("load-scripts", "no"),
            ("ytdl", "no"),
            ("osc", "no"),
            ("input-default-bindings", "no"),
            ("input-vo-keyboard", "no"),
            ("access-references", "no"),
            ("sub-auto", "no"),
            ("audio-file-auto", "no"),
            ("keep-open", "yes"),
            ("idle", "yes"),
            ("osd-level", "0"),
            ("save-position-on-quit", "no"),
            ("vo", "gpu-next,gpu"),
            ("gpu-api", "d3d11"),
            ("gpu-context", "d3d11"),
            ("target-colorspace-hint", "auto"),
            ("d3d11-output-format", "auto"),
            // Pace each submission by its timestamp. A blocking vertical blank here
            // otherwise makes a 60 Hz desktop stall the render thread at 60 fps.
            (
                "d3d11-sync-interval",
                if player.options.frame_policy != FramePolicy::Device {
                    "0"
                } else {
                    "1"
                },
            ),
            ("interpolation", "no"),
            (
                "hwdec",
                if player.options.decoder == Decoder::Software {
                    "no"
                } else {
                    "d3d11va,auto-safe"
                },
            ),
            (
                "vd-lavc-threads",
                if player.options.low_memory { "2" } else { "0" },
            ),
            (
                "demuxer-max-bytes",
                if player.options.low_memory {
                    "12MiB"
                } else {
                    "24MiB"
                },
            ),
            ("demuxer-max-back-bytes", "2MiB"),
            ("cache", "no"),
            ("ao", "wasapi"),
            (
                "audio-channels",
                if player.options.stereo || player.options.spatial > 0 {
                    "stereo"
                } else {
                    match player.options.channels {
                        3 => "5.1,stereo",
                        4 => "7.1,5.1,stereo",
                        5 => "mono",
                        _ => "auto-safe",
                    }
                },
            ),
            (
                "audio-spdif",
                if player.options.passthrough {
                    "ac3,eac3,dts-hd,truehd"
                } else {
                    ""
                },
            ),
            (
                "audio-exclusive",
                if player.options.passthrough {
                    "yes"
                } else {
                    "no"
                },
            ),
            (
                "replaygain",
                if player.options.passthrough {
                    "no"
                } else {
                    ["no", "track", "album"][player.options.gain.min(2)]
                },
            ),
            ("replaygain-clip", "no"),
            (
                "sub-codepage",
                [
                    "auto",
                    "cp1252",
                    "cp1250",
                    "cp1251",
                    "cp1256",
                    "shift_jis",
                    "gb18030",
                    "cp949",
                ][player.options.encoding.min(7)],
            ),
            (
                "sub-ass-override",
                ["yes", "force", "strip"][player.options.styling.min(2)],
            ),
            (
                "volume-max",
                if player.options.boost_sound && !player.options.passthrough {
                    "126"
                } else {
                    "100"
                },
            ),
            ("volume", "100"),
            ("mute", "no"),
            (
                "sub-visibility",
                if player.options.no_subtitles {
                    "no"
                } else {
                    "yes"
                },
            ),
            (
                "sub-font",
                ["Segoe UI", "Arial", "Georgia", "Consolas"][player.options.font.min(3)],
            ),
            (
                "sub-border-size",
                ["2.5", "1", "4", "0"][player.options.outline.min(3)],
            ),
        ] {
            if unsafe {
                (player.api.set_option_string)(handle, c(name).as_ptr(), c(value).as_ptr())
            } < 0
            {
                return Err(format!("Playback library rejected {name}."));
            }
        }
        if player.options.decoder == Decoder::DirectGpu {
            // Opt-in only. Some D3D11 drivers cannot sample decoder surfaces
            // reliably, so Auto uses the compatible GPU-to-GPU path.
            if unsafe {
                (player.api.set_option_string)(
                    handle,
                    c"d3d11va-zero-copy".as_ptr(),
                    c"yes".as_ptr(),
                )
            } < 0
            {
                return Err(
                    "Direct GPU sampling is unavailable. Choose Auto in Video decoder.".into(),
                );
            }
        }
        if player.options.low_memory || player.options.frame_policy != FramePolicy::Device {
            // Extra surfaces are expensive on 10-bit UHD files. Codec reference
            // frames are separate and must never be restricted.
            unsafe {
                (player.api.set_option_string)(
                    handle,
                    c"hwdec-extra-frames".as_ptr(),
                    c"3".as_ptr(),
                )
            };
        }
        if player.options.low_memory {
            for (name, value) in LIGHT_SCALING {
                // Older compatible DLLs may not expose every optimization.
                unsafe {
                    (player.api.set_option_string)(handle, c(name).as_ptr(), c(value).as_ptr())
                };
            }
        }
        if let Ok(Some(shader)) = super::picture::shader(player.options.denoise, player.options.enhance, player.options.flip, player.options.advanced_light)
            && let Some(file) = shader.path().to_str().filter(|path| !path.contains(';'))
            // The C option API accepts the plural list property. Its CLI
            // singular alias is not available through mpv_set_option_string.
            && unsafe {
                (player.api.set_option_string)(handle, c"glsl-shaders".as_ptr(), c(file).as_ptr())
            } >= 0
        {
            player.picture_shader = Some(shader);
        }
        // The offline test harness can count completed draws and swap submissions
        // independently of the player's drop counters. No trace I/O in app builds.
        #[cfg(test)]
        if let Ok(file) = std::env::var("OPEN_PLAYER_FRAME_TRACE")
            && unsafe {
                (player.api.set_option_string)(handle, c"dump-stats".as_ptr(), c(&file).as_ptr())
            } < 0
        {
            return Err("The playback library does not support frame tracing.".into());
        }
        if unsafe { (player.api.initialize)(handle) } < 0 {
            return Err("Could not initialize video playback.".into());
        }
        // SAFETY: static C-ABI functions outlive the decoder. No user
        // pointer or file path is needed for the single local session.
        if unsafe {
            (player.api.stream_cb_add_ro)(
                handle,
                c"opsession".as_ptr(),
                std::ptr::null_mut(),
                super::stream::open,
            )
        } < 0
        {
            return Err("Could not initialize local network playback.".into());
        }
        if player.options.preload()
            // SAFETY: libmpv copies the hook name and reports its ID via wait_event.
            && unsafe { (player.api.hook_add)(handle, PRELOAD, c"on_preloaded".as_ptr(), 0) } < 0
        {
            return Err("Could not initialize display timing.".into());
        }
        Ok(player)
    }

    pub(super) fn warm_output(&self) {
        self.set("force-window", "yes");
    }

    fn command(&self, parts: &[&str]) -> Result<(), String> {
        // Each argument is a separate UTF-8 string. No command interpolation.
        let args = parts
            .iter()
            .map(|s| CString::new(*s))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| "Invalid file name.")?;
        let mut raw = args.iter().map(|v| v.as_ptr()).collect::<Vec<_>>();
        raw.push(std::ptr::null());
        if unsafe { (self.api.command)(self.handle, raw.as_ptr()) } < 0 {
            Err(format!("Could not perform {}.", parts[0]))
        } else {
            Ok(())
        }
    }

    fn set(&self, key: &str, value: &str) -> bool {
        let Ok(value) = CString::new(value) else {
            return false;
        };
        unsafe { (self.api.set_property_string)(self.handle, c(key).as_ptr(), value.as_ptr()) >= 0 }
    }

    fn text(&self, key: &str) -> String {
        let s = unsafe { (self.api.get_property_string)(self.handle, c(key).as_ptr()) };
        if s.is_null() {
            return String::new();
        }
        // SAFETY: the returned string is owned by the caller and freed exactly once.
        unsafe {
            let result = CStr::from_ptr(s).to_string_lossy().into_owned();
            (self.api.free)(s.cast());
            result
        }
    }

    fn flag(&self, key: &str) -> bool {
        let mut value: c_int = 0;
        unsafe {
            (self.api.get_property)(
                self.handle,
                c(key).as_ptr(),
                FLAG,
                (&mut value as *mut c_int).cast(),
            ) >= 0
                && value != 0
        }
    }

    fn number(&self, key: &str) -> i64 {
        self.read_integer(key).unwrap_or_default()
    }

    fn read_integer(&self, key: &str) -> Option<i64> {
        let mut value = 0i64;
        if unsafe {
            (self.api.get_property)(
                self.handle,
                c(key).as_ptr(),
                INT64,
                (&mut value as *mut i64).cast(),
            )
        } < 0
        {
            None
        } else {
            Some(value)
        }
    }

    fn real(&self, key: &str) -> f64 {
        self.read_number(key).unwrap_or(0.)
    }

    fn read_number(&self, key: &str) -> Option<f64> {
        let mut value = 0f64;
        if unsafe {
            (self.api.get_property)(
                self.handle,
                c(key).as_ptr(),
                DOUBLE,
                (&mut value as *mut f64).cast(),
            )
        } < 0
        {
            None
        } else {
            value.is_finite().then_some(value)
        }
    }

    fn ms(&self, key: &str) -> i64 {
        (self.real(key) * 1000.).round() as i64
    }

    pub fn open(
        &mut self,
        file: &Path,
        start: i64,
        preview: bool,
        choices: &open_player_core::tracks::Choices,
    ) -> Result<(), String> {
        let path = if let Some(token) = super::stream::generation(file) {
            if !super::stream::is_current(token) {
                return Err("The shared selection changed.".into());
            }
            file.to_str().expect("verified local stream URI").to_owned()
        } else {
            path_string(file)?
        };
        self.events();
        self.clear_repeat_range();
        self.cached = None;
        self.prefer_atmos = !preview && choices.audio == 0 && self.options.prefer_atmos;
        if self.light_active {
            self.set_light(100, 15);
        }
        self.metadata_retries = 0;
        self.clock_epoch = self.clock_epoch.wrapping_add(1);
        self.started = false;
        self.ready = false;
        self.presented = false;
        self.error = false;
        self.poster = Default::default();
        self.network_key = super::stream::generation(file)
            .filter(|key| !preview && open_player_core::torrent::reader(*key).is_some());
        self.position = TimelinePosition::new(if preview { 0 } else { start.max(0) });
        let policy = self.options.frame_policy;
        self.waiting_for_tracks = self.options.preload().then(std::time::Instant::now);
        if policy != FramePolicy::Device && !self.set("framedrop", "no") {
            return Err("The playback library cannot preserve source timing.".into());
        }
        self.media_clock = MediaClock::default();
        self.pacing = FramePacing {
            policy: if preview { FramePolicy::Device } else { policy },
            ..Default::default()
        };
        self.set("pause", "no");
        let aid = if choices.audio > 0 {
            choices.audio.to_string()
        } else {
            "auto".into()
        };
        let sid = match if preview { -1 } else { choices.subtitles } {
            -1 => "no".into(),
            n if n > 0 => n.to_string(),
            _ => "auto".into(),
        };
        if self.options.listen_only {
            self.set("vid", "no");
        }
        self.set("aid", &aid);
        self.set("sid", &sid);
        self.set(
            "sub-visibility",
            if preview
                || choices.subtitles == -1
                || (choices.subtitles == 0 && self.options.no_subtitles)
            {
                "no"
            } else {
                "yes"
            },
        );
        self.set(
            "audio-pitch-correction",
            if self.options.pitch { "yes" } else { "no" },
        );
        self.set(
            "video-rotate",
            ["0", "90", "180", "270"][self.options.rotation.min(3)],
        );
        self.set(
            "deinterlace",
            ["auto", "yes", "no"][self.options.deinterlace.min(2)],
        );
        self.set(
            "video-aspect-override",
            ["no", "16:9", "4:3", "1.85", "2.39", "1:1"][self.options.aspect.min(5)],
        );
        let scale = [1.0_f32, 1.1, 1.25, 1.5, 2.0, 0.75][self.options.zoom.min(5)];
        self.set("video-zoom", &scale.log2().to_string());
        for (name, index) in ["brightness", "contrast", "saturation", "hue", "gamma"]
            .into_iter()
            .zip(self.options.picture)
        {
            self.set(
                name,
                ["0", "-30", "-15", "-5", "5", "15", "30"][index.min(6)],
            );
        }
        self.set(
            "sub-color",
            ["#FFFFFF", "#FFFF00", "#F5F5F1", "#46D369"][self.options.ink.min(3)],
        );
        self.set(
            "sub-back-color",
            ["#00000000", "#80000000", "#FF000000"][self.options.background.min(2)],
        );
        self.set(
            "sub-border-style",
            if self.options.background == 0 {
                "outline-and-shadow"
            } else {
                "opaque-box"
            },
        );
        for (key, value) in self.options.subtitle_layout() {
            self.set(key, value);
        }
        if !self.options.passthrough {
            self.headphones = super::headphones::Headphones::start(self.options.spatial);
            if !self.set("af", &self.options.audio_filters(self.options.spatial > 0)) {
                if self.options.spatial > 0 {
                    self.headphones.fail();
                    self.restore_audio_effects();
                } else {
                    self.set("af", "");
                }
            }
        }
        self.set("sub-delay", "0");
        self.set("speed", "1");
        self.set("audio-delay", "0");
        self.set_muted(if preview {
            self.options.mute_preview
        } else {
            self.options.mute_cast
        });
        self.set("alang", &self.options.audio_language);
        self.set("slang", &self.options.subtitle_language);
        self.set(
            "sub-scale",
            &(self.options.subtitle_size.clamp(75, 150) as f64 / 100.).to_string(),
        );
        // Opening at the beginning must not issue a time seek. On transport
        // streams without an index even a seek to zero can skip the first GOPs.
        // The private URI looks like a local file to mpv. Give independent
        // LAN playback a bounded RAM buffer, without delaying the first frame
        // or altering a Watch Party clock. These are per-file options.
        let lan = !preview
            && self.network_key.is_none()
            && super::stream::generation(file).is_some()
            && open_player_core::party::with_room(|room| room.is_server()).unwrap_or(false);
        if self.network_key.is_some() || lan {
            let mut options = String::from(if lan {
                "cache=yes,cache-on-disk=no,cache-secs=8,cache-pause=yes,cache-pause-initial=no,cache-pause-wait=1"
            } else {
                "cache=yes,cache-on-disk=no,cache-secs=12,cache-pause=yes,cache-pause-initial=yes,cache-pause-wait=3"
            });
            if start > 0 {
                options.push_str(&format!(",start={:.3}", start as f64 / 1000.));
            }
            return self.command(&["loadfile", path.as_str(), "replace", "-1", &options]);
        }
        if !preview && start <= 0 {
            return self.command(&["loadfile", path.as_str(), "replace"]);
        }
        self.command(&[
            "loadfile",
            path.as_str(),
            "replace",
            "-1",
            &if preview {
                // File-local settings disappear when replace/stop closes
                // this sample. Full playback must regain the selected
                // frame policy, scaling, decoder budget and complete length.
                let mut args = String::from("start=15%,length=12,framedrop=vo");
                if !self.options.low_memory {
                    args.push_str(",vd-lavc-threads=2,demuxer-max-bytes=12MiB");
                    for (key, value) in LIGHT_SCALING {
                        args.push_str(&format!(",{key}={value}"));
                    }
                }
                args
            } else {
                format!("start={:.3}", start as f64 / 1000.)
            },
        ])
    }

    /// Read the native playhead for each individual sync gesture. These
    /// samples must not come from the slower UI status stream.
    pub fn cue(&mut self) -> Option<(i64, u32)> {
        self.events();
        if !self.ready
            || !self.presented
            || self.error
            || self.flag("pause")
            || self.flag("paused-for-cache")
            || self.seeking()
            || self.flag("eof-reached")
        {
            return None;
        }
        let position = self.read_number("time-pos")?;
        (position >= 0.).then_some(((position * 1000.).round() as i64, self.clock_epoch))
    }

    pub fn rate(&mut self, rate: f64) {
        self.clock_epoch = self.clock_epoch.wrapping_add(1);
        self.media_clock = MediaClock::default();
        self.set("speed", &rate.clamp(0.25, 3.).to_string());
    }
    pub fn fit(&self, mode: usize) {
        self.set("keepaspect", if mode == 2 { "no" } else { "yes" });
        self.set("panscan", if mode == 1 { "1" } else { "0" });
    }
    /// Only native code supplies the destination selected in the system picker.
    pub fn snapshot(&self, path: &Path) -> Result<(), String> {
        if !path.is_absolute()
            || !path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        {
            return Err("Choose a PNG file.".into());
        }
        let dest = path.to_str().ok_or("Invalid file name.")?;
        self.command(&["screenshot-to-file", dest, "video"])
    }
    pub fn step_frame(&self) {
        let _ = self.command(&["frame-step"]);
    }
    pub fn audio_delay(&self, ms: i64) {
        self.set(
            "audio-delay",
            &format!("{:.3}", ms.clamp(-60_000, 60_000) as f64 / 1000.),
        );
    }
    pub fn downmix(&mut self) {
        if self.options.spatial > 0 {
            self.headphones.fail();
            self.options.spatial = 0;
        }
        self.options.passthrough = false;
        self.options.stereo = true;
        self.options.channels = 1;
        self.cached = None;
        self.set("audio-spdif", "");
        self.set("audio-exclusive", "no");
        self.set("audio-channels", "stereo");
        self.restore_audio_effects();
        let aid = self.number("aid");
        self.set("aid", "no");
        self.set(
            "aid",
            &if aid > 0 {
                aid.to_string()
            } else {
                "auto".into()
            },
        );
    }

    /// Drain the short preload handshake promptly. During playback only
    /// active head tracking and high-rate sync recovery need extra polling.
    pub fn service_interval(&self) -> Option<std::time::Duration> {
        if let Some(start) = self.waiting_for_tracks {
            Some(std::time::Duration::from_millis(
                if start.elapsed().as_millis() < 300 {
                    5
                } else {
                    50
                },
            ))
        } else if self.tracking() {
            Some(super::headphones::PERIOD)
        } else if self.ready
            && self.pacing.policy == FramePolicy::AutoSync
            && self.cached.as_ref().is_some_and(|s| {
                !s.audio_output.is_empty() && (s.source_fps > 59. || s.width >= 3840)
            })
        {
            Some(std::time::Duration::from_millis(60))
        } else {
            None
        }
    }

    pub fn service(&mut self) {
        if self.waiting_for_tracks.is_some() {
            self.events();
        }
        self.update_pose();
        if !self.ready || self.pacing.policy != FramePolicy::AutoSync {
            return;
        }
        let now = std::time::Instant::now();
        if self.pacing.next.is_some_and(|next| now < next) {
            return;
        }
        self.pacing.next = Some(now + std::time::Duration::from_millis(40));
        let difference = self.read_number("avsync").map(|seconds| seconds * 1000.);
        self.update_pacing(difference, now);
    }

    fn update_pacing(&mut self, lag: Option<f64>, now: std::time::Instant) {
        let change = self.pacing.change(lag, now);
        let simplify = lag.is_some_and(|delta| delta > 45.)
            && !self.options.low_memory
            && !self.pacing.lighter
            && self
                .cached
                .as_ref()
                .is_some_and(|s| s.width >= 3840 || s.height >= 2160);
        if (change.is_none() && !simplify) || self.seeking() || self.flag("pause") {
            return;
        }
        if let Some(recover) = change
            && self.set("framedrop", if recover { "vo" } else { "no" })
        {
            self.pacing.recovering = recover;
            self.pacing.stable = None;
        }
        // If even one UHD frame costs more than the available time, avoid
        // multipass rescaling for this file only. The decoder keeps the source
        // resolution, frame rate, colours and bit depth. Never discard B-frames
        // in the decoder since later frames may reference them.
        if simplify {
            for (key, value) in LIGHT_SCALING {
                self.set(&format!("file-local-options/{key}"), value);
            }
            self.pacing.lighter = true;
        }
    }

    fn tracking(&self) -> bool {
        self.ready && self.headphones.tracking()
    }

    fn update_pose(&mut self) {
        if !self.tracking() {
            return;
        }
        let mut phones = std::mem::take(&mut self.headphones);
        if !phones.update(|target, parameter, value| {
            self.command(&["af-command", "space", parameter, value, target])
                .is_ok()
        }) {
            // A decoder can be reconfigured mid-stream. Never leave the scene
            // stuck on an old head pose when filter commands become unavailable.
            self.restore_audio_effects();
            phones.fail();
        }
        self.headphones = phones;
    }

    pub fn stop(&mut self) {
        self.clear_repeat_range();
        self.headphones = Default::default();
        let _ = self.command(&["stop"]);
        self.ready = false;
        self.cached = None;
    }

    fn clear_repeat_range(&mut self) {
        if self.repeat_range.take().is_some() {
            self.set("file-local-options/ab-loop-b", "no");
            self.set("file-local-options/ab-loop-a", "no");
        }
    }

    pub(super) fn set_repeat_range(&mut self, range: Option<[i64; 2]>) -> Result<(), String> {
        let Some([start, end]) = range else {
            self.clear_repeat_range();
            return Ok(());
        };
        if !self.ready
            || !self.presented
            || !self.flag("seekable")
            || !valid_repeat_range([start, end], self.ms("duration"))
        {
            return Err("Choose a range of at least half a second in this file.".into());
        }
        // Disable the previous B before moving A so changing both points
        // cannot briefly activate an interval spanning the old and new pair.
        self.clear_repeat_range();
        self.repeat_range = range;
        let seconds = |ms: i64| format!("{}.{:03}", ms / 1000, ms % 1000);
        if !self.set("file-local-options/ab-loop-a", &seconds(start))
            || !self.set("file-local-options/ab-loop-b", &seconds(end))
            || !self.seek_exact(start)
        {
            self.clear_repeat_range();
            return Err("Couldn’t repeat this section.".into());
        }
        Ok(())
    }

    pub fn seek(&mut self, time: i64) {
        // Seeking past B bypasses the native loop. Clear both points so the
        // controls reflect that choice, including when jumping to a marker.
        if self
            .repeat_range
            .is_some_and(|[a, b]| !(a..b).contains(&time))
        {
            self.clear_repeat_range();
        }
        self.seek_exact(time);
    }

    pub(super) fn seek_by(&mut self, delta: i64) {
        self.events();
        if !self.ready || !self.presented || self.error || delta == 0 || !self.flag("seekable") {
            return;
        }
        let duration = self.ms("duration");
        if duration <= 0 {
            return;
        }
        // Sample on the decoder thread at the moment of the gesture, even
        // when the interface has stopped receiving time updates.
        let playhead = self.read_number("time-pos");
        let target = self.position.relative(playhead, delta, duration);
        self.seek(target);
    }

    fn seek_exact(&mut self, time: i64) -> bool {
        self.media_clock = MediaClock::default();
        let target = time.max(0);
        let seconds = format!("{:.3}", target as f64 / 1000.);
        if self.command(&["seek", &seconds, "absolute+exact"]).is_ok() {
            self.position.requested(target);
            return true;
        }
        false
    }
    pub fn set_muted(&self, muted: bool) {
        self.set("mute", if muted { "yes" } else { "no" });
    }

    pub fn set_light(&mut self, level: u8, flags: u8) -> bool {
        if !self.options.advanced_light
            || self.picture_shader.is_none()
            || level > 200
            || flags > 31
        {
            return false;
        }
        let hdr = matches!(self.text("video-params/gamma").as_str(), "pq" | "hlg")
            || matches!(
                self.text("video-params/colormatrix").as_str(),
                "dolbyvision" | "dolby-vision"
            );
        let amount = if hdr && flags & 16 != 0 { 100 } else { level };
        let opts = format!(
            "opLevel={:.2},opSmart={},opShadow={},opProtect={},opContrast={},opHDR={}",
            f32::from(amount) / 100.,
            flags & 1,
            (flags >> 1) & 1,
            (flags >> 2) & 1,
            (flags >> 3) & 1,
            u8::from(hdr)
        );
        let ok = self.set("glsl-shader-opts", &opts);
        if ok {
            self.light_active = amount != 100;
        }
        ok
    }

    pub fn volume(&mut self, volume: i32) {
        let limit = if self.options.boost_sound && !self.options.passthrough {
            200
        } else {
            100
        };
        self.set("volume", &engine_volume(volume.clamp(0, limit)).to_string());
    }
    pub fn pause(&mut self, paused: bool) {
        self.clock_epoch = self.clock_epoch.wrapping_add(1);
        self.media_clock = MediaClock::default();
        self.set("pause", if paused { "yes" } else { "no" });
    }
    pub fn delay(&mut self, ms: i64) {
        self.set(
            "sub-delay",
            &format!("{:.3}", ms.clamp(-600_000, 600_000) as f64 / 1000.),
        );
    }

    pub fn select(&mut self, audio: bool, id: i32) -> bool {
        self.cached = None;
        if audio {
            self.prefer_atmos = false;
        }
        if !audio {
            self.set("sub-visibility", if id < 0 { "no" } else { "yes" });
        }
        let value = if id < 0 {
            "no".to_string()
        } else {
            id.to_string()
        };
        self.set(if audio { "aid" } else { "sid" }, &value)
    }

    // Called only for video entries while describing new metadata or handling
    // a switch. The normal playback clock never rescans the track list.
    fn video_track(&self, index: i64, number: usize) -> Option<Track> {
        let key = |field: &str| format!("track-list/{index}/{field}");
        if self.flag(&key("albumart")) || self.flag(&key("image")) || self.flag(&key("dependent")) {
            return None;
        }
        let id = i32::try_from(self.number(&key("id")))
            .ok()
            .filter(|v| *v > 0)?;
        let selected = self.flag(&key("selected"));
        let fps = self.real(&key("demux-fps"));
        let codec = self.text(&key("codec"));
        if thumbnail_stream(&codec, fps, &self.text(&key("title"))) {
            return None;
        }
        if !selected {
            // mpv clears a stream's decoder name on deselection. Resolve the
            // available codecs once, only when a secondary stream is present.
            let codecs = self.video_codecs.get_or_init(|| {
                serde_json::from_str::<Vec<DecoderEntry>>(&self.text("decoder-list"))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|entry| entry.codec)
                    .collect()
            });
            if codec.is_empty() || !codecs.contains(&codec) {
                return None;
            }
        }
        Some(Track {
            id,
            name: video_name(
                number,
                self.number(&key("demux-w")),
                self.number(&key("demux-h")),
                fps,
            ),
            selected,
        })
    }

    pub(super) fn select_video(&mut self, id: i32) -> bool {
        self.events();
        if id <= 0 || !self.ready || !self.presented || self.error || self.flag("eof-reached") {
            return false;
        }
        // Track IDs overlap between audio, video and subtitles. Recheck the
        // live video entry after the message crosses the decoder queue.
        let Some(track) = (0..self.number("track-list/count").clamp(0, 256))
            .find(|n| {
                self.number(&format!("track-list/{n}/id")) == i64::from(id)
                    && self.text(&format!("track-list/{n}/type")) == "video"
            })
            .and_then(|n| self.video_track(n, 1))
        else {
            return false;
        };
        if track.selected {
            return true;
        }
        let paused_at = if self.flag("pause") && self.flag("seekable") {
            let timestamp = self.read_number("time-pos");
            Some(self.position.update(timestamp))
        } else {
            None
        };
        // Scope the choice to this file. The next movie keeps its own default.
        if !self.set("file-local-options/vid", &id.to_string()) {
            return false;
        }
        self.cached = None;
        self.metadata_retries = 0;
        self.clock_epoch = self.clock_epoch.wrapping_add(1);
        self.media_clock = MediaClock::default();
        // While paused mpv can display an earlier frame from decoder preroll.
        // Pin the new angle to the same instant without resuming playback.
        if let Some(time) = paused_at {
            self.seek_exact(time);
        }
        true
    }

    pub fn subtitle(&mut self, file: &Path, select: bool) -> Result<(), String> {
        let path = path_string(file)?;
        self.cached = None;
        self.command(&[
            "sub-add",
            path.as_str(),
            if select { "select" } else { "auto" },
        ])?;
        if select && !self.options.no_subtitles {
            self.set("sub-visibility", "yes");
        }
        Ok(())
    }

    fn choose_presentation(&self) {
        // Use demuxed metadata before codec startup. No second file read,
        // decoder restart, late seek, or extra thread is needed.
        let mut crop = self.options.crop != 0;
        for i in 0..self.number("track-list/count").clamp(0, 64) {
            let track = format!("track-list/{i}");
            if self.text(&format!("{track}/type")) != "video"
                || self.flag(&format!("{track}/albumart"))
            {
                continue;
            }
            if crop {
                self.apply_crop(
                    self.number(&format!("{track}/demux-w")),
                    self.number(&format!("{track}/demux-h")),
                    self.real(&format!("{track}/demux-par")),
                    self.options.rotation.min(3) as i64 * 90,
                );
                crop = false;
            }
            if self.options.frame_policy == FramePolicy::Device {
                break;
            }
            if needs_blit(self.surface, self.real(&format!("{track}/demux-fps"))) {
                self.set("file-local-options/d3d11-flip", "no");
                break;
            }
        }
    }

    pub(super) fn stream_poster(
        &mut self,
        generation: u64,
        status: &Playback,
    ) -> Option<super::render::Pixels> {
        if status.state != "playing"
            || status.buffering
            || !self.presented
            || (self.options.low_memory && status.width.saturating_mul(status.height) > 2_200_000)
            || self.seeking()
            || !(32..=4096).contains(&status.width)
            || !(24..=4096).contains(&status.height)
        {
            return None;
        }
        self.poster.request(
            &self.api,
            self.handle,
            generation,
            status.time,
            self.options.low_memory,
        )
    }

    fn events(&mut self) {
        for _ in 0..256 {
            // SAFETY: the event and its data are borrowed only until the next
            // call on this thread. The first END_FILE field is an integer reason.
            let event = unsafe { &*(self.api.wait_event)(self.handle, 0.) };
            match event.kind {
                0 => break,
                5 => self.poster.reply(event),
                1 => self.error = true,
                6 => {
                    self.started = true;
                    self.ready = false;
                    self.presented = false;
                    self.cached = None;
                }
                7 if self.started && !event.data.is_null() => {
                    let reason = unsafe { *event.data.cast::<c_int>() };
                    if matches!(reason, 4 | 5) {
                        self.error = true;
                    }
                }
                8 if self.started => {
                    self.ready = true;
                    self.cached = None;
                }
                20 => {
                    // MPV_EVENT_SEEK, including loop restarts.
                    self.clock_epoch = self.clock_epoch.wrapping_add(1);
                    self.media_clock = MediaClock::default();
                }
                21 if self.started && self.ready => {
                    // MPV_EVENT_PLAYBACK_RESTART, after opening or seeking.
                    // FILE_LOADED by itself can still precede a black frame.
                    // A prior restart can already be queued during rapid skips.
                    if self.position.pending_until.is_some() && !self.seeking() {
                        self.position.pending_until = None;
                    }
                    self.presented = true;
                    self.cached = None;
                }
                17 => {
                    self.cached = None;
                    // The active decoder can differ from the first video
                    // track or change size partway through a stream.
                    if self.options.crop != 0 && self.started {
                        let width = self.number("video-dec-params/w");
                        let height = self.number("video-dec-params/h");
                        if width > 0 && height > 0 {
                            self.apply_crop(
                                width,
                                height,
                                self.real("video-dec-params/par"),
                                self.number("video-params/rotate"),
                            );
                        }
                    }
                }
                18 | 24 => self.cached = None,
                25 if !event.data.is_null() => {
                    // SAFETY: MPV_EVENT_HOOK carries mpv_event_hook. Copy the
                    // token before calling the API again, then always release it.
                    let token = unsafe { (*event.data.cast::<Hook>()).id };
                    if event.user_data == PRELOAD {
                        self.waiting_for_tracks = None;
                        self.choose_presentation();
                    }
                    if unsafe { (self.api.hook_continue)(self.handle, token) } < 0 {
                        self.error = true;
                    }
                }
                _ => {}
            }
        }
    }

    fn describe(&self) -> Playback {
        let mut info = Playback {
            width: self.number("width").max(0) as u32,
            height: self.number("height").max(0) as u32,
            duration: self.ms("duration"),
            seekable: self.flag("seekable"),
            ..Default::default()
        };
        for i in 0..self.number("chapter-list/count").clamp(0, 256) {
            let ms = self.ms(&format!("chapter-list/{i}/time"));
            if ms < 0 || (info.duration > 0 && ms >= info.duration) {
                continue;
            }
            let title: String = self
                .text(&format!("chapter-list/{i}/title"))
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect();
            info.chapters.push((
                ms,
                if title.trim().is_empty() {
                    format!("Chapter {}", i + 1)
                } else {
                    title
                },
            ));
        }
        let hw = self.text("hwdec-current");
        info.decoder = if hw == "no" && info.width > 0 {
            "Software".into()
        } else {
            hw
        };
        let gamma = self.text("video-params/gamma");
        let matrix = self.text("video-params/colormatrix");
        info.light_available = self.options.advanced_light
            && self.picture_shader.is_some()
            && self.text("current-vo") == "gpu-next";
        info.transfer = match (matrix.as_str(), gamma.as_str()) {
            ("dolbyvision" | "dolby-vision", _) => "Dolby Vision".into(),
            (_, "pq")
                if [
                    "video-params/scene-max-r",
                    "video-params/scene-max-g",
                    "video-params/scene-max-b",
                ]
                .iter()
                .any(|key| self.real(key) > 0.) =>
            {
                "HDR10+ · PQ".into()
            }
            (_, "pq") if self.real("video-params/max-luma") > 0. => "HDR10 · PQ".into(),
            (_, value) => transfer_name(value),
        };
        info.target_transfer = transfer_name(&self.text("video-target-params/gamma"));
        info.pixel_format = self.text("video-params/hw-pixelformat");
        if info.pixel_format.is_empty() {
            info.pixel_format = self.text("video-params/pixelformat");
        }
        info.source_fps = self.real("container-fps");
        info.display_fps = self.real("display-fps");
        let source = self.text("audio-params/hr-channels");
        if !source.is_empty() {
            info.audio_source = format!("{} · {source}", self.text("audio-codec-name"));
        }
        info.audio_driver = self.text("current-ao");
        let audio = self.text("audio-out-params/format");
        let channels = self.text("audio-out-params/hr-channels");
        if !audio.is_empty() {
            info.audio_output = format!("{audio} · {channels}");
        }
        let sub_visible = self.flag("sub-visibility");
        let mut off = Track {
            id: -1,
            name: "Off".to_string(),
            selected: true,
        };
        for n in 0..self.number("track-list/count").clamp(0, 256) {
            let get = |key: &str| self.text(&format!("track-list/{n}/{key}"));
            let kind = get("type");
            if kind == "video" {
                if let Some(track) = self.video_track(n, info.video.len() + 1) {
                    info.video.push(track);
                }
                continue;
            }
            if kind != "audio" && kind != "sub" {
                continue;
            }
            let id = self.number(&format!("track-list/{n}/id")) as i32;
            let selected =
                self.flag(&format!("track-list/{n}/selected")) && (kind == "audio" || sub_visible);
            let audio = kind == "audio";
            let safe = open_player_core::tracks::Descriptor {
                language: get("lang"),
                title: get("title"),
                codec: format!("{} {}", get("codec"), get("codec-desc")),
                channels: get("demux-channel-count").parse().unwrap_or_default(),
                bitrate: get("demux-bitrate").parse().unwrap_or_default(),
                layout: get("demux-channels"),
                ad: get("visual-impaired") == "yes",
                cc: get("hearing-impaired") == "yes",
                ..Default::default()
            }
            .label(audio, id.max(1) as usize);
            let track = Track {
                id,
                name: safe.name,
                selected,
            };
            if kind == "audio" {
                info.audio.push(track);
            } else {
                off.selected &= !selected;
                info.subtitles.push(track);
            }
        }
        info.subtitles.insert(0, off);
        info
    }

    pub fn seeking(&self) -> bool {
        self.flag("seeking")
    }

    // A saved or explicit selection always wins. Restrict the preference
    // to a recognized alternate of the current language and description type.
    fn try_immersive(&mut self) -> bool {
        if !self.prefer_atmos {
            return false;
        }
        let count = self.number("track-list/count").clamp(0, 256);
        let field = |index: i64, key: &str| self.text(&format!("track-list/{index}/{key}"));
        let Some(current) =
            (0..count).find(|&n| field(n, "type") == "audio" && field(n, "selected") == "yes")
        else {
            return false;
        };
        let language = field(current, "lang");
        let preferred = (0..count).find(|&n| {
            if language.is_empty()
                || language == "und"
                || field(n, "type") != "audio"
                || !field(n, "lang").eq_ignore_ascii_case(&language)
                || field(n, "visual-impaired") != field(current, "visual-impaired")
                || field(n, "commentary") != field(current, "commentary")
            {
                return false;
            }
            let codec = field(n, "codec");
            matches!(codec.as_str(), "eac3" | "truehd")
                && (field(n, "title").to_ascii_lowercase().contains("atmos")
                    || field(n, "codec-desc")
                        .to_ascii_lowercase()
                        .contains("atmos"))
        });
        let next = preferred
            .filter(|&n| n != current)
            .and_then(|n| field(n, "id").parse::<i32>().ok());
        self.prefer_atmos = false;
        next.is_some_and(|id| id > 0 && self.select(true, id))
    }

    pub fn status(&mut self) -> Playback {
        self.events();
        if self.error || !self.ready || !self.presented {
            return Playback {
                state: if self.error { "error" } else { "loading" },
                ..Default::default()
            };
        }
        if self.cached.is_none() {
            self.try_immersive();
            let description = self.describe();
            if let Some(reader) = self.network_key.and_then(open_player_core::torrent::reader) {
                reader.tune_playback(description.duration, self.options.low_memory);
            }
            self.cached = Some(description);
        }
        let mut result = self.cached.as_ref().unwrap().clone();
        result.repeat_range = self.repeat_range;
        result.state = if self.flag("eof-reached") {
            "ended"
        } else if self.flag("pause") {
            "paused"
        } else {
            "playing"
        };
        result.buffering = result.state == "playing" && self.flag("paused-for-cache");
        result.picture_filter = match (
            self.options.denoise > 0,
            self.options.enhance > 0,
            self.options.flip > 0,
        ) {
            (false, false, false) => "",
            _ if self.picture_shader.is_none() => "Unavailable · Original picture",
            (true, true, false) => "Noise reduction and enhancement",
            (true, false, false) => "Noise reduction",
            (false, true, false) => "Enhancement",
            (false, false, true) => "Flip",
            (true, false, true) => "Flip and noise reduction",
            (false, true, true) => "Flip and enhancement",
            (true, true, true) => "Flip, noise reduction and enhancement",
        };
        result.spatial = self.headphones.description().into();
        let timestamp = self.read_number("time-pos");
        result.time = self.position.update(timestamp);
        // A failed native read can arrive as EOF. Drain any queued frames
        // first, then keep the last good progress instead of auto-advancing.
        if result.state == "ended"
            && let Some(key) = self.network_key
            && open_player_core::torrent::reader(key)
                .is_none_or(|reader| reader.interrupted_at_end(result.time, result.duration))
        {
            result.state = "error";
        }
        result.delay = self.ms("sub-delay");
        result.audio_delay = self.ms("audio-delay");
        result.volume = volume_percent(self.real("volume"));
        result.muted = self.flag("mute");
        result.frame = self.number("estimated-frame-number");
        // Missing counters are unknown. A missing property must never count
        // as evidence that every frame was presented.
        if result.width > 0 {
            result.renderer_drops = self.read_integer("frame-drop-count").filter(|v| *v >= 0);
            result.decoder_drops = self
                .read_integer("decoder-frame-drop-count")
                .filter(|v| *v >= 0);
            result.lost = result
                .renderer_drops
                .zip(result.decoder_drops)
                .and_then(|(renderer, decoder)| renderer.checked_add(decoder));
        }
        if result.state == "playing" && !result.buffering && timestamp.is_some() && !self.seeking()
        {
            result.measured_speed = self
                .media_clock
                .sample(std::time::Instant::now(), result.time);
            if !result.audio_output.is_empty() {
                result.audio_pts_ms = self
                    .read_number("audio-pts")
                    .map(|sec| (sec * 1000.).round() as i64);
                if result.width > 0 {
                    result.av_sync_ms = self.read_number("avsync").map(|sec| sec * 1000.);
                }
            }
        } else {
            self.media_clock = MediaClock::default();
        }
        // Zero width is normal for an audio file. Avoid rebuilding the
        // chapter and track lists twice per second for the entire file.
        // Track changes, reconfiguration and restarts also invalidate the cache.
        let incomplete = (result.width == 0 && result.audio.is_empty())
            || result.duration == 0
            || (result.audio_output.is_empty() && result.audio.iter().any(|t| t.selected));
        if !incomplete {
            self.metadata_retries = 0;
        } else if self.metadata_retries < 8 {
            self.metadata_retries += 1;
            self.cached = None;
        }
        if self.pacing.policy != FramePolicy::Device {
            self.update_pacing(result.av_sync_ms, std::time::Instant::now());
        }
        result.frame_timing = self.pacing.label();
        result
    }
}

#[cfg(test)]
mod timing_tests {
    use super::{FramePacing, FramePolicy, exceeds_refresh};
    use std::time::{Duration, Instant};

    #[test]
    fn sound_boost_maps_to_linear_gain_above_unity() {
        for percent in 0..=200 {
            let level = super::engine_volume(percent);
            assert_eq!(super::volume_percent(level as f32 as f64), percent);
            if percent <= 100 {
                assert_eq!(level, f64::from(percent));
            } else {
                assert!(((level / 100.0).powi(3) - f64::from(percent) / 100.0).abs() < 0.00001);
            }
        }
        assert_eq!(super::engine_volume(500), super::engine_volume(200));
        assert!(super::engine_volume(200) <= 126.);
    }

    #[test]
    fn video_track_labels_show_only_known_fields_and_skip_thumbnails() {
        use super::{thumbnail_stream, video_name};
        assert_eq!(
            video_name(1, 1920, 1080, 24.),
            "Video 1 · 1920 × 1080 · 24 fps"
        );
        assert_eq!(
            video_name(2, 0, 720, 24000. / 1001.),
            "Video 2 · 23.976 fps"
        );
        assert_eq!(video_name(3, 640, 480, 0.), "Video 3 · 640 × 480");
        assert_eq!(video_name(4, -1, -1, f64::NAN), "Video 4");
        assert!(thumbnail_stream("mjpeg", 0.2, ""));
        assert!(thumbnail_stream("png", 0., "cover.png"));
        assert!(thumbnail_stream("h264", 24., " Thumbnails "));
        assert!(!thumbnail_stream("mjpeg", 24., "Camera 2"));
        assert!(!thumbnail_stream("hevc", 0., ""));
    }

    #[test]
    #[ignore = "requires Windows libmpv and OPEN_PLAYER_FFMPEG pointing to ffmpeg.exe"]
    fn live_video_track_switch_keeps_timeline_and_other_tracks() {
        use super::{Playback, Player};
        use std::{env, fs, path::PathBuf, process::Command};
        let ffmpeg = env::var_os("OPEN_PLAYER_FFMPEG")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.is_file())
            .expect("set OPEN_PLAYER_FFMPEG to an absolute ffmpeg.exe path");
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("angles.mkv");
        let captions = temp.path().join("captions.srt");
        fs::write(
            &captions,
            "1\n00:00:00,000 --> 00:00:11,750\nAngle test\n\n",
        )
        .unwrap();
        let cover = temp.path().join("cover.png");
        {
            let mut encoder = png::Encoder::new(fs::File::create(&cover).unwrap(), 8, 8);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[128; 8 * 8 * 3])
                .unwrap();
        }
        // Deliberately different dimensions and frame rates verify the active
        // decoder output, even with null display and audio devices.
        let built = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=c=red:size=320x180:rate=24:duration=12",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:size=192x144:rate=30:duration=12",
            ])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=16000:duration=12",
            ])
            .arg("-i")
            .arg(captions)
            .args([
                "-map", "0:v", "-map", "1:v", "-map", "2:a", "-map", "2:a", "-map", "3:s",
            ])
            .args(["-disposition:v:0", "default", "-disposition:v:1", "0"])
            .args([
                "-c:v", "mpeg4", "-g", "12", "-threads", "1", "-c:a", "aac", "-b:a", "24k", "-c:s",
                "srt",
            ])
            .arg("-attach")
            .arg(cover)
            .args([
                "-metadata:s:t:0",
                "mimetype=image/png",
                "-metadata:s:t:0",
                "filename=cover.png",
            ])
            .arg(&file)
            .status()
            .unwrap();
        assert!(built.success());
        let mut player = Player::new(0, Default::default()).unwrap();
        assert!(player.set("vo", "null") && player.set("ao", "null"));
        let choices = open_player_core::tracks::Choices {
            audio: 2,
            subtitles: 1,
            ..Default::default()
        };
        let wait = |p: &mut Player, ready: &dyn Fn(&Playback) -> bool| {
            let until = Instant::now() + Duration::from_secs(6);
            loop {
                let status = p.status();
                if !p.seeking() && ready(&status) {
                    return status;
                }
                assert!(
                    Instant::now() < until && !matches!(status.state, "error" | "ended"),
                    "video track state did not settle: {status:?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let verify = |status: &Playback, selected: i32| {
            assert_eq!(status.video.len(), 2);
            assert_eq!(status.video[0].name, "Video 1 · 320 × 180 · 24 fps");
            assert_eq!(status.video[1].name, "Video 2 · 192 × 144 · 30 fps");
            assert!(
                status
                    .video
                    .iter()
                    .all(|track| track.selected == (track.id == selected))
            );
            assert!(
                status
                    .audio
                    .iter()
                    .any(|track| track.id == 2 && track.selected)
            );
            assert!(
                status
                    .subtitles
                    .iter()
                    .any(|track| track.id == 1 && track.selected)
            );
            assert_eq!(status.volume, 43);
            assert!(!status.muted);
        };
        player.open(&file, 0, false, &choices).unwrap();
        player.volume(43);
        let initial = wait(&mut player, &|s| {
            s.state == "playing" && s.width == 320 && s.seekable
        });
        verify(&initial, 1);
        player.set_muted(true);
        assert_eq!(wait(&mut player, &|s| s.muted).volume, 43);
        player.set_muted(false);
        verify(&wait(&mut player, &|s| !s.muted), 1);
        assert_eq!(
            serde_json::to_value(&initial).unwrap()["video"][1],
            serde_json::json!({
                "id":2, "name":"Video 2 · 192 × 144 · 30 fps", "selected":false
            })
        );
        player.pause(true);
        player.seek(4125);
        let first = wait(&mut player, &|s| {
            s.state == "paused" && s.time.abs_diff(4125) < 55
        });
        assert!(!player.select_video(-1) && !player.select_video(3));
        assert!(player.select_video(2));
        let second = wait(&mut player, &|s| {
            s.state == "paused" && s.width == 192 && s.height == 144
        });
        verify(&second, 2);
        assert!(player.ms("time-pos").abs_diff(first.time) < 55);
        player.pause(false);
        let playing = wait(&mut player, &|s| {
            s.state == "playing" && s.time > first.time + 200
        });
        assert!(player.select_video(1));
        let back = wait(&mut player, &|s| {
            s.state == "playing" && s.width == 320 && s.time > playing.time
        });
        verify(&back, 1);
        assert!(back.time - playing.time < 1000);
        assert!(player.select_video(2));
        wait(&mut player, &|s| s.width == 192);
        player.stop();
        let until = Instant::now() + Duration::from_secs(4);
        while !player.flag("idle-active") {
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        player.open(&file, 0, false, &choices).unwrap();
        let reopened = wait(&mut player, &|s| s.state == "playing" && s.width == 320);
        verify(&reopened, 1);
    }

    fn synthetic_pcm(seconds: u32) -> (tempfile::TempDir, std::path::PathBuf, super::Player) {
        use super::{Options, Player};
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("tone.wav");
        // Mono PCM provides a seekable timeline independent of
        // network, user's media, sound hardware and optional codec support.
        let size = seconds * 16_000;
        let mut wav = Vec::from(*b"RIFF");
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        wav.extend(16_u32.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(1_u16.to_le_bytes());
        wav.extend(8000_u32.to_le_bytes());
        wav.extend(16_000_u32.to_le_bytes());
        wav.extend(2_u16.to_le_bytes());
        wav.extend(16_u16.to_le_bytes());
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.resize(44 + size as usize, 0);
        std::fs::write(&file, wav).unwrap();
        let player = Player::new(0, Options::default()).unwrap();
        assert!(player.set("vo", "null") && player.set("ao", "null"));
        // The null sink and audio queue each buffer 200 ms by default,
        // making time-pos wrap well before B on short audio-only loops.
        assert!(player.set("audio-buffer", "0.04") && player.set("ao-null-buffer", "0.04"));
        (temp, file, player)
    }

    #[test]
    fn relative_seek_tracks_live_time_pending_targets_and_bounds() {
        let mut position = super::TimelinePosition::new(1_200);
        let first = position.relative(Some(37.125), 10_000, 60_000);
        assert_eq!(first, 47_125);
        position.requested(first);
        let second = position.relative(Some(37.126), 10_000, 60_000);
        assert_eq!(second, 57_125);
        position.requested(second);
        assert_eq!(position.relative(None, -10_000, 60_000), 47_125);
        assert_eq!(position.relative(None, i64::MAX, 60_000), 60_000);
        assert_eq!(position.relative(None, i64::MIN, 60_000), 0);
        position.pending_until = Some(Instant::now());
        assert_eq!(position.relative(Some(41.), -10_000, 60_000), 31_000);
    }

    #[test]
    #[ignore = "requires the Windows libmpv runtime. Uses generated PCM and null outputs"]
    fn relative_seek_native_hidden_controls_and_rapid_keys() {
        let (_temp, file, mut player) = synthetic_pcm(90);
        player.open(&file, 0, false, &Default::default()).unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        let stale = loop {
            let status = player.status();
            if status.state == "playing" && status.seekable {
                break status.time;
            }
            assert!(Instant::now() < until && status.state != "error");
            std::thread::sleep(Duration::from_millis(10));
        };
        // Let the playhead advance past the skip size without any status
        // updates. Check time-pos directly so the saved UI sample stays stale.
        player.rate(4.);
        let until = Instant::now() + Duration::from_secs(8);
        while player.ms("time-pos") - stale <= 11_000 {
            assert!(Instant::now() < until, "native clock stopped advancing");
            std::thread::sleep(Duration::from_millis(25));
        }
        player.pause(true);
        let before = player.ms("time-pos");
        assert_eq!(player.position.ms, stale);
        let wait = |player: &mut super::Player, expected: i64| {
            let until = Instant::now() + Duration::from_secs(4);
            loop {
                let status = player.status();
                let actual = player.ms("time-pos");
                if !player.seeking() && actual.abs_diff(expected) < 120 {
                    assert_eq!(status.state, "paused");
                    return;
                }
                assert!(
                    Instant::now() < until,
                    "expected {expected} ms, observed {actual} ms"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        player.seek_by(10_000);
        wait(&mut player, before + 10_000);
        player.seek(15_000);
        for delta in [10_000, 10_000, 10_000, -10_000] {
            player.seek_by(delta);
        }
        wait(&mut player, 35_000);
        player.seek_by(-60_000);
        wait(&mut player, 0);
        player.seek(23_000);
        wait(&mut player, 23_000);
    }

    #[test]
    #[ignore = "requires the Windows libmpv runtime. Uses generated PCM and null outputs"]
    fn playback_tools_native_repeat_range() {
        use super::Player;
        let (_temp, file, mut player) = synthetic_pcm(4);
        let load = |player: &mut Player, preview| {
            player.open(&file, 0, preview, &Default::default()).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                let status = player.status();
                if status.state == "playing" && status.duration > 0 {
                    assert!(status.seekable);
                    assert_eq!(status.repeat_range, None);
                    assert!(
                        serde_json::to_value(&status)
                            .unwrap()
                            .get("repeatRange")
                            .is_none()
                    );
                    break;
                }
                assert!(
                    Instant::now() < until && status.state != "error",
                    "No synthetic PCM"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        load(&mut player, false);
        player.pause(true);
        for rate in [0.25, 0.75, 1.3, 2., 2.5, 3., 1.] {
            player.rate(rate);
            assert!(
                (player.real("speed") - rate).abs() < 0.0001,
                "native rate {rate}"
            );
        }
        assert!(player.cue().is_none());
        player.pause(false);
        let (first, epoch) = player.cue().expect("native clock active");
        std::thread::sleep(Duration::from_millis(125));
        let (next, same_epoch) = player.cue().expect("native clock active");
        assert!(next > first);
        assert_eq!(epoch, same_epoch);
        player.pause(true);
        let pcm = player.status();
        assert!(pcm.lost.is_none() && pcm.av_sync_ms.is_none());
        assert!(player.cached.is_some());
        player.set_repeat_range(Some([250, 1250])).unwrap();
        assert!(player.flag("pause"));
        assert_eq!(player.ms("ab-loop-a"), 250);
        assert_eq!(player.ms("ab-loop-b"), 1250);
        assert_eq!(
            serde_json::to_value(player.status()).unwrap()["repeatRange"],
            serde_json::json!([250, 1250])
        );
        // A malformed replacement leaves the existing native pair untouched.
        assert!(player.set_repeat_range(Some([400, 899])).is_err());
        assert_eq!(player.ms("ab-loop-a"), 250);
        assert_eq!(player.ms("ab-loop-b"), 1250);
        player.pause(false);
        let until = Instant::now() + Duration::from_secs(5);
        let mut previous = 0;
        loop {
            let status = player.status();
            assert_eq!(status.repeat_range, Some([250, 1250]));
            if previous > 900 && status.time < 600 {
                break;
            }
            assert!(Instant::now() < until, "PCM never returned to A");
            previous = status.time;
            std::thread::sleep(Duration::from_millis(15));
        }
        player.set_repeat_range(None).unwrap();
        assert_eq!(player.text("ab-loop-a"), "no");
        assert_eq!(player.text("ab-loop-b"), "no");
        player.set_repeat_range(Some([0, 500])).unwrap();
        player.seek(2600);
        assert_eq!(player.status().repeat_range, None);
        player.set_repeat_range(Some([100, 950])).unwrap();
        load(&mut player, true);
        assert_eq!(player.text("ab-loop-a"), "no");
        assert_eq!(player.text("ab-loop-b"), "no");
        load(&mut player, false);
        player.set_repeat_range(Some([100, 950])).unwrap();
        player.stop();
        assert_eq!(player.repeat_range, None);
        assert_eq!(player.text("ab-loop-a"), "no");
        assert_eq!(player.text("ab-loop-b"), "no");
    }

    #[test]
    fn missing_clock_does_not_rewind_a_seek_or_mask_a_real_restart() {
        let mut pos = super::TimelinePosition::new(4700);
        assert_eq!(pos.update(None), 4700);
        assert_eq!(pos.update(Some(4.70833)), 4708);
        assert_eq!(pos.update(None), 4708);
        assert_eq!(pos.update(Some(0.)), 0);
        assert_eq!(pos.update(Some(-0.002)), 0);
    }

    #[test]
    fn clock_exposes_half_speed_stalls_and_discontinuities() {
        let now = Instant::now();
        let mut clock = super::MediaClock::default();
        assert_eq!(clock.sample(now, 8000), None);
        assert_eq!(clock.sample(now + Duration::from_secs(1), 8500), None);
        assert_eq!(clock.sample(now + Duration::from_secs(2), 9000), Some(0.5));
        assert_eq!(clock.sample(now + Duration::from_secs(4), 9000), Some(0.));
        assert_eq!(clock.sample(now + Duration::from_secs(5), 100), None);
        assert_eq!(clock.sample(now + Duration::from_secs(7), 4100), Some(2.));
    }

    #[test]
    fn presentation_routes_only_streams_that_can_overrun_the_display() {
        for (fps, hz) in [
            (24., 60),
            (30., 59),
            (30., 60),
            (60., 120),
            (120., 240),
            (0., 60),
            (f64::NAN, 60),
            (120., 0),
            (120., 1),
        ] {
            assert!(!exceeds_refresh(fps, hz));
        }
        for (fps, hz) in [
            (24., 24),
            (50., 60),
            (59.94, 60),
            (60., 60),
            (119.88, 60),
            (120., 120),
        ] {
            assert!(exceeds_refresh(fps, hz));
        }
    }

    #[test]
    fn source_pacing_only_recovers_when_video_is_late() {
        let now = Instant::now();
        let mut pacing = FramePacing::default();
        assert_eq!(pacing.change(Some(150.), now), None);
        pacing.policy = FramePolicy::Keep;
        for lag in [None, Some(51.), Some(800.), Some(3000.), Some(-400.)] {
            assert_eq!(pacing.change(lag, now), None);
            assert_eq!(pacing.label(), "Keep every frame");
        }
        pacing.policy = FramePolicy::AutoSync;
        for sample in [
            None,
            Some(f64::NAN),
            Some(-300.),
            Some(0.),
            Some(20.),
            Some(45.),
        ] {
            assert_eq!(pacing.change(sample, now), None);
        }
        assert_eq!(pacing.change(Some(51.), now), Some(true));
        pacing.recovering = true;
        for (ms, lag) in [
            (0, Some(0.)),
            (500, Some(10.)),
            (550, Some(30.)),
            (600, Some(4.)),
            (1100, None),
            (1300, Some(-3.)),
            (1680, Some(2.)),
        ] {
            assert_eq!(pacing.change(lag, now + Duration::from_millis(ms)), None);
        }
        assert_eq!(
            pacing.change(Some(1.), now + Duration::from_millis(1900)),
            Some(false)
        );
    }
}
