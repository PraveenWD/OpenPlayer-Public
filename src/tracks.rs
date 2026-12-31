//! Language choices are independent of playback and progress. Labels are built
//! from known fields, never a raw release name, URL or subtitle filename.
use crate::Catalog;
use regex::Regex;
use rusqlite::{OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Default, Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(default)]
pub struct Choices {
    /// Per-kind embedded stream number, starting at one. Zero = automatic.
    pub audio: i32,
    /// Zero = automatic, -1 = off, -2 and lower = attached caption.
    pub subtitles: i32,
    /// Host-only reference. Never expose this string to the embedded UI.
    pub external: Option<String>,
}

impl Choices {
    pub fn resolve_external<'a>(&self, files: impl Iterator<Item = &'a str>) -> i32 {
        if self.subtitles >= -1 {
            return self.subtitles;
        }
        let Some(name) = self.external.as_deref() else {
            return 0;
        };
        files
            .take(256)
            .position(|v| v == name)
            .map_or(0, |i| -2 - i as i32)
    }
}

impl Catalog {
    pub fn choices(&self, id: i64) -> Result<Choices> {
        Ok(self
            .0
            .query_row(
                "SELECT audio,subtitles,external FROM track_choices WHERE video=?1",
                [id],
                |row| {
                    Ok(Choices {
                        audio: row.get(0)?,
                        subtitles: row.get(1)?,
                        external: row.get(2)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }
    pub fn set_choices(&self, id: i64, prefs: &Choices) -> Result<()> {
        if !(0..=256).contains(&prefs.audio)
            || !(-257..=256).contains(&prefs.subtitles)
            || (prefs.subtitles < -1) != prefs.external.is_some()
            || prefs
                .external
                .as_ref()
                .is_some_and(|s| s.is_empty() || s.len() > 32768)
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        self.0.execute(
            "INSERT INTO track_choices(video,audio,subtitles,external) VALUES(?1,?2,?3,?4)
             ON CONFLICT(video) DO UPDATE SET audio=excluded.audio,subtitles=excluded.subtitles,external=excluded.external",
            params![id,prefs.audio,prefs.subtitles,prefs.external])?;
        Ok(())
    }
}

#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Descriptor {
    pub language: String,
    pub title: String,
    pub codec: String,
    pub channels: i32,
    pub layout: String,
    pub bitrate: i64,
    pub ad: bool,
    pub cc: bool,
    pub atmos: bool,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Label {
    pub name: String,
    pub language: String,
    pub ad: bool,
    pub cc: bool,
    pub atmos: bool,
}

// ISO language identifiers and English names from .NET neutral cultures.
// Use a controlled vocabulary even when uploaders put marketing in the track title.
fn language_name(raw: &str) -> Option<&'static str> {
    let key = raw.trim();
    if key.len() < 2 || key.len() > 60 {
        return None;
    }
    let key = match key.to_ascii_lowercase().as_str() {
        "fre" => "fr",
        "ger" => "de",
        "dut" => "nl",
        "chi" => "zh",
        "cze" => "cs",
        "gre" => "el",
        "slo" => "sk",
        "wel" => "cy",
        "rum" => "ro",
        "per" => "fa",
        "may" => "ms",
        "ice" => "is",
        "bur" => "my",
        "tib" => "bo",
        "baq" => "eu",
        "arm" => "hy",
        "geo" => "ka",
        "alb" => "sq",
        "bangla" | "ben" | "bn" => "Bengali",
        _ => key,
    };
    if key == "Bengali" {
        return Some("Bengali");
    }
    for line in include_str!("languages.txt").lines() {
        let mut values = line.split('|');
        let (two, three, name) = (values.next()?, values.next()?, values.next()?);
        if [two, three, name]
            .iter()
            .any(|v| key.eq_ignore_ascii_case(v))
        {
            return Some(name);
        }
    }
    match key {
        "தமிழ்" => Some("Tamil"),
        "සිංහල" => Some("Sinhala"),
        "हिन्दी" | "हिंदी" => Some("Hindi"),
        "తెలుగు" => Some("Telugu"),
        "മലയാളം" => Some("Malayalam"),
        "ಕನ್ನಡ" => Some("Kannada"),
        "বাংলা" => Some("Bengali"),
        "中文" => Some("Chinese"),
        "日本語" => Some("Japanese"),
        "العربية" => Some("Arabic"),
        "한국어" => Some("Korean"),
        _ => None,
    }
}

impl Descriptor {
    fn language(&self, title: &str) -> Option<&'static str> {
        let tag = self.language.split(['-', '_']).next().unwrap_or_default();
        if let Some(n) = language_name(tag) {
            return Some(n);
        }
        // Prefer bracketed language tags. Never turn a URL component such as
        // "in" or "it" into a language and never echo a custom title verbatim.
        title
            .split(['[', ']', '(', ')'])
            .rev()
            .take(20)
            .find_map(|s| language_name(s.trim()))
            .or_else(|| {
                title
                    .split(|c: char| c.is_whitespace() || "[]()_-,".contains(c))
                    .filter(|s| s.chars().count() >= 3 && !s.contains(['.', ':', '/']))
                    .take(32)
                    .find_map(language_name)
            })
    }
    pub fn label(&self, audio: bool, index: usize) -> Label {
        static RATE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"(?i)\b(\d{1,5})\s*k(?:bps|bit/s|b/s)\b").unwrap());
        static CONFIG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?:^|[^0-9.])([1-9]\.[01](?:\.[246])?)(?:$|[^0-9.])").unwrap()
        });
        static AD: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\b(?:audio[ -]?description|descriptive audio|visually impaired|described video|AD)\b").unwrap()
        });
        static CC: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)\b(?:SDH|CC|closed captions?|hearing impaired)\b").unwrap()
        });
        let title: String = self.title.chars().take(512).collect();
        let mut name = self
            .language(&title)
            .map(String::from)
            .unwrap_or_else(|| format!("Track {index}"));
        let language = name.clone();
        let ad = audio && (self.ad || AD.is_match(&title));
        let cc = !audio && (self.cc || CC.is_match(&title));
        let format = self.codec.to_ascii_lowercase();
        let atmos = audio && (self.atmos || format.contains("atmos") || format.contains("joc"));
        if audio {
            let layout = CONFIG
                .captures(&self.layout)
                .and_then(|c| c.get(1))
                .map(|s| s.as_str());
            let channels = match self.channels {
                1 => "1.0",
                2 => "2.0",
                3 => "3.0",
                4 => "4.0",
                5 => "5.0",
                6 => "5.1",
                7 => "6.1",
                8 => "7.1",
                _ => CONFIG
                    .captures(&title)
                    .and_then(|c| c.get(1))
                    .map_or("", |m| m.as_str()),
            };
            let channels = layout.unwrap_or(channels);
            if !channels.is_empty() {
                name.push(' ');
                name.push_str(channels)
            }
            let rate = if (1000..=100_000_000).contains(&self.bitrate) {
                Some((self.bitrate + 500) / 1000)
            } else {
                RATE.captures(&title)
                    .and_then(|c| c[1].parse::<i64>().ok())
                    .filter(|v| *v > 0)
            };
            if let Some(kbps) = rate {
                name.push_str(&format!(" ({kbps}kbps)"))
            }
            if ad {
                name.push_str(" [Audio Description]")
            }
        } else {
            if cc {
                name.push_str(" [CC]")
            }
            if title.to_ascii_lowercase().contains("forced") {
                name.push_str(" [Forced]")
            }
        }
        Label {
            name,
            language,
            ad,
            cc,
            atmos,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn never_copy_a_release_tag_or_url_into_a_track_label() {
        for (lang, rate) in [
            ("Tamil", 640),
            ("Telugu", 640),
            ("Hindi", 640),
            ("English", 192),
        ] {
            let d = Descriptor {
                title: format!("www.example.invalid - [DD+5.1 - {rate}Kbps] - [{lang}]"),
                ..Default::default()
            };
            assert_eq!(d.label(true, 1).name, format!("{lang} 5.1 ({rate}kbps)"));
        }
        let mut d = Descriptor {
            language: "tam".into(),
            title: "https://example.org [5.1 - 640kbps]".into(),
            channels: 2,
            bitrate: 192_000,
            ..Default::default()
        };
        assert_eq!(d.label(true, 1).name, "Tamil 2.0 (192kbps)");
        d.language = "es-MX".into();
        d.channels = 8;
        d.bitrate = 1_536_000;
        d.codec = "audio/eac3-joc".into();
        let label = d.label(true, 1);
        assert!(label.atmos);
        assert_eq!(label.name, "Spanish 7.1 (1536kbps)");
        let unknown = Descriptor {
            title: "www.example.com".into(),
            ..Default::default()
        };
        assert_eq!(unknown.label(true, 2).name, "Track 2");
        let sub = Descriptor {
            title: "[English] (SDH) https://example.org".into(),
            ..Default::default()
        };
        assert_eq!(sub.label(false, 1).name, "English [CC]");
        assert!(
            !Descriptor {
                codec: "TrueHD".into(),
                ..Default::default()
            }
            .label(true, 1)
            .atmos
        );
    }

    #[test]
    fn track_selection_is_local_to_the_file_and_never_changes_resume() {
        let path = tempfile::tempdir().unwrap();
        let dbfile = path.path().join("lib.db");
        let mut db = Catalog::open(&dbfile).unwrap();
        let ids = db
            .import(&["One", "Two"].map(|s| crate::Source {
                location: s.into(),
                name: format!("{s}.mp4"),
            }))
            .unwrap();
        let pref = Choices {
            audio: 2,
            subtitles: -2,
            external: Some("clip.ta.srt".into()),
        };
        db.set_choices(ids[0], &pref).unwrap();
        drop(db);
        let db = Catalog::open(&dbfile).unwrap();
        assert_eq!(db.choices(ids[0]).unwrap(), pref);
        assert_eq!(db.choices(ids[1]).unwrap(), Choices::default());
        assert_eq!(
            pref.resolve_external(["clip.en.srt", "clip.ta.srt"].into_iter()),
            -3
        );
        assert_eq!(pref.resolve_external(["clip.en.srt"].into_iter()), 0);
        assert!(
            db.items()
                .unwrap()
                .iter()
                .all(|v| v.position == 0 && v.played == 0)
        );
        assert!(
            db.set_choices(
                ids[0],
                &Choices {
                    audio: -1,
                    ..Default::default()
                }
            )
            .is_err()
        );
        db.forget(ids[0]).unwrap();
        assert_eq!(db.choices(ids[0]).unwrap(), Choices::default());
    }
}
