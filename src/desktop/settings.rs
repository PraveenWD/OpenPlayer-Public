use super::media;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Setting {
    Speed,
    Resume,
    Repeat,
    Sleep,
    Hide,
    Deinterlace,
    Rotation,
    Crop,
    Flip,
    Aspect,
    Zoom,
    Brightness,
    Contrast,
    Saturation,
    Hue,
    Gamma,
    Gain,
    Encoding,
    Styling,
    Eq,
    EqPreamp,
    Eq31,
    Eq62,
    Eq125,
    Eq250,
    Eq500,
    Eq1000,
    Eq2000,
    Eq4000,
    Eq8000,
    Eq16000,
    Compressor,
    Normalize,
    Restore,
    AudioNoise,
    Hum,
    Repair,
    Harmonics,
    Width,
    Pitch,
    Ink,
    Position,
    Alignment,
    Placement,
    Outline,
    Font,
    Background,
    Skip,
    Fit,
    Hold,
    AutoNext,
    Video,
    SourceFrames,
    Low,
    Sound,
    Spatial,
    Language,
    Captions,
    Subtitles,
    Size,
    Filter,
    Scan,
    Online,
    Previews,
    PreviewSound,
    Appearance,
    Accent,
    InterfaceSize,
    Corners,
    Motion,
    MotionSpeed,
    SmoothMotion,
    GenreRows,
    StreamRam,
    StreamDisk,
    AdvancedBrightness,
    LightSmart,
    LightShadows,
    LightHighlights,
    LightContrast,
    LightHdr,
    BoostSound,
    Immersive,
    NextMovie,
    Denoise,
    Enhance,
    PauseControls,
    PauseMoments,
    PauseSpeed,
    PauseTracks,
    PauseEpisodes,
    PauseInfo,
    AudioVisual,
}
use Setting::*;

// Display order is 1–10 seconds, then Never. The first five stored
// indices have always meant 3, 2, 5, 10 and Never on Windows.
const HIDE_STORAGE: [usize; 11] = [5, 1, 0, 6, 2, 7, 8, 9, 10, 3, 4];

const EQ_BANDS: [Setting; 10] = [
    Eq31, Eq62, Eq125, Eq250, Eq500, Eq1000, Eq2000, Eq4000, Eq8000, Eq16000,
];
const GAIN_DB: [i8; 9] = [0, -12, -9, -6, -3, 3, 6, 9, 12];

pub const PAGES: [(&str, &[Setting]); 3] = [
    (
        "Playback",
        &[Speed, Hide, Skip, Fit, Hold, AutoNext, Video, SourceFrames],
    ),
    (
        "Audio & subtitles",
        &[Sound, Spatial, Language, Captions, Subtitles, Size],
    ),
    ("Library", &[Filter, Scan, Online, Low]),
];
pub const GROUPS: &[(&str, &[Setting])] = &[
    ("Home", &[GenreRows, Previews, PreviewSound, Online]),
    ("Stream", &[StreamRam, StreamDisk]),
    (
        "Playback",
        &[Speed, Resume, AutoNext, NextMovie, Repeat, Sleep, Low],
    ),
    (
        "Appearance",
        &[
            Appearance,
            Accent,
            InterfaceSize,
            Corners,
            Motion,
            MotionSpeed,
            SmoothMotion,
        ],
    ),
    ("Controls", &[Hide, Skip, Hold]),
    (
        "Auto pause",
        &[
            PauseControls,
            PauseMoments,
            PauseSpeed,
            PauseTracks,
            PauseEpisodes,
            PauseInfo,
        ],
    ),
    (
        "Video",
        &[
            Fit,
            Aspect,
            Crop,
            Zoom,
            Video,
            SourceFrames,
            Rotation,
            Flip,
            Deinterlace,
        ],
    ),
    (
        "Picture",
        &[
            AdvancedBrightness,
            LightSmart,
            LightShadows,
            LightHighlights,
            LightContrast,
            LightHdr,
            Denoise,
            Enhance,
            Brightness,
            Contrast,
            Saturation,
            Hue,
            Gamma,
        ],
    ),
    (
        "Audio",
        &[
            Sound,
            BoostSound,
            Immersive,
            Spatial,
            Language,
            Restore,
            AudioNoise,
            Hum,
            Repair,
            Harmonics,
            Width,
            Eq,
            Pitch,
            Gain,
            Compressor,
            Normalize,
            AudioVisual,
        ],
    ),
    (
        "Graphic equalizer",
        &[
            EqPreamp, Eq31, Eq62, Eq125, Eq250, Eq500, Eq1000, Eq2000, Eq4000, Eq8000, Eq16000,
        ],
    ),
    (
        "Subtitles",
        &[
            Captions, Subtitles, Size, Font, Ink, Placement, Alignment, Position, Outline,
            Background, Encoding, Styling,
        ],
    ),
    ("Files", &[Filter, Scan]),
];
const LANGUAGES: &[&str] = &[
    "Auto",
    "Tamil",
    "English",
    "Sinhala",
    "Hindi",
    "Malayalam",
    "Telugu",
    "Kannada",
    "Spanish",
    "French",
    "Japanese",
    "Korean",
    "Arabic",
];
const CODES: &[&str] = &[
    "",
    "ta,tam",
    "en,eng",
    "si,sin",
    "hi,hin",
    "ml,mal",
    "te,tel",
    "kn,kan",
    "es,spa",
    "fr,fra,fre",
    "ja,jpn",
    "ko,kor",
    "ar,ara",
];
// Existing positions are saved in device preferences. Append new speeds.
const SPEEDS: [f64; 12] = [
    1., 1.25, 1.5, 1.75, 2., 0.5, 0.75, 0.25, 2.25, 2.5, 2.75, 3.,
];

