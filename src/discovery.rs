//! Local heuristics for opt-in device scans. Explicit file picks are always allowed.
use regex::Regex;
use serde::Deserialize;
use std::sync::LazyLock;

#[derive(Deserialize)]
pub struct Candidate {
    pub name: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub duration: u64,
}

impl Candidate {
    pub fn include(&self) -> bool {
        static PRIVATE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r"(?i)(^|[\\/ _.-])(dcim|camera|whatsapp|telegram video|instagram|snapchat|tiktok|screenshots?|screen[ _.-]?(recordings?|records?|captures?)|captures|reels?|shorts|trailers?|samples?|teasers?|extras?|featurettes?|clips?|music videos?)([\\/ _.-]|$)"
        ).unwrap()
        });
        static RECORDING: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r"(?i)^(?:[0-9]{8}[_-]?[0-9]{6}|(?:vid|img|pxl|gopr|dji|mvimg|snap|screenrecorder|screenrecord|inshot|capcut|recording|video)[ _.-]*\d|[0-9]{12,}|[a-f0-9]{24,})"
        ).unwrap()
        });
        static RELEASE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
            r"(?i)(?:^|[ (._\[-])(?:19[2-9]\d|20[0-3]\d|blu-?ray|b[dr]rip|web[ ._-]?(?:dl|rip)|dvdrip|[xh][ .]?26[45]|(?:480|720|1080|2160|4320)p|uhd|4k|8k)(?:[ )\]._-]|$)"
        ).unwrap()
        });
        if self.name.len() > 1024
            || PRIVATE.is_match(&self.folder)
            || PRIVATE.is_match(&self.name)
            || RECORDING.is_match(&self.name)
        {
            return false;
        }
        if crate::parse_name(&self.name).2.is_some() {
            return true;
        }
        if self.duration > 0 && self.duration < 18 * 60 * 1000 {
            return false;
        }
        let substantial = self.duration >= 40 * 60 * 1000 || self.bytes >= 350 * 1024 * 1024;
        let named_release = RELEASE.is_match(&self.name)
            && (self.duration >= 18 * 60 * 1000 || self.bytes >= 80 * 1024 * 1024);
        let title = crate::parse_name(&self.name).0;
        (substantial || named_release) && title.chars().any(char::is_alphabetic)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_import_skips_phone_recordings_and_samples() {
        let allow = |name: &str, folder: &str, minutes: u64, mb: u64| {
            Candidate {
                name: name.into(),
                folder: folder.into(),
                duration: minutes * 60_000,
                bytes: mb * 1024 * 1024,
            }
            .include()
        };
        assert!(allow("கடல்.S01E04.mp4", "Shows", 0, 1));
        assert!(allow("Life.1x07.mkv", "Drama", 0, 0));
        assert!(allow("The Coast (2025) 1080p.mkv", "Movies", 0, 321));
        assert!(allow("A long film.mp4", "Movies", 95, 0));
        assert!(!allow("VID_20241210_183020.mp4", "Movies", 180, 1500));
        assert!(!allow("Home video.mp4", "DCIM/Camera", 140, 620));
        assert!(!allow("Trailer.S01E04.mp4", "Movies", 3, 20));
        assert!(!allow("clip.1080p.mp4", "Screen recordings", 130, 821));
        assert!(!allow("Concert.4k.mov", "Movies", 1, 510));
        assert!(!allow("vacation.mp4", "Movies", 12, 30));
    }
}
