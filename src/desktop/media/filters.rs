//! Output-side crop, text placement and opt-in audio processing.
//! Only fixed presets and bounded numeric controls reach the filter graph.
use super::{Options, Player};

pub(crate) const CUSTOM_EQ: usize = 5;
const FREQUENCIES: [u16; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];

impl Options {
    pub(super) fn preload(&self) -> bool {
        self.frame_policy != super::FramePolicy::Device || self.crop != 0
    }

    fn crop_geometry(&self, width: i64, height: i64, pixel_aspect: f64, rotation: i64) -> String {
        let ratio = match self.crop {
            1 => 16. / 9.,
            2 => 4. / 3.,
            3 => 1.85,
            4 => 2.39,
            5 => 1.,
            _ => return String::new(),
        };
        if width <= 0 || height <= 0 {
            return String::new();
        }
        // A landscape selection on a quarter-turned source trims its width.
        let ratio = if rotation.rem_euclid(180) == 90 {
            1. / ratio
        } else {
            ratio
        };
        // mpv's X:Y syntax trims X and Y *pixels* from opposite edges.
        // Specify centred source dimensions instead, before anamorphic stretch.
        let ratio = if pixel_aspect.is_finite() && pixel_aspect > 0. {
            ratio / pixel_aspect
        } else {
            ratio
        };
        let w = ((height as f64 * ratio).round() as i64).clamp(1, width);
        let h = ((width as f64 / ratio).round() as i64).clamp(1, height);
        format!("{w}x{h}")
    }

    pub(super) fn subtitle_layout(&self) -> [(&'static str, &'static str); 3] {
        // sub-pos moves the whole layout relative to its anchor. An offset
        // intended for bottom captions can push top captions off screen.
        let offset = if self.placement == 0 {
            ["96", "100", "88"][self.margin.min(2)]
        } else {
            "100"
        };
        [
            (
                "sub-align-x",
                ["center", "left", "right"][self.alignment.min(2)],
            ),
            (
                "sub-align-y",
                ["bottom", "center", "top"][self.placement.min(2)],
            ),
            ("sub-pos", offset),
        ]
    }

    pub(crate) fn restoring(&self) -> bool {
        let [mode, noise, hum, repair, tone, width] = self.repair;
        !self.passthrough && (mode | hum | repair | tone | width != 0 || noise >= 2)
    }

    // The quiet curve is level dependent. Soft recordings get more gain
    // than loud ones. Never apply a fixed gain boost to unknown material.
    fn restore_pcm(&self, filters: &mut Vec<String>) {
        let [mode, noise, hum, repair, tone, width] = self.repair;
        if !self.restoring() {
            return;
        }
        let tone = if mode == 4 && tone == 0 { 3 } else { tone };
        let width = if mode == 4 && width == 0 { 1 } else { width };
        filters.push("aformat=sample_fmts=fltp".into());
        if hum != 0 {
            let hz = if hum == 1 { 50 } else { 60 };
            filters.push(format!(
                "bandreject=f={hz}:t=q:w=20,bandreject=f={}:t=q:w=28",
                hz * 2
            ));
        }
        if repair & 1 != 0 {
            filters.push("adeclick=window=32:overlap=75".into())
        }
        if repair & 2 != 0 {
            filters.push("adeclip=window=32:overlap=75".into())
        }
        match mode {
            1 | 4 => {
                filters.push("highpass=f=68:p=2,equalizer=f=152:t=q:w=1.1:g=2.6,equalizer=f=295:t=q:w=1.0:g=-2.5,equalizer=f=840:t=q:w=.74:g=2.6,equalizer=f=1700:t=q:w=1.12:g=1.1,equalizer=f=3820:t=q:w=.93:g=-4.7,equalizer=f=4700:t=q:w=2.5:g=-2.9,compand=attacks=0.007:decays=0.8:points=-100/-100|-85/-85|-69/-40|-61/-27|-47/-13|-38/-9|-25/-8|-13/-7|0/-3:soft-knee=5:volume=-30:delay=0.005".into());
            }
            2 => {
                filters.push("highpass=f=75,equalizer=f=290:t=q:w=1:g=-2,equalizer=f=2200:t=q:w=0.9:g=3,adynamicequalizer=threshold=0.04:dfrequency=4000:tfrequency=4000:ratio=2:range=3:attack=8:release=110,acompressor=threshold=0.17:ratio=2.4:attack=9:release=210:makeup=1.35".into());
            }
            3 => {
                filters.push("mcompand=args='0.009,0.22 6 -65/-65,-32/-32,-18/-22,0/-15 230 | 0.006,0.20 6 -65/-65,-38/-34,-22/-19,0/-10 3100 | 0.004,0.13 6 -65/-65,-34/-34,-18/-23,0/-13 0'".into());
            }
            _ => {}
        }
        // FFT overlap contributes 25 ms of group delay. Offset timestamps
        // instead of changing the playback rate or the saved user A/V trim.
        if noise >= 2 || matches!(mode, 1 | 4) && noise == 0 {
            let params = if noise == 3 {
                "nr=10:nf=-34:gs=10"
            } else {
                "nr=8:nf=-38:gs=8"
            };
            filters.push(format!("afftdn={params},asetpts=PTS-0.025/TB"));
        }
        if tone & 1 != 0 {
            filters.push("aformat=channel_layouts=stereo,virtualbass=cutoff=155:strength=0.9,pan=stereo|c0=c0+0.24*c2|c1=c1+0.24*c2".into());
        }
        if tone & 2 != 0 {
            filters.push("aexciter=amount=0.18:drive=3:freq=4200:ceil=14000".into())
        } else if mode == 1 {
            filters.push("aexciter=amount=0.07:drive=2.4:freq=3750:ceil=12000".into())
        }
        if width != 0 {
            let level = if width == 1 { "0.10" } else { "0.19" };
            filters.push(format!("aformat=channel_layouts=stereo,stereowiden=delay=12:feedback=0:crossfeed=0.12:drymix=0.96,stereotools=delay={level}"));
        }
    }