impl Setting {
    pub fn available(self) -> bool {
        if self != Spatial {
            return true;
        }
        static MOBILE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
            #[link(name = "PowrProf")]
            unsafe extern "system" {
                fn PowerDeterminePlatformRoleEx(version: u32) -> i32;
            }
            // POWER_PLATFORM_ROLE_V2 reports the OEM role. No serial numbers
            // or battery assumptions. Mobile laptops and slates are portable.
            matches!(unsafe { PowerDeterminePlatformRoleEx(2) }, 2 | 8)
        });
        *MOBILE
    }

    pub fn label(self) -> &'static str {
        match self {
            Speed => "Playback speed",
            Appearance => "Theme",
            Accent => "Accent colour",
            InterfaceSize => "Text size",
            Corners => "Corners",
            Motion => "Animations",
            MotionSpeed => "Animation speed",
            SmoothMotion => "Smooth animations",
            GenreRows => "Group by genre",
            StreamRam => "RAM cache",
            StreamDisk => "Disk cache",
            PauseControls => "Player controls",
            PauseMoments => "Moments",
            PauseSpeed => "Playback speed",
            PauseTracks => "Audio & subtitles",
            PauseEpisodes => "Episodes",
            PauseInfo => "Playback info & tools",
            NextMovie => "Play next movie",
            Denoise => "Video noise reduction",
            Enhance => "Video enhancement",
            Resume => "Remember position",
            Repeat => "Repeat",
            Sleep => "Sleep timer",
            Hide => "Hide controls after",
            Deinterlace => "Deinterlacing",
            Rotation => "Video rotation",
            Crop => "Video crop",
            Flip => "Flip video",
            Aspect => "Aspect ratio",
            Zoom => "Video zoom",
            LightSmart => "Smart brightness",
            LightShadows => "Shadow enhancement",
            LightHighlights => "Highlight protection",
            LightContrast => "Dynamic contrast",
            LightHdr => "HDR mode",
            AdvancedBrightness => "Advanced brightness",
            BoostSound => "Boost sound",
            Immersive => "Dolby Atmos",
            Brightness => "Brightness",
            Contrast => "Contrast",
            Saturation => "Saturation",
            Hue => "Hue",
            Gamma => "Gamma",
            Gain => "ReplayGain",
            Encoding => "Text encoding",
            Styling => "Styled subtitles",
            Eq => "Equalizer",
            EqPreamp => "Preamp",
            Eq31 => "31 Hz",
            Eq62 => "62 Hz",
            Eq125 => "125 Hz",
            Eq250 => "250 Hz",
            Eq500 => "500 Hz",
            Eq1000 => "1 kHz",
            Eq2000 => "2 kHz",
            Eq4000 => "4 kHz",
            Eq8000 => "8 kHz",
            Eq16000 => "16 kHz",
            Compressor => "Audio compressor",
            Normalize => "Volume normalization",
            Restore => "Audio enhancement",
            AudioNoise => "Audio noise reduction",
            AudioVisual => "Audio visual",
            Hum => "Hum filter",
            Repair => "Click and clipping repair",
            Harmonics => "Harmonic enhancement",
            Width => "Stereo width",
            Pitch => "Preserve audio pitch",
            Ink => "Text colour",
            Position => "Bottom margin",
            Placement => "Subtitle position",
            Alignment => "Text alignment",
            Outline => "Text outline",
            Font => "Subtitle font",
            Background => "Subtitle background",
            Skip => "Skip interval",
            Fit => "Picture size",
            Hold => "Hold for 2×",
            AutoNext => "Play next episode",
            Video => "Video decoder",
            SourceFrames => "Frame timing",
            Low => "Low memory mode",
            Sound => "Audio output",
            Spatial => "Spatial audio",
            Language => "Audio language",
            Captions => "Show subtitles",
            Subtitles => "Subtitle language",
            Size => "Subtitle size",
            Filter => "Movies and series only",
            Scan => "Scan Videos at launch",
            Online => "Online title details",
            Previews => "Autoplay previews",
            PreviewSound => "Preview sound",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Appearance => "theme",
            Accent => "accent",
            InterfaceSize => "interfaceSize",
            Corners => "corners",
            Motion => "motion",
            MotionSpeed => "motionSpeed",
            SmoothMotion => "smoothMotion",
            GenreRows => "genreRows",
            StreamRam => "streamRam",
            StreamDisk => "streamDisk",
            PauseControls => "pauseControls",
            PauseMoments => "pauseMoments",
            PauseSpeed => "pauseSpeed",
            PauseTracks => "pauseTracks",
            PauseEpisodes => "pauseEpisodes",
            PauseInfo => "pauseInfo",
            NextMovie => "nextMovie",
            Denoise => "denoise",
            Enhance => "enhance",
            Speed => "rate",
            Resume => "resume",
            Repeat => "repeat",
            Sleep => "sleep",
            Hide => "hide",
            Skip => "skip",
            Hold => "hold",
            AutoNext => "autonext",
            Fit => "fit",
            Video => "videoMode",
            SourceFrames => "frameTiming",
            Rotation => "rotation",
            Crop => "crop",
            Flip => "flip",
            Aspect => "aspect",
            Zoom => "zoom",
            LightSmart => "lightSmart",
            LightShadows => "lightShadows",
            LightHighlights => "lightHighlights",
            LightContrast => "lightContrast",
            LightHdr => "lightHdr",
            AdvancedBrightness => "advancedBrightness",
            BoostSound => "boostSound",
            Immersive => "surround",
            Brightness => "brightness",
            Contrast => "contrast",
            Saturation => "saturation",
            Hue => "hue",
            Gamma => "gamma",
            Gain => "gain",
            Encoding => "encoding",
            Styling => "styling",
            Deinterlace => "deinterlace",
            Low => "low",
            Sound => "output",
            Spatial => "spatialMode",
            Language => "audio",
            Eq => "eq",
            EqPreamp => "eqPreamp",
            Eq31 => "eq31",
            Eq62 => "eq62",
            Eq125 => "eq125",
            Eq250 => "eq250",
            Eq500 => "eq500",
            Eq1000 => "eq1000",
            Eq2000 => "eq2000",
            Eq4000 => "eq4000",
            Eq8000 => "eq8000",
            Eq16000 => "eq16000",
            Compressor => "compressor",
            Normalize => "normalize",
            Restore => "restore",
            AudioNoise => "audioNoise",
            AudioVisual => "audioVisual",
            Hum => "hum",
            Repair => "repair",
            Harmonics => "harmonics",
            Width => "stereoWidth",
            Pitch => "pitch",
            Captions => "captions",
            Subtitles => "text",
            Size => "size",
            Ink => "ink",
            Position => "position",
            Placement => "subtitlePosition",
            Alignment => "subtitleAlignment",
            Outline => "subtitleOutline",
            Font => "subtitleFont",
            Background => "background",
            Filter => "filter",
            Scan => "autoscan",
            Online => "online",
            Previews => "previews",
            PreviewSound => "previewSound",
        }
    }
    pub fn hint(self) -> &'static str {
        match self {
            SourceFrames => {
                "Keep every frame sends late frames to the screen too. If the picture falls behind the sound, choose Auto sync to skip late frames. Your display limits visible fps."
            }
            Video => {
                "Direct GPU samples hardware decoder surfaces without an extra copy. Switch back to Auto if you see edge artifacts or a blank picture."
            }
            Appearance => {
                "System follows the device appearance. Monochrome leaves video and artwork in colour."
            }
            Denoise => "Smooths grain in flat areas. Extra GPU work. Applies to the next video.",
            Enhance => {
                "Sharpens edges without changing the resolution. Extra GPU work. Applies to the next video."
            }
            AdvancedBrightness => {
                "Show the sun button in the player. Adjust each video from 0% to 200%. 100% is the original picture."
            }
            LightHdr => "Choose Original to keep HDR videos at their original brightness.",
            BoostSound => {
                "Allow up to 200% for quiet tracks. Loud sounds may clip. Encoded HDMI audio stays at the original level."
            }
            Immersive => {
                "Auto prefers an available Atmos track in the selected language. Your sound system determines the output."
            }
            StreamRam => {
                "Load upcoming video in memory for smoother playback. Up to 24 MB, or 8 MB in low memory mode. Applies to the next stream."
            }
            StreamDisk => {
                "Reuse recent chunks when you seek back. Up to 128 MB of temporary encrypted storage, cleared when you close the stream."
            }
            GenreRows => "Show each title in its main genre. Unmatched titles stay in Local.",
            NextMovie => {
                "Play the next release in the series, then a newer film in the same genre."
            }
            MotionSpeed => "Changes menus and transitions. Video speed stays the same.",
            SmoothMotion => "Ease in and out when browsing. Turn off for simpler movement.",
            Previews => {
                "Plays short previews on Home and title pages. Disabled in low memory mode."
            }
            PreviewSound => {
                "Plays sound during previews. The speaker button also changes this setting."
            }
            Online => {
                "Cinemeta, Wikidata, MetaHub and Wikimedia can see your IP when loading titles, cast and posters. These lookups do not use the Stream proxy. Turn off for local artwork only."
            }
            Spatial => {
                "Fixed creates a stereo headphone mix. Head tracking uses OpenTrack yaw on this computer at 127.0.0.1 port 4242. Without a signal, it stays fixed. HDMI passthrough bypasses the mix."
            }
            Sound => {
                "Auto follows the active device. HDMI passthrough sends sound to a compatible receiver without audio effects. Left, right and swap use the stereo mix."
            }
            Low => {
                "Reduces buffering and motion. Turns off previews and scrub thumbnails. Keeps video resolution."
            }
            Eq => {
                "Choose a preset or tune the graphic equalizer. HDMI passthrough bypasses audio effects."
            }
            EqPreamp | Eq31 | Eq62 | Eq125 | Eq250 | Eq500 | Eq1000 | Eq2000 | Eq4000 | Eq8000
            | Eq16000 => {
                "Changes select Custom for the next video. Lower the preamp if boosted bands sound distorted."
            }
            Compressor => {
                "Softens loud peaks. A selected strength replaces the Night preset's compression."
            }
            Normalize => "Raises quiet passages. Stronger settings can bring up background noise.",
            Restore => {
                "Studio surround adds stereo depth and balances dialogue. Start at low volume. Applies to decoded audio on the next play. Passthrough stays original."
            }
            AudioVisual => {
                "Animation for audio playback on this screen. Sound and video quality stay unchanged."
            }
            AudioNoise => {
                "Reduces steady hiss. Auto reduces hiss in Quiet recordings and Studio surround."
            }
            Hum => "Use the matching frequency for a steady electrical buzz.",
            Repair => "Reduces isolated clicks or short clipped peaks. Adds processing time.",
            Harmonics => "Adds warmth or clearer highs. Bass uses a stereo mix.",
            Width => {
                "Spreads mono or narrow stereo over two channels. Turn off to preserve surround."
            }
            Sleep => {
                "Starts at Play and continues across episodes. Change the active timer in Playback info."
            }
            Gain => "Balances audio using track or album gain tags. Requires decoded audio.",
            Aspect => "Applies to Fit and Fill. Stretch always fills the window.",
            Crop => "Trims the edges around the centre without stretching the picture.",
            Flip => {
                "Mirrors the picture without flipping subtitles. Uses the GPU on the next video."
            }
            Encoding => "Fallback when an external subtitle file is not UTF-8.",
            Styling => "Use the file's ASS styles or apply your text settings.",
            Placement | Alignment | Font => {
                "Applies to text subtitles. Styled captions may keep their own layout."
            }
            Outline => "Applies to text with a transparent subtitle background.",
            Position => "Moves bottom-aligned text up or down.",
            Filter => "Applied to automatic scans. Chosen files and folders are always included.",
            _ => "",
        }
    }
    pub fn values(self) -> &'static [&'static str] {
        match self {
            Appearance => &["Dark", "Light", "OLED Black", "Monochrome", "System"],
            Accent => &["Red", "Custom"],
            InterfaceSize => &["Default", "Small", "Large"],
            Corners => &["Default", "Square", "Rounded"],
            Immersive => &["Auto", "Off"],
            Motion => &["System", "Reduced", "Off"],
            MotionSpeed => &["Slow", "Normal", "Fast"],
            Denoise => &["Off", "Light", "Medium", "Strong"],
            Enhance => &["Off", "Subtle", "Balanced", "Strong"],
            Repeat => &["Off", "Current video", "Series"],
            Sleep => &["Off", "15 min", "30 min", "45 min", "60 min", "90 min"],
            Hide => &[
                "1 second",
                "2 seconds",
                "3 seconds",
                "4 seconds",
                "5 seconds",
                "6 seconds",
                "7 seconds",
                "8 seconds",
                "9 seconds",
                "10 seconds",
                "Never",
            ],
            Deinterlace => &["Auto", "On", "Off"],
            Rotation => &["Original", "90°", "180°", "270°"],
            Flip => &["Off", "Horizontal", "Vertical"],
            Eq => &[
                "Off",
                "Dialogue",
                "More bass",
                "Clear highs",
                "Night",
                "Custom",
            ],
            EqPreamp | Eq31 | Eq62 | Eq125 | Eq250 | Eq500 | Eq1000 | Eq2000 | Eq4000 | Eq8000
            | Eq16000 => &[
                "0 dB", "−12 dB", "−9 dB", "−6 dB", "−3 dB", "+3 dB", "+6 dB", "+9 dB", "+12 dB",
            ],
            Compressor | Normalize => &["Off", "Gentle", "Balanced", "Strong"],
            Restore => &[
                "Off",
                "Quiet recordings",
                "Clear dialogue",
                "Night listening",
                "Studio surround",
            ],
            AudioNoise => &["Auto", "Off", "Light", "Strong"],
            AudioVisual => &["Bloom", "Silk", "Orbit", "Still"],
            Hum => &["Off", "50 Hz", "60 Hz"],
            Repair => &["Off", "Clicks", "Clipping", "Both"],
            Harmonics => &["Off", "Bass", "Detail", "Bass and detail"],
            Width => &["Original", "Subtle", "Wide"],
            Ink => &["White", "Yellow", "Off white", "Green"],
            Position => &["Normal", "Low", "High"],
            Placement => &["Bottom", "Centre", "Top"],
            Alignment => &["Centre", "Left", "Right"],
            Outline => &["Normal", "Thin", "Thick", "Off"],
            Font => &["Segoe UI", "Arial", "Georgia", "Consolas"],
            Background => &["Transparent", "Shadow", "Black"],
            Speed => &[
                "1×", "1.25×", "1.5×", "1.75×", "2×", "0.5×", "0.75×", "0.25×", "2.25×", "2.5×",
                "2.75×", "3×",
            ],
            Skip => &["10 seconds", "15 seconds", "30 seconds", "5 seconds"],
            Fit => &["Fit", "Fill", "Stretch"],
            Video => &["Auto", "Software", "Direct GPU"],
            SourceFrames => &["Device default", "Keep every frame", "Auto sync"],
            Spatial => &["Device", "Fixed", "Head tracking"],
            Sound => &[
                "Auto",
                "Stereo",
                "HDMI passthrough",
                "Up to 5.1",
                "Up to 7.1",
                "Mono",
                "Left only",
                "Right only",
                "Swap left and right",
            ],
            Aspect | Crop => &["Original", "16:9", "4:3", "1.85:1", "2.39:1", "1:1"],
            Zoom => &["100%", "110%", "125%", "150%", "200%", "75%"],
            Brightness | Contrast | Saturation | Hue | Gamma => {
                &["Normal", "−30", "−15", "−5", "+5", "+15", "+30"]
            }
            LightHdr => &["Auto", "Original"],
            Gain => &["Off", "Track", "Album"],
            Encoding => &[
                "Auto",
                "Western European",
                "Central European",
                "Cyrillic",
                "Arabic",
                "Japanese",
                "Simplified Chinese",
                "Korean",
            ],
            Styling => &["Original", "Override styles", "Plain text"],
            Language | Subtitles => LANGUAGES,
            Size => &["Normal", "Large", "Extra large", "Small"],
            _ => &["Off", "On"],
        }
    }
    fn initial(self) -> usize {
        if matches!(self, Hide | Appearance | Corners) {
            return 2;
        }
        usize::from(matches!(
            self,
            Hold | AutoNext
                | GenreRows
                | StreamRam
                | LightSmart
                | LightShadows
                | LightHighlights
                | LightContrast
                | MotionSpeed
                | SmoothMotion
                | Captions
                | Filter
                | Resume
                | Pitch
                | Previews
                | PreviewSound
                | SourceFrames
        ))
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(from = "BTreeMap<String, usize>")]
pub struct Preferences(BTreeMap<Setting, usize>);