    pub(super) fn audio_filters(&self, spatial: bool) -> String {
        if self.passthrough {
            return String::new();
        }
        let mut filters = Vec::new();
        if let Some(routing) = match self.channels {
            6 => Some("c0=c0|c1=c0"),
            7 => Some("c0=c1|c1=c1"),
            8 => Some("c0=c1|c1=c0"),
            _ => None,
        } {
            // Downmix first so mono inputs and surround dialogue both survive.
            filters.push(format!(
                "aformat=channel_layouts=stereo,pan=stereo|{routing}"
            ));
        }
        self.restore_pcm(&mut filters);
        let mut boosted = false;
        match self.equalizer {
            1 => filters.push("equalizer=f=1800:t=q:w=0.85:g=3".into()),
            2 => filters.push("bass=g=3:f=115".into()),
            3 => filters.push("treble=g=3:f=4500".into()),
            CUSTOM_EQ => {
                if self.preamp_db != 0 {
                    let gain = self.preamp_db.clamp(-12, 12);
                    filters.push(format!("volume={gain}dB"));
                    boosted = gain > 0;
                }
                for (frequency, gain) in FREQUENCIES.into_iter().zip(self.bands_db) {
                    if gain != 0 {
                        // One octave per band. Skip flat bands entirely.
                        let gain = gain.clamp(-12, 12);
                        filters.push(format!("equalizer=f={frequency}:t=q:w=1.414:g={gain}"));
                        boosted |= gain > 0;
                    }
                }
            }
            _ => {}
        }
        // Keep the original Night curve when no compressor was chosen.
        // A separate user selection replaces it instead of compressing twice.
        let compressor = match self.compressor {
            1 => Some("threshold=0.32:ratio=2:attack=15:release=240"),
            2 => Some("threshold=0.18:ratio=3:attack=10:release=200"),
            3 => Some("threshold=0.09:ratio=5:attack=8:release=160"),
            _ if self.equalizer == 4 => Some("threshold=0.09:ratio=5:attack=8:release=160"),
            _ => None,
        };
        if let Some(curve) = compressor {
            filters.push(format!("acompressor={curve}"));
        }
        if self.normalization != 0 {
            // A small smoothing window avoids the default multi-second buffer.
            // Keep channel coupling on to preserve surround balance.
            let maximum = [1, 2, 4, 8][self.normalization.min(3)];
            filters.push(format!("dynaudnorm=f=40:g=5:p=0.95:m={maximum}"));
        }
        if self.restoring() {
            filters.push("alimiter=limit=0.82:attack=3:release=90:level=0:latency=1".into());
        } else if boosted && !spatial {
            // The spatial graph already includes a final limiter. Account
            // for lookahead in the filter's output timestamps.
            filters.push("alimiter=limit=0.97:attack=2:release=65:level=0:latency=1".into());
        }
        let mut graph = if filters.is_empty() {
            String::new()
        } else {
            format!("lavfi=[{}]", filters.join(","))
        };
        if spatial {
            // Keep the separately addressable @space label for pose updates.
            if !graph.is_empty() {
                graph.push(',');
            }
            graph.push_str(&super::super::headphones::graph());
        }
        graph
    }
}

impl Player {
    pub(super) fn apply_crop(&self, width: i64, height: i64, pixel_aspect: f64, rotation: i64) {
        let geometry = self
            .options
            .crop_geometry(width, height, pixel_aspect, rotation);
        // A crop change can itself trigger VIDEO_RECONFIG. Only write when
        // the active stream or the decoder's source dimensions changed.
        if self.text("video-crop") != geometry {
            self.set("file-local-options/video-crop", &geometry);
        }
    }

    pub(super) fn restore_audio_effects(&self) {
        if !self.set("af", &self.options.audio_filters(false)) {
            self.set("af", "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untouched_flat_and_passthrough_outputs_are_unprocessed() {
        let mut options = Options::default();
        assert_eq!(options.audio_filters(false), "");
        options.equalizer = CUSTOM_EQ;
        assert_eq!(options.audio_filters(false), "");
        options.bands_db = [12; 10];
        options.preamp_db = -6;
        options.compressor = 3;
        options.normalization = 2;
        options.passthrough = true;
        assert_eq!(options.audio_filters(true), "");
    }

    #[test]
    fn bands_compression_and_spatial_fallback_keep_a_single_limiter() {
        let mut options = Options {
            equalizer: CUSTOM_EQ,
            bands_db: [0, 3, 0, 0, 0, -6, 0, 0, 0, 12],
            preamp_db: -9,
            compressor: 1,
            normalization: 2,
            ..Default::default()
        };
        for spatial in [false, true] {
            let graph = options.audio_filters(spatial);
            assert!(graph.starts_with("lavfi=[volume=-9dB,equalizer=f=62:"));
            assert_eq!(graph.matches("equalizer=").count(), 3);
            assert!(graph.contains("f=1000:t=q:w=1.414:g=-6"));
            assert!(graph.contains("f=16000:t=q:w=1.414:g=12"));
            assert_eq!(graph.matches("alimiter=").count(), 1);
            assert_eq!(graph.matches("acompressor=").count(), 1);
            assert_eq!(graph.matches("dynaudnorm=").count(), 1);
            assert_eq!(graph.contains(",@space:lavfi=["), spatial);
        }
        options.equalizer = 4;
        assert_eq!(
            options.audio_filters(false).matches("acompressor=").count(),
            1
        );
        assert!(options.audio_filters(false).contains("ratio=2:"));
        options.compressor = 0;
        assert!(options.audio_filters(false).contains("ratio=5:"));
    }

    #[test]
    fn crop_uses_source_pixels_and_respects_anamorphic_video() {
        let mut options = Options::default();
        assert!(!options.preload());
        assert_eq!(options.crop_geometry(1920, 1080, 1., 0), "");
        options.crop = 1;
        assert!(options.preload());
        assert_eq!(options.crop_geometry(1440, 1080, 1., 0), "1440x810");
        assert_eq!(options.crop_geometry(1440, 1080, 4. / 3., 0), "1440x1080");
        assert_eq!(options.crop_geometry(128, 128, 0., 0), "128x72");
        assert_eq!(options.crop_geometry(128, 128, 1., 90), "72x128");
        options.crop = 2;
        assert_eq!(options.crop_geometry(3840, 2160, 1., 0), "2880x2160");
        options.crop = 3;
        assert_eq!(options.crop_geometry(1920, 1080, 1., 0), "1920x1038");
        options.crop = 4;
        assert_eq!(options.crop_geometry(1920, 1080, 1., 0), "1920x803");
        options.crop = 5;
        assert_eq!(options.crop_geometry(1080, 1920, 1., 0), "1080x1080");
        assert_eq!(options.crop_geometry(0, 1080, 1., 0), "");
    }

    #[test]
    fn top_and_centre_text_ignore_bottom_margin() {
        let mut options = Options::default();
        assert_eq!(
            options.subtitle_layout(),
            [
                ("sub-align-x", "center"),
                ("sub-align-y", "bottom"),
                ("sub-pos", "96"),
            ]
        );
        options.margin = 2;
        assert_eq!(options.subtitle_layout()[2].1, "88");
        for placement in [1, 2] {
            options.placement = placement;
            assert_eq!(options.subtitle_layout()[2].1, "100");
        }
    }

    #[test]
    #[ignore = "requires the Windows libmpv runtime. Uses generated pixels and null outputs"]
    fn native_effects_on_synthetic_video() {
        use std::time::{Duration, Instant};
        let mut player = Player::new(
            0,
            Options {
                crop: 1,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(player.set("vo", "null") && player.set("ao", "null"));
        for (crop, rotation, expected) in [
            (1, 0, (128, 72)),
            (2, 0, (128, 96)),
            (3, 0, (128, 69)),
            (4, 0, (128, 54)),
            (5, 0, (128, 128)),
            (1, 1, (72, 128)),
        ] {
            player.options.crop = crop;
            player.options.rotation = rotation;
            assert!(player.set("video-rotate", &(rotation * 90).to_string()));
            player
                .command(&[
                    "loadfile",
                    "av://lavfi:color=color=red:size=128x128:duration=3",
                    "replace",
                ])
                .unwrap();
            let until = Instant::now() + Duration::from_secs(4);
            while !player.presented {
                player.events();
                assert!(
                    Instant::now() < until && !player.error,
                    "No synthetic picture"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            assert_eq!(
                (
                    player.number("video-out-params/crop-w"),
                    player.number("video-out-params/crop-h")
                ),
                expected
            );
            player.stop();
            while !player.flag("idle-active") {
                assert!(Instant::now() < until, "Video probe did not stop");
                std::thread::sleep(Duration::from_millis(5));
            }
            player.presented = false;
        }
    }

    #[test]
    #[ignore = "requires the Windows libmpv runtime. Uses generated tones and null outputs"]
    fn native_effects_on_synthetic_audio() {
        use std::time::{Duration, Instant};
        // Measure the actual PCM downstream of the graph without touching the
        // system mixer or requiring a sample from the user's collection.
        let measure = |options: &Options, spatial: bool| {
            // Stopping a file and waiting for idle can still leave the previous
            // @probe metadata cached. Isolate each PCM measurement in its own
            // player so an old channel layout cannot satisfy the next read.
            let player = Player::new(0, Options::default()).unwrap();
            assert!(player.set("vo", "null") && player.set("ao", "null"));
            let mut graph = options.audio_filters(spatial);
            if !graph.is_empty() {
                graph.push(',');
            }
            graph.push_str("@probe:lavfi=[astats=metadata=1]");
            assert!(player.set("af", &graph));
            player.command(&[
                "loadfile",
                "av://lavfi:sine=frequency=1000:sample_rate=48000:duration=10,volume=2,pan=stereo|c0=c0|c1=0.25*c0",
                "replace",
            ]).unwrap();
            let until = Instant::now() + Duration::from_secs(4);
            loop {
                if player.real("time-pos") >= 0.24 {
                    let levels = [1, 2].map(|channel| {
                        player
                            .text(&format!(
                                "af-metadata/probe/by-key/lavfi.astats.{channel}.RMS_level"
                            ))
                            .parse::<f64>()
                    });
                    if let [Ok(left), Ok(right)] = levels {
                        return [left, right];
                    }
                }
                assert!(Instant::now() < until, "Missing stereo levels from {graph}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let mut options = Options::default();
        for repair in [
            [1, 0, 0, 0, 0, 0],
            [4, 0, 0, 0, 0, 0],
            [2, 1, 1, 0, 0, 0],
            [3, 0, 2, 0, 0, 0],
            [0, 3, 0, 3, 3, 2],
        ] {
            let restored = Options {
                repair,
                ..Default::default()
            };
            let result = measure(&restored, false);
            assert!(
                result
                    .into_iter()
                    .all(|level| level.is_finite() && level < 0.0 && level > -90.0),
                "{repair:?}: {result:?}"
            );
            assert!(
                Options {
                    passthrough: true,
                    ..restored
                }
                .audio_filters(false)
                .is_empty()
            );
        }
        let [left, right] = measure(&options, false);
        assert!((left - right - 12.04).abs() < 0.2);
        options.equalizer = CUSTOM_EQ;
        options.preamp_db = -6;
        assert!((measure(&options, false)[0] - left + 6.).abs() < 0.2);
        options.preamp_db = 0;
        options.bands_db[5] = 6;
        assert!((measure(&options, false)[0] - left - 6.).abs() < 0.2);
        options.equalizer = 0;
        options.compressor = 3;
        assert!(measure(&options, false)[0] < left - 0.5);
        options.compressor = 0;
        options.normalization = 2;
        assert!(measure(&options, false)[0] > left + 3.);
        options.normalization = 0;
        for (channels, expected) in [(6, [left, left]), (7, [right, right]), (8, [right, left])] {
            options.channels = channels;
            for (result, target) in measure(&options, false).into_iter().zip(expected) {
                assert!(
                    (result - target).abs() < 0.2,
                    "Route {channels} measured {result} dB, expected {target} dB"
                );
            }
        }
        options.channels = 0;
        options.equalizer = CUSTOM_EQ;
        options.compressor = 1;
        options.normalization = 1;
        assert!(measure(&options, true).into_iter().all(f64::is_finite));
        let player = Player::new(0, Options::default()).unwrap();
        for index in 0..=2 {
            options.placement = index;
            options.alignment = index;
            for (key, value) in options.subtitle_layout() {
                assert!(player.set(key, value));
            }
        }
    }
}