// Ignore retired keys individually. An old overlay preference must not reset
// the user's language, sound, or playback selections on upgrade.
impl From<BTreeMap<String, usize>> for Preferences {
    fn from(saved: BTreeMap<String, usize>) -> Self {
        let mut prefs = Self::default();
        for (name, index) in saved {
            if let Ok(key) = serde_json::from_value(serde_json::Value::String(name)) {
                // Restoring a saved band must not turn a preset back into Custom.
                prefs.store(key, index);
            }
        }
        prefs
    }
}

impl Preferences {
    // Zero restores the brand accent. Other values encode RGB plus one,
    // allowing pure black without another preference or an arbitrary string.
    pub fn accent(&self) -> Option<String> {
        let rgb = self.0.get(&Accent)?.checked_sub(1)?;
        (rgb <= 0xff_ffff).then(|| format!("#{rgb:06X}"))
    }
    pub fn get(&self, key: Setting) -> usize {
        if key == Accent {
            return usize::from(self.accent().is_some());
        }
        if key == Hide {
            return self
                .0
                .get(&Hide)
                .and_then(|stored| HIDE_STORAGE.iter().position(|n| n == stored))
                .unwrap_or_else(|| Hide.initial());
        }
        self.0
            .get(&key)
            .copied()
            .filter(|&v| v < key.values().len())
            .unwrap_or_else(|| key.initial())
    }
    pub fn enabled(&self, key: Setting) -> bool {
        self.get(key) != 0
    }
    pub fn value(&self, key: Setting) -> &'static str {
        key.values()[self.get(key)]
    }
    fn store(&mut self, key: Setting, value: usize) -> bool {
        if value < key.values().len() || key == Accent && value <= 0x100_0000 {
            self.0.insert(key, value);
            return true;
        }
        false
    }
    pub fn set(&mut self, key: Setting, value: usize) {
        if key == Hide {
            if let Some(&stored) = HIDE_STORAGE.get(value) {
                self.store(Hide, stored);
            }
            return;
        }
        if self.store(key, value) && (key == EqPreamp || EQ_BANDS.contains(&key)) {
            self.0.insert(Eq, media::CUSTOM_EQ);
        }
    }
    pub fn cycle(&mut self, key: Setting, forward: bool) {
        let len = key.values().len();
        let delta = if forward { 1 } else { len - 1 };
        self.set(key, (self.get(key) + delta) % len);
    }
    pub fn light_flags(&self) -> u8 {
        [
            LightSmart,
            LightShadows,
            LightHighlights,
            LightContrast,
            LightHdr,
        ]
        .iter()
        .enumerate()
        .fold(0, |mask, (i, key)| {
            mask | (u8::from(self.enabled(*key)) << i)
        })
    }
    pub fn speed(&self) -> f64 {
        SPEEDS[self.get(Speed)]
    }
    pub fn hide_delay(&self) -> Option<std::time::Duration> {
        let index = self.get(Hide);
        (index < HIDE_STORAGE.len() - 1).then(|| std::time::Duration::from_secs(index as u64 + 1))
    }
    pub fn skip(&self) -> i64 {
        [10000, 15000, 30000, 5000][self.get(Skip)]
    }
    /// Most previews can use the same output as full playback. Keep the
    /// lightweight demux and picture options local to the sample file. A
    /// different audio route or a custom GPU pass needs a fresh output.
    pub fn output_options(&self, preview: bool) -> media::Options {
        let normal = self.options(false);
        if preview
            && (normal.spatial != 0
                || normal.passthrough
                || normal.advanced_light
                || normal.boost_sound
                || normal.flip != 0
                || normal.denoise != 0
                || normal.enhance != 0
                || normal.restoring())
        {
            self.options(true)
        } else {
            normal
        }
    }
    pub fn options(&self, preview: bool) -> media::Options {
        media::Options {
            listen_only: false,
            mute_cast: false,
            low_memory: self.enabled(Low) || preview,
            advanced_light: !preview && self.enabled(AdvancedBrightness),
            boost_sound: !preview && self.enabled(BoostSound) && self.get(Sound) != 2,
            prefer_atmos: !preview && self.get(Immersive) == 0,
            frame_policy: match self.get(SourceFrames) {
                1 if !preview => media::FramePolicy::Keep,
                2 if !preview => media::FramePolicy::AutoSync,
                _ => media::FramePolicy::Device,
            },
            mute_preview: !self.enabled(PreviewSound),
            pitch: self.enabled(Pitch),
            rotation: self.get(Rotation),
            crop: self.get(Crop),
            flip: if preview { 0 } else { self.get(Flip) },
            deinterlace: self.get(Deinterlace),
            equalizer: self.get(Eq),
            preamp_db: GAIN_DB[self.get(EqPreamp)],
            bands_db: EQ_BANDS.map(|key| GAIN_DB[self.get(key)]),
            compressor: self.get(Compressor),
            normalization: self.get(Normalize),
            repair: if preview {
                [0; 6]
            } else {
                [Restore, AudioNoise, Hum, Repair, Harmonics, Width]
                    .map(|setting| self.get(setting))
            },
            gain: self.get(Gain),
            channels: self.get(Sound),
            spatial: if preview || !Spatial.available() || matches!(self.get(Sound), 2 | 6..=8) {
                0
            } else {
                self.get(Spatial)
            },
            aspect: self.get(Aspect),
            zoom: self.get(Zoom),
            picture: [Brightness, Contrast, Saturation, Hue, Gamma].map(|k| self.get(k)),
            denoise: if preview { 0 } else { self.get(Denoise) },
            enhance: if preview { 0 } else { self.get(Enhance) },
            encoding: self.get(Encoding),
            styling: self.get(Styling),
            ink: self.get(Ink),
            margin: self.get(Position),
            placement: self.get(Placement),
            alignment: self.get(Alignment),
            outline: self.get(Outline),
            font: self.get(Font),
            background: self.get(Background),
            decoder: match self.get(Video) {
                1 => media::Decoder::Software,
                2 => media::Decoder::DirectGpu,
                _ => media::Decoder::Auto,
            },
            passthrough: self.get(Sound) == 2 && !preview,
            stereo: matches!(self.get(Sound), 1 | 6..=8),
            audio_language: CODES[self.get(Language)].into(),
            subtitle_language: CODES[self.get(Subtitles)].into(),
            no_subtitles: !self.enabled(Captions) || preview,
            subtitle_size: [100, 115, 130, 85][self.get(Size)],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use open_player_core::Catalog;

    #[test]
    fn changing_a_band_selects_custom_but_restoring_saved_bands_does_not() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.value(Eq), "Off");
        assert_eq!(prefs.options(false).bands_db, [0; 10]);
        prefs.set(Eq1000, usize::MAX);
        assert_eq!(prefs.value(Eq), "Off");
        prefs.set(EqPreamp, 3);
        assert_eq!(prefs.value(Eq), "Custom");
        for (i, key) in EQ_BANDS.into_iter().enumerate() {
            prefs.set(Eq, 0);
            prefs.set(key, i % 8 + 1);
            assert_eq!(prefs.value(Eq), "Custom");
            assert_eq!(prefs.options(false).bands_db[i], GAIN_DB[i % 8 + 1]);
        }
        prefs.set(Eq, 2);
        let saved = serde_json::to_string(&prefs).unwrap();
        let mut restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(restored.value(Eq), "More bass");
        assert_eq!(restored.options(false), prefs.options(false));
        restored.cycle(Eq31, true);
        assert_eq!(restored.value(Eq), "Custom");
        assert_eq!(restored.options(false).preamp_db, -6);
        assert_eq!(restored.options(false).bands_db[0], -9);
    }

    #[test]
    fn brightness_options_remain_local_and_survive_restart() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.light_flags(), 15);
        assert!(!prefs.options(false).advanced_light);
        assert!(!prefs.options(false).boost_sound);
        prefs.set(AdvancedBrightness, 1);
        prefs.set(BoostSound, 1);
        prefs.set(LightShadows, 0);
        prefs.set(LightHdr, 1);
        let mut saved: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(saved.light_flags(), 29);
        assert!(saved.options(false).advanced_light && saved.options(false).boost_sound);
        assert!(!saved.options(true).advanced_light && !saved.options(true).boost_sound);
        saved.set(Sound, 2);
        assert!(!saved.options(false).boost_sound);
    }

    #[test]
    fn new_controls_are_opt_in_and_survive_a_round_trip() {
        let mut prefs = Preferences::default();
        for key in [
            Crop, Flip, Compressor, Normalize, Font, Alignment, Placement, Outline,
        ] {
            assert_eq!(prefs.get(key), 0);
            prefs.set(key, 2);
        }
        prefs.set(Spatial, 1);
        for mode in 6..=8 {
            prefs.set(Sound, mode);
            let output = prefs.options(false);
            assert!(output.stereo && !output.passthrough);
            assert_eq!(output.spatial, 0);
        }
        let saved = serde_json::to_string(&prefs).unwrap();
        let restored: Preferences = serde_json::from_str(&saved).unwrap();
        let options = restored.options(false);
        assert_eq!(options.crop, 2);
        assert_eq!(options.flip, 2);
        assert_eq!(options.compressor, 2);
        assert_eq!(options.normalization, 2);
        assert_eq!(options.font, 2);
        assert_eq!(options.alignment, 2);
        assert_eq!(options.placement, 2);
        assert_eq!(options.outline, 2);
        assert_eq!(restored.output_options(true).flip, 0);
    }

    #[test]
    fn appearance_and_opt_in_filters_survive_an_upgrade() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.value(Appearance), "OLED Black");
        prefs.set(Appearance, 0);
        let dark: Preferences =
            serde_json::from_str(&serde_json::to_string(&prefs).unwrap()).unwrap();
        assert_eq!(dark.value(Appearance), "Dark");
        assert_eq!(prefs.options(false).denoise, 0);
        assert_eq!(prefs.options(false).enhance, 0);
        prefs.set(Appearance, 2);
        prefs.set(Denoise, 1);
        prefs.set(Enhance, 3);
        for (value, hex) in [
            (1, "#000000"),
            (0x42d9ac, "#42D9AB"),
            (0x1000000, "#FFFFFF"),
        ] {
            prefs.set(Accent, value);
            let saved = serde_json::to_string(&prefs).unwrap();
            let restored: Preferences = serde_json::from_str(&saved).unwrap();
            assert_eq!(restored.accent().as_deref(), Some(hex));
            assert_eq!(restored.value(Appearance), "OLED Black");
            assert_eq!(restored.options(false).denoise, 1);
            assert_eq!(restored.options(false).enhance, 3);
            assert_eq!(restored.options(true).denoise, 0);
            assert_eq!(restored.options(true).enhance, 0);
        }
        prefs.set(Accent, 0);
        prefs.set(Accent, usize::MAX);
        assert_eq!(prefs.accent(), None);
    }

    #[test]
    fn controls_timeout_preserves_saved_indices_and_uses_all_seconds() {
        let mut prefs = Preferences::default();
        assert_eq!(prefs.value(Hide), "3 seconds");
        for (index, old) in ["3 seconds", "2 seconds", "5 seconds", "10 seconds", "Never"]
            .iter()
            .enumerate()
        {
            let saved = serde_json::json!({"Hide":index});
            let restored: Preferences = serde_json::from_value(saved.clone()).unwrap();
            assert_eq!(restored.value(Hide), *old);
            assert_eq!(serde_json::to_value(restored).unwrap(), saved);
        }
        for i in 0..=10 {
            prefs.set(Hide, i);
            let restored: Preferences =
                serde_json::from_value(serde_json::to_value(&prefs).unwrap()).unwrap();
            assert_eq!(restored.get(Hide), i);
            let delay = restored.hide_delay().map(|duration| duration.as_secs());
            if i == 10 {
                assert_eq!(delay, None);
                assert_eq!(restored.value(Hide), "Never");
            } else {
                assert_eq!(delay, Some(i as u64 + 1));
                assert_eq!(
                    restored.value(Hide),
                    format!("{} second{}", i + 1, if i == 0 { "" } else { "s" })
                );
            }
        }
        prefs.set(Hide, usize::MAX);
        assert_eq!(prefs.value(Hide), "Never");
        prefs.cycle(Hide, true);
        assert_eq!(prefs.value(Hide), "1 second");
    }

    #[test]
    fn retired_overlay_does_not_reset_saved_preferences() {
        let saved = r#"{"Stats":1,"Language":1,"Style":0,"Unknown":1}"#;
        let prefs: Preferences = serde_json::from_str(saved).unwrap();
        assert_eq!(prefs.value(Language), "Tamil");
        assert!(!serde_json::to_string(&prefs).unwrap().contains("Style"));
        assert!(!serde_json::to_string(&prefs).unwrap().contains("Stats"));
        assert!(
            GROUPS
                .iter()
                .all(|(_, group)| group.iter().all(|setting| setting.key() != "statistics"))
        );
    }
    #[test]
    fn previews_reuse_only_compatible_outputs() {
        let mut prefs = Preferences::default();
        for enabled in [0, 1] {
            prefs.set(PreviewSound, enabled);
            assert_eq!(prefs.output_options(true), prefs.output_options(false));
            assert_eq!(prefs.output_options(true).mute_preview, enabled == 0);
        }
        for (key, value) in [(Sound, 2), (Denoise, 3), (Enhance, 1), (Flip, 1)] {
            prefs.set(key, value);
            let sample = prefs.output_options(true);
            assert_ne!(sample, prefs.output_options(false));
            assert!(sample.low_memory && sample.no_subtitles && !sample.passthrough);
            assert_eq!((sample.denoise, sample.enhance), (0, 0));
            prefs.set(key, 0);
        }
    }
    #[test]
    fn settings_round_trip_and_recording_privacy() {
        let db = Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let mut values = Preferences::default();
        assert!(!values.enabled(Online) && !values.enabled(Scan));
        assert!(values.enabled(Hold) && values.enabled(Filter) && values.enabled(Captions));
        assert_eq!(values.options(false).frame_policy, media::FramePolicy::Keep);
        assert_eq!(
            values.options(true).frame_policy,
            media::FramePolicy::Device
        );
        values.set(SourceFrames, 2);
        assert_eq!(
            values.options(false).frame_policy,
            media::FramePolicy::AutoSync
        );
        assert_eq!(
            values.options(true).frame_policy,
            media::FramePolicy::Device
        );
        values.set(SourceFrames, 0);
        assert_eq!(
            values.options(false).frame_policy,
            media::FramePolicy::Device
        );
        assert_eq!(values.options(false).decoder, media::Decoder::Auto);
        values.set(Video, 2);
        assert_eq!(values.options(false).decoder, media::Decoder::DirectGpu);
        values.cycle(Language, true);
        values.cycle(Speed, false);
        assert_eq!(values.speed(), 3.0);
        values.set(Speed, 6); // A 0.75× preference from an older installation.
        values.cycle(Online, true);
        db.put_preferences("windows", &serde_json::to_string(&values).unwrap())
            .unwrap();
        let read: Preferences = serde_json::from_str(&db.preferences("windows").unwrap()).unwrap();
        assert!(read.enabled(Online));
        assert_eq!(read.value(Language), "Tamil");
        assert_eq!(read.speed(), 0.75);
        assert_eq!(read.options(false).audio_language, "ta,tam");
        assert!(read.options(true).no_subtitles);
        let mut keys = std::collections::HashSet::new();
        for (_, items) in GROUPS {
            for setting in *items {
                assert!(keys.insert(setting.key()));
                assert!(setting.initial() < setting.values().len());
            }
        }
        values.set(Sound, 4);
        values.set(Contrast, 2);
        assert_eq!(values.options(false).channels, 4);
        assert_eq!(values.options(false).picture, [0, 2, 0, 0, 0]);
    }
}
