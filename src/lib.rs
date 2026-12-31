//! Device-local catalog and episode parsing. Each host resolves its own media
//! references. Only the platform host opens the actual media.
pub mod discovery;
pub mod facts;
pub mod local_list;
pub mod party;
pub mod playlists;
mod shelf_cache;
#[cfg(test)]
mod test_art;
pub use shelf_cache::ShelfMatch;
mod title_matches;
pub mod torrent;
pub mod tracks;
use regex::Regex;
use rusqlite::{Connection, Result, params};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::LazyLock};

#[cfg(target_os = "android")]
mod android;
#[cfg(any(
    test,
    target_os = "android",
    target_vendor = "apple",
    feature = "catalog-ffi"
))]
mod bridge;
#[cfg(any(test, target_vendor = "apple", feature = "catalog-ffi"))]
mod ffi;

pub const EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "m4v", "webm", "mov", "avi", "ts", "m2ts", "mts", "mpg", "mpeg", "3gp", "flv",
    "wmv", "ogv", "vob", "mxf", "3g2", "3gpp", "asf", "f4v", "m2v", "mpe", "m1v", "m2p", "divx",
    "rm", "rmvb", "ogm", "dv", "m2t", "m4s", "h264", "h265", "hevc", "av1", "ivf", "y4m",
];

// Audio is opt-in through the file picker. Folder and device discovery
// always use the video extension list independently.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "wav", "wave", "aac", "m4a", "m4b", "opus", "oga", "ogg", "mka", "weba", "wma",
    "aif", "aiff", "ape", "alac", "ac3", "eac3", "dts", "amr", "wv", "au", "caf", "mp2", "tta",
    "dsf", "dff",
];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            AUDIO_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .and_then(|s| s.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

#[derive(Debug, Deserialize)]
pub struct Source {
    pub location: String,
    pub name: String,
}

/// A native host confirmed the original location is missing. Never sent to the UI.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MissingEntry {
    pub id: i64,
    pub location: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Subtitle {
    pub location: String,
    pub name: String,
}

impl Subtitle {
    pub fn label(&self) -> String {
        let name = match self.language() {
            Some("ta") => "Tamil",
            Some("si") => "Sinhala",
            Some("en") => "English",
            Some("hi") => "Hindi",
            Some("ml") => "Malayalam",
            Some("te") => "Telugu",
            Some("kn") => "Kannada",
            Some("ar") => "Arabic",
            Some("fr") => "French",
            Some("de") => "German",
            Some("es") => "Spanish",
            Some("ja") => "Japanese",
            Some("zh") => "Chinese",
            Some("ko") => "Korean",
            Some("pt") => "Portuguese",
            Some("bn") => "Bengali",
            Some("ur") => "Urdu",
            Some("ru") => "Russian",
            _ => return self.name.clone(),
        };
        format!("{name}  ·  {}", self.name)
    }

    pub fn language(&self) -> Option<&'static str> {
        let stem = Path::new(&self.name).file_stem()?.to_str()?;
        stem.split(['.', '_', '-', ' ', '(', ')', '[', ']'])
            .rev()
            .find_map(|part| {
                Some(match part.to_lowercase().as_str() {
                    "ta" | "tam" | "tamil" | "தமிழ்" => "ta",
                    "si" | "sin" | "sinhala" | "සිංහල" => "si",
                    "en" | "eng" | "english" => "en",
                    "hi" | "hin" | "hindi" | "हिन्दी" | "हिंदी" => "hi",
                    "ml" | "mal" | "malayalam" => "ml",
                    "te" | "tel" | "telugu" => "te",
                    "kn" | "kan" | "kannada" => "kn",
                    "ar" | "ara" | "arabic" => "ar",
                    "fr" | "fra" | "fre" | "french" => "fr",
                    "de" | "deu" | "ger" | "german" => "de",
                    "es" | "spa" | "spanish" => "es",
                    "ja" | "jpn" | "japanese" => "ja",
                    "zh" | "chi" | "zho" | "chinese" => "zh",
                    "ko" | "kor" | "korean" => "ko",
                    "pt" | "por" | "portuguese" => "pt",
                    "bn" | "ben" | "bengali" => "bn",
                    "ur" | "urd" | "urdu" => "ur",
                    "ru" | "rus" | "russian" => "ru",
                    _ => return None,
                })
            })
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    #[serde(rename = "streamBytes", skip_serializing_if = "Option::is_none")]
    pub stream_bytes: Option<u64>,
    pub id: i64,
    pub location: String,
    pub name: String,
    pub title: String,
    #[serde(rename = "metadataId", skip_serializing_if = "Option::is_none")]
    pub metadata_id: Option<String>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub position: i64,
    pub duration: i64,
    pub played: i64,
    pub finished: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default, rename = "audioOnly")]
    pub audio_only: bool,
}

impl Item {
    pub fn is_stream(&self) -> bool {
        self.location.starts_with("opstream:")
    }

    pub fn lookup_title(&self) -> &str {
        self.metadata_id.as_deref().unwrap_or(&self.title)
    }

    pub fn watching(&self) -> bool {
        !self.hidden && self.position > 0 && self.duration > 0 && !self.finished
    }
    pub fn label(&self) -> String {
        match (self.season, self.episode) {
            (Some(s), Some(e)) => format!("{} · S{s:02} E{e:02}", self.title),
            _ => self.title.clone(),
        }
    }
}

fn parse_name(name: &str) -> (String, Option<u32>, Option<u32>) {
    // Match a distributor prefix only at a release boundary. Dots within a
    // normal title (e.g. A.B.C.) are word separators, not a host to discard.
    static SOURCE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?ix)^[\s\[({_-]*(?:(?:https?://)?www[.][a-z0-9][a-z0-9-]*(?:[.][a-z0-9-]+)*[.][a-z]{2,16}|(?:https?://)?[a-z0-9][a-z0-9-]+[.](?:com|org|net|in|info|site|xyz|tv|example))[/\s\])}_-]+").unwrap()
    });
    static EPISODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(.+?)[. _-]+s([0-9]{1,3})[. _-]*e([0-9]{1,4})(?:[. _-]|$)").unwrap()
    });
    static ALT_EPISODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(.+?)[. _-]+(?:season[. _-]*)?([0-9]{1,2})(?:x|[. _-]+(?:ep(?:isode)?|e)[ ._-]*)([0-9]{1,4})(?:[. _-]|$)").unwrap()
    });
    static QUALITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?ix)[.\s_\[(+-]+(?:
                (?:360|480|540|576|720|1080|1440|2160|4320)[pi]|[48]k|uhd|fhd|
                (?:amzn|nf|dsnp|atvp|hmax|jio)[\s._-]+web[\s._-]?(?:dl|rip)|web[\s._-]?(?:dl|rip|hd)|hdcam(?:rip)?|camrip|blu[\s._-]?ray|(?:bd|br|dvd|hd|tv)rip|remux|
                [hx][.]?26[45]|hevc|avc|av1|xvid|(?:8|10|12)[\s._-]?bit|
                hdr(?:10\+?)?|dolby[\s._-]?vision|dd[p+]?(?:[\s._-]?[257][.]?[01])?|
                e?ac[\s._-]?3|aac|dts(?:[\s._-]?hd)?|atmos|\d{2,4}kbps|
                \d+(?:[.]\d+)?[mg]b|e?subs?
            )(?:[.\s_\[\]()+-]|$)",
        )
        .unwrap()
    });
    static LANGUAGE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:[. _\[\]()+&-]+(?:tamil|telugu|hindi|malayalam|kannada|english|bengali|sinhala|marathi|punjabi|urdu|தமிழ்|తెలుగు|हिन्दी|multi|dual|audio|dub(?:bed)?|hq|true|original|tam|tel|hin|mal|kan|eng))+[. _\[\]()+&-]*$").unwrap()
    });
    static END_YEAR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)^(.+?)[. _\[(-]+((?:19|20)\d{2})[\]) ]*$").unwrap());
    let path = Path::new(name);
    let audio = is_audio(path);
    let stem = if is_video(path) || audio {
        path.file_stem().and_then(|s| s.to_str()).unwrap_or(name)
    } else {
        name
    };
    let stem = SOURCE.replace(stem, "");
    let stem = stem.trim();
    if audio {
        return (
            if stem.is_empty() {
                "Audio".into()
            } else {
                stem.replace('_', " ")
            },
            None,
            None,
        );
    }
    // Strip distributor handles before matching episode numbers and quality tags.
    static CHANNEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\s*[\[(]?@[a-z0-9_]{2,}(?:[ ._-]+studios?\b)?[\]) ._-]+").unwrap()
    });
    let stem = CHANNEL.replace(stem, "");
    let stem = stem.as_ref();
    static RELEASE_YEAR: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?ix)^(.+?)[.\s_\[(+-]+((?:19|20)[0-9]{2})[\])]*[.\s_\[(+-]+(?:proper|repack|uncut|extended(?:[. _-]+edition)?|remastered|director['’]?s[. _-]+cut|multi[. _-]?audio|dual[. _-]?audio|amzn|nf|dsnp|web|hd|brrip)(?:[.\s_\[\]()+-]|$)").unwrap()
    });
    let clean = |s: &str| {
        let s = RELEASE_YEAR.captures(s).map_or(s, |m| &s[..m.get(2).unwrap().end()]);
        let quality = QUALITY.find(s);
        let head = quality
            .map_or(s, |m| &s[..m.start()])
            .trim_end_matches(['.', '_', '-', ' ']);
        let mut title = head;
        // Leave words like "English" in an ordinary film title alone.
        if let Some(lang) = LANGUAGE.find(head) {
            let before = &head[..lang.start()];
            let tag = lang.as_str();
            let marked = tag.contains(['_', '.', '-', '[', '(', '+', '&'])
                || tag.split_whitespace().count() > 1;
            let has_hq = tag
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.eq_ignore_ascii_case("hq"));
            if END_YEAR.is_match(before) || (marked && (quality.is_some() || has_hq)) {
                title = before;
            }
        }
        let title = title.trim_matches(['.', '_', '-', ' ']);
        let title = END_YEAR.replace(title, "$1 $2");
        title
            .replace(['.', '_'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    if let Some(c) = EPISODE
        .captures(stem)
        .or_else(|| ALT_EPISODE.captures(stem))
    {
        let show = clean(&c[1]);
        if !show.is_empty() {
            return (show, c[2].parse().ok(), c[3].parse().ok());
        }
    }
    let title = clean(stem);
    (
        if title.is_empty() {
            if stem.is_empty() {
                "Untitled".into()
            } else {
                stem.to_string()
            }
        } else {
            title
        },
        None,
        None,
    )
}

/// Each row keeps indexes into the current items snapshot. Movies are distinct
/// even if their names match. One show groups all its seasons in numeric order.
#[derive(Debug, Serialize)]
pub struct Row {
    pub current: usize,
    pub entries: Vec<usize>,
}

pub fn group(items: &[Item]) -> Vec<Row> {
    let mut rows: Vec<Row> = vec![];
    let mut series = std::collections::HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if item.episode.is_some() {
            let key = (item.title.to_lowercase(), item.is_stream());
            let row = *series.entry(key).or_insert(rows.len());
            if let Some(row) = rows.get_mut(row) {
                row.entries.push(index);
                continue;
            }
        }
        rows.push(Row {
            current: index,
            entries: vec![index],
        });
    }
    for row in rows.iter_mut().filter(|r| r.entries.len() > 1) {
        row.entries
            .sort_by_key(|&i| (items[i].season, items[i].episode, items[i].id));
        let recent = &items[row.current];
        if recent.played == 0 || recent.finished {
            row.current = row
                .entries
                .iter()
                .copied()
                .find(|&i| !items[i].finished)
                .unwrap_or(row.entries[0]);
        }
    }
    rows
}

/// Rows contain indices into the grouped catalog, one item per movie or show.
/// Only nonempty collections are published to the native clients.
#[derive(Debug, Serialize)]
pub struct Shelf {
    pub title: &'static str,
    pub rows: Vec<usize>,
}

pub fn shelves(items: &[Item], groups: &[Row]) -> Vec<Shelf> {
    let mut watching = Vec::new();
    let mut streams = Vec::new();
    let mut movies = Vec::new();
    let mut audio = Vec::new();
    let mut shows = Vec::new();
    let mut added = Vec::with_capacity(groups.len());
    for (index, group) in groups.iter().enumerate() {
        let item = &items[group.current];
        if item.watching() {
            watching.push(index);
        }
        // A completed episode may already point at the next unplayed one.
        // Inspect the group, but expose only its row index, never the source.
        if item.is_stream()
            && group.entries.iter().any(|&i| {
                let video = &items[i];
                video.played > 0 || video.position > 0 || video.finished
            })
        {
            streams.push(index);
        }
        if item.audio_only {
            audio.push(index);
        } else if item.episode.is_some() {
            shows.push(index);
        } else {
            movies.push(index);
        }
        added.push((
            std::cmp::Reverse(
                group
                    .entries
                    .iter()
                    .map(|&i| items[i].id)
                    .max()
                    .unwrap_or_default(),
            ),
            index,
        ));
    }
    added.sort_unstable();
    let added = added.into_iter().map(|(_, i)| i).collect::<Vec<_>>();
    let mixed = !movies.is_empty() && !shows.is_empty();
    let mut result = Vec::with_capacity(6);
    for (title, rows) in [
        ("Continue Watching", watching),
        ("Stream", streams),
        ("Recently Added", added),
        ("Shows", shows),
        ("Movies", movies),
        ("Audio", audio),
    ] {
        if !rows.is_empty() && (mixed || !matches!(title, "Movies" | "Shows")) {
            result.push(Shelf { title, rows });
        }
    }
    result
}

pub struct Catalog(Connection);

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.execute_batch(
            "PRAGMA busy_timeout=4000;
            PRAGMA cache_size=-1024;
            PRAGMA foreign_keys=ON;
            CREATE TABLE IF NOT EXISTS preferences (
                host TEXT PRIMARY KEY, settings TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS videos (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                location TEXT NOT NULL UNIQUE, name TEXT NOT NULL, title TEXT NOT NULL,
                season INTEGER, episode INTEGER, position INTEGER NOT NULL DEFAULT 0,
                duration INTEGER NOT NULL DEFAULT 0, played INTEGER NOT NULL DEFAULT 0,
                finished INTEGER NOT NULL DEFAULT 0
            );
            CREATE TABLE IF NOT EXISTS track_choices (
                video INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
                audio INTEGER NOT NULL DEFAULT 0, subtitles INTEGER NOT NULL DEFAULT 0,
                external TEXT
            );
            CREATE TABLE IF NOT EXISTS series_art (
                series TEXT PRIMARY KEY,
                video INTEGER NOT NULL UNIQUE REFERENCES videos(id) ON DELETE CASCADE,
                position INTEGER NOT NULL CHECK(position BETWEEN 0 AND 604800000)
            );
            CREATE TABLE IF NOT EXISTS episode_dismissals (
                video INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE
            );
            CREATE TRIGGER IF NOT EXISTS restore_episode AFTER UPDATE OF played ON videos
                WHEN NEW.episode IS NOT NULL AND (NEW.position>0 OR NEW.finished=1)
                BEGIN
                    DELETE FROM episode_dismissals WHERE video=NEW.id;
                END;
            CREATE TABLE IF NOT EXISTS bookmarks (
                video INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
                position INTEGER NOT NULL CHECK(position>=0),
                PRIMARY KEY(video,position)
            );
            CREATE TABLE IF NOT EXISTS subtitles (
                video INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
                location TEXT NOT NULL, name TEXT NOT NULL,
                PRIMARY KEY(video, location)
            );",
        )?;
        db.execute_batch(playlists::SCHEMA)?;
        db.execute_batch(torrent::history::SCHEMA)?;
        // Re-index titles once on upgrade. Keep video IDs, file locations,
        // language choices, pinned scenes, list membership and progress.
        if db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 1 {
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            {
                let mut read = tx.prepare("SELECT id, name, title, season, episode FROM videos")?;
                let mut rows = read.query([])?;
                let mut write =
                    tx.prepare("UPDATE videos SET title=?2, season=?3, episode=?4 WHERE id=?1")?;
                let mut scene =
                    tx.prepare("UPDATE OR REPLACE series_art SET series=?2 WHERE video=?1")?;
                while let Some(row) = rows.next()? {
                    let id: i64 = row.get(0)?;
                    let parsed = parse_name(&row.get::<_, String>(1)?);
                    if parsed != (row.get(2)?, row.get(3)?, row.get(4)?) {
                        let (title, season, episode) = parsed;
                        write.execute(params![id, title, season, episode])?;
                        if episode.is_some() {
                            scene.execute(params![id, title.to_lowercase()])?;
                        }
                    }
                }
            }
            tx.pragma_update(None, "user_version", 1)?;
            tx.commit()?;
        }
        // Group membership uses the same Unicode case folding as group().
        // SQLite's built-in lower() alone cannot match non-ASCII show names.
        if db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 2 {
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('videos') WHERE name='series_key')",
                [],
                |r| r.get::<_, bool>(0),
            )? {
                tx.execute_batch(
                    "ALTER TABLE videos ADD COLUMN series_key TEXT;
                    ALTER TABLE videos ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0;",
                )?;
            }
            {
                let mut read =
                    tx.prepare("SELECT id,title FROM videos WHERE episode IS NOT NULL")?;
                let mut rows = read.query([])?;
                let mut write = tx.prepare("UPDATE videos SET series_key=?2 WHERE id=?1")?;
                while let Some(row) = rows.next()? {
                    write.execute(params![
                        row.get::<_, i64>(0)?,
                        row.get::<_, String>(1)?.to_lowercase()
                    ])?;
                }
            }
            tx.execute_batch("CREATE INDEX IF NOT EXISTS episodes_by_series ON videos(series_key) WHERE series_key IS NOT NULL;
                CREATE TRIGGER IF NOT EXISTS restore_watching AFTER UPDATE OF played ON videos
                    WHEN OLD.hidden=1 AND (NEW.position>0 OR NEW.finished=1)
                    BEGIN
                        UPDATE videos SET hidden=0 WHERE id=NEW.id OR series_key=NEW.series_key;
                    END;")?;
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        if db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))? < 5 {
            // A release suffix is a display correction, not a replaced file.
            // Keep explicit title matches when a series key changes as well.
            let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
            tx.execute_batch("DROP TRIGGER IF EXISTS clear_replaced_match")?;
            {
                let mut read = tx.prepare(
                    "SELECT id,name,title,episode IS NOT NULL FROM videos WHERE name GLOB '*[0-9][0-9][0-9][0-9]*' OR title LIKE '%hq%' OR title LIKE '@%'",
                )?;
                let mut rows = read.query([])?;
                let mut update =
                    tx.prepare("UPDATE videos SET title=?2,series_key=?3 WHERE id=?1")?;
                let mut scene =
                    tx.prepare("UPDATE OR IGNORE series_art SET series=?2 WHERE video=?1")?;
                while let Some(row) = rows.next()? {
                    let name: String = row.get(1)?;
                    let (title, _, episode) = parse_name(&name);
                    if title != row.get::<_, String>(2)?
                        && episode.is_some() == row.get::<_, bool>(3)?
                    {
                        let id: i64 = row.get(0)?;
                        let key = episode.map(|_| title.to_lowercase());
                        update.execute(params![id, title, key])?;
                        if let Some(key) = key {
                            scene.execute(params![id, key])?;
                        }
                    }
                }
            }
            tx.execute_batch(title_matches::SCHEMA)?;
            tx.pragma_update(None, "user_version", 5)?;
            tx.commit()?;
        } else {
            db.execute_batch(title_matches::SCHEMA)?;
        }
        db.execute_batch(shelf_cache::SCHEMA)?;
        Ok(Self(db))
    }

    pub fn preferences(&self, host: &str) -> Result<String> {
        self.0.query_row(
            "SELECT coalesce((SELECT settings FROM preferences WHERE host=?1),'')",
            [host],
            |row| row.get(0),
        )
    }

    pub fn put_preferences(&self, host: &str, value: &str) -> Result<()> {
        Self::write_preferences(&self.0, host, value)
    }

    fn write_preferences(db: &rusqlite::Connection, host: &str, value: &str) -> Result<()> {
        db.execute(
            "INSERT INTO preferences(host,settings) VALUES(?1,?2)
            ON CONFLICT(host) DO UPDATE SET settings=excluded.settings",
            params![host, value],
        )?;
        Ok(())
    }

    /// Preserve progress and visibility when the same folder is added again.
    pub fn import(&mut self, sources: &[Source]) -> Result<Vec<i64>> {
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let ids = Self::import_rows(&tx, sources)?;
        tx.commit()?;
        Ok(ids)
    }

    fn import_rows(tx: &rusqlite::Transaction<'_>, sources: &[Source]) -> Result<Vec<i64>> {
        let corrections = title_matches::corrected_series(tx)?;
        let mut ids = Vec::with_capacity(sources.len());
        {
            let mut upsert = tx.prepare(
                "INSERT INTO videos (location, name, title, season, episode, series_key, hidden)
                VALUES (?1,?2,?3,?4,?5,?6,
                    coalesce((SELECT hidden FROM videos WHERE series_key=?6 LIMIT 1),0))
                ON CONFLICT(location) DO UPDATE SET
                name=excluded.name, title=excluded.title, season=excluded.season,
                episode=excluded.episode,series_key=excluded.series_key,
                hidden=CASE WHEN excluded.series_key IS NULL THEN videos.hidden ELSE excluded.hidden END
                RETURNING id",
            )?;
            for src in sources {
                let (title, season, episode) = parse_name(&src.name);
                let series_key = episode.map(|_| {
                    let key = title.to_lowercase();
                    if src.location.starts_with("opstream:") {
                        format!("stream:{key}")
                    } else {
                        key
                    }
                });
                let id = upsert.query_row(
                    params![src.location, src.name, title, season, episode, series_key],
                    |row| row.get(0),
                )?;
                if let Some(value) = series_key.as_ref().and_then(|key| corrections.get(key)) {
                    title_matches::inherit(tx, id, &src.name, value)?;
                }
                ids.push(id);
            }
        }
        Ok(ids)
    }

    pub fn items(&self) -> Result<Vec<Item>> {
        let mut query = self.0.prepare("SELECT id, location, name, title, season, episode,
                position, duration, played, finished,
                (hidden OR EXISTS(SELECT 1 FROM episode_dismissals WHERE video=videos.id)), m.imdb_id, sz.bytes
                FROM videos LEFT JOIN stream_sizes sz ON sz.video=videos.id
                LEFT JOIN title_matches m ON m.video=videos.id ORDER BY played DESC, id DESC")?;
        query
            .query_map([], |row| {
                let name: String = row.get(2)?;
                let id = row.get(0)?;
                let metadata_id = row
                    .get::<_, Option<String>>(11)?
                    .filter(|value| facts::valid_id(value) && title_matches::eligible(id, &name));
                Ok(Item {
                    stream_bytes: row
                        .get::<_, Option<i64>>(12)?
                        .and_then(|bytes| u64::try_from(bytes).ok()),
                    audio_only: is_audio(Path::new(&name)),
                    id,
                    metadata_id,
                    location: row.get(1)?,
                    name,
                    title: row.get(3)?,
                    season: row.get(4)?,
                    episode: row.get(5)?,
                    position: row.get(6)?,
                    duration: row.get(7)?,
                    played: row.get(8)?,
                    finished: row.get(9)?,
                    hidden: row.get(10)?,
                })
            })?
            .collect()
    }

    pub fn attach(&mut self, id: i64, subtitles: &[Subtitle]) -> Result<()> {
        let tx = self.0.transaction()?;
        for sub in subtitles {
            tx.execute(
                "INSERT INTO subtitles(video, location, name) VALUES (?1, ?2, ?3)
                ON CONFLICT(video,location) DO UPDATE SET name=excluded.name",
                params![id, sub.location, sub.name],
            )?;
        }
        tx.commit()
    }

    pub fn subtitles(&self, id: i64) -> Result<Vec<Subtitle>> {
        self.0
            .prepare("SELECT location, name FROM subtitles WHERE video=?1 ORDER BY rowid")?
            .query_map([id], |row| {
                Ok(Subtitle {
                    location: row.get(0)?,
                    name: row.get(1)?,
                })
            })?
            .collect()
    }

    /// Pin an episode and time, never a copy of a frame. A later playback
    /// session can change the "current" episode without changing the artwork.
    pub fn set_scene(&self, id: i64, position: Option<i64>) -> Result<()> {
        let title: String = self.0.query_row(
            "SELECT title FROM videos WHERE id=?1 AND episode IS NOT NULL",
            [id],
            |row| row.get(0),
        )?;
        // Use the same Unicode case folding as group(), including non-ASCII titles.
        let series = title.to_lowercase();
        if let Some(ms) = position {
            if !(0..=604_800_000).contains(&ms) {
                return Err(rusqlite::Error::InvalidQuery);
            }
            self.0.execute(
                "INSERT INTO series_art(series,video,position) VALUES(?1,?2,?3)
                 ON CONFLICT(series) DO UPDATE SET video=excluded.video,position=excluded.position",
                params![series, id, ms],
            )?;
        } else {
            self.0
                .execute("DELETE FROM series_art WHERE series=?1", [series])?;
        }
        Ok(())
    }

    pub fn scenes(&self) -> Result<std::collections::BTreeMap<i64, i64>> {
        self.0
            .prepare("SELECT video,position FROM series_art")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    }

    /// Store markers in milliseconds independently of the resume position.
    pub fn set_bookmark(&self, id: i64, position: i64, keep: bool) -> Result<()> {
        if !(0..=604_800_000).contains(&position) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if keep {
            self.0.execute(
                "INSERT OR IGNORE INTO bookmarks(video,position)
                SELECT ?1,?2 WHERE (SELECT count(*) FROM bookmarks WHERE video=?1)<256",
                params![id, position],
            )?;
        } else {
            self.0.execute(
                "DELETE FROM bookmarks WHERE video=?1 AND position=?2",
                params![id, position],
            )?;
        }
        Ok(())
    }

    pub fn bookmarks(&self, id: i64) -> Result<Vec<i64>> {
        let mut stmt = self
            .0
            .prepare("SELECT position FROM bookmarks WHERE video=?1 ORDER BY position")?;
        stmt.query_map([id], |row| row.get(0))?.collect()
    }
    /// Keep the resume point and the library entry. Replaying only this
    /// episode restores it, even if several episodes have been dismissed.
    pub fn hide_episode(&self, id: i64) -> Result<()> {
        self.0.execute("INSERT OR IGNORE INTO episode_dismissals(video)
            SELECT id FROM videos WHERE id=?1 AND episode IS NOT NULL AND (position>0 OR finished=1)", [id])?;
        Ok(())
    }

    /// Hiding a title from Continue Watching never deletes its resume time.
    pub fn hide_watching(&self, id: i64, hidden: bool) -> Result<()> {
        if !hidden {
            self.0
                .execute("DELETE FROM episode_dismissals WHERE video=?1", [id])?;
        }
        self.0.execute("UPDATE videos SET hidden=?1 WHERE id=?2 OR series_key=(SELECT series_key FROM videos WHERE id=?2)",params![hidden,id])?;
        Ok(())
    }

    /// Remove only catalog rows still matching the native host's snapshot.
    /// Foreign keys clean up references in playlists, progress and track choices.
    /// This operation never opens, changes or removes any media files.
    pub fn remove_missing(&mut self, entries: &[MissingEntry]) -> Result<Vec<i64>> {
        if entries.iter().any(|entry| {
            entry.id <= 0
                || entry.id == party::GUEST_ID
                || entry.location.is_empty()
                || entry.location.contains('\0')
        }) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if entries.is_empty() {
            return Ok(Vec::new());
        }
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut removed = Vec::new();
        {
            let mut delete = tx.prepare("DELETE FROM videos WHERE id=?1 AND location=?2")?;
            for entry in entries {
                if delete.execute(params![entry.id, entry.location])? == 1 {
                    removed.push(entry.id);
                }
            }
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn forget(&self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM videos WHERE id=?1", [id])?;
        Ok(())
    }

    /// Remove every catalog entry while leaving all referenced media files on
    /// the device. Foreign keys clear progress, tracks, subtitles, playlists,
    /// stream entries and series artwork owned by those catalog rows.
    pub fn clear_library(&mut self) -> Result<()> {
        self.clear_library_with_preferences(None)
    }

    /// Hosts that store their launch-scan setting here can turn it off atomically.
    pub fn clear_library_with_preferences(&mut self, prefs: Option<(&str, &str)>) -> Result<()> {
        let tx = self
            .0
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        tx.execute("DELETE FROM videos", [])?;
        // These rows are not foreign-key children of a video.
        tx.execute("DELETE FROM shelf_images", [])?;
        tx.execute("DELETE FROM stream_sources", [])?;
        if let Some((host, value)) = prefs {
            Self::write_preferences(&tx, host, value)?;
        }
        tx.commit()
    }

    pub fn progress(&self, id: i64, position: i64, duration: i64, ended: bool) -> Result<()> {
        // A backend can momentarily report zero during loading or shutdown.
        if !ended && (position < 0 || duration <= 0) {
            return Ok(());
        }
        let resume = if ended { 0 } else { position.min(duration) };
        self.0.execute(
            "UPDATE videos SET position=?1,
            duration=CASE WHEN ?2>0 THEN ?2 ELSE duration END, finished=?3,
            played=CAST(unixepoch('subsec')*1000 AS INTEGER) WHERE id=?4",
            params![resume, duration, ended, id],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_keeps_live_and_changed_entries_and_prunes_only_missing_references() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let items = ["North.S01E01.mkv", "North.S01E02.mkv", "Film.mp4"].map(|name| Source {
            name: name.into(),
            location: name.into(),
        });
        let ids = db.import(&items).unwrap();
        db.progress(ids[0], 45_000, 99_000, false).unwrap();
        db.set_bookmark(ids[1], 12_500, true).unwrap();
        db.edit_playlist(playlists::Edit::Save {
            id: None,
            title: "Queue".into(),
            looping: false,
            ids: ids.clone(),
        })
        .unwrap();
        let entry = |i: usize, j: usize| MissingEntry {
            id: ids[i],
            location: items[j].location.clone(),
        };
        let invalid = MissingEntry {
            id: party::GUEST_ID,
            location: "guest".into(),
        };
        assert!(db.remove_missing(&[entry(1, 1), invalid]).is_err());
        assert_eq!(db.items().unwrap().len(), 3);
        assert_eq!(
            db.remove_missing(&[entry(0, 1), entry(1, 1), entry(1, 1), entry(2, 2)])
                .unwrap(),
            [ids[1], ids[2]]
        );
        let remaining = db.items().unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, ids[0]);
        assert_eq!(remaining[0].position, 45_000);
        assert_eq!(
            db.playlists()
                .unwrap()
                .iter()
                .find(|p| p.title == "Queue")
                .unwrap()
                .ids,
            [ids[0]]
        );
        assert!(db.bookmarks(ids[1]).unwrap().is_empty());
        let replacement = db.import(&items[1..2]).unwrap()[0];
        assert_ne!(replacement, ids[1]);
        assert!(db.remove_missing(&[entry(1, 1)]).unwrap().is_empty());
        assert_eq!(db.items().unwrap().len(), 2);
    }

    #[test]
    fn scenes_belong_only_to_their_show_and_survive_restarts() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("local.db");
        let mut db = Catalog::open(&file).unwrap();
        let files = [
            "North.S01E01.mp4",
            "NORTH.S02E03.mp4",
            "South.S01E01.mp4",
            "North.mp4",
        ]
        .map(|s| Source {
            location: s.into(),
            name: s.into(),
        });
        let ids = db.import(&files).unwrap();
        db.set_scene(ids[0], Some(0)).unwrap();
        db.set_scene(ids[2], Some(70_500)).unwrap();
        assert!(db.set_scene(ids[3], Some(9000)).is_err());
        assert!(db.set_scene(ids[0], Some(-1)).is_err());
        assert!(db.set_scene(ids[0], Some(604_800_001)).is_err());
        db.set_scene(ids[1], Some(9300)).unwrap();
        db.progress(ids[0], 44_500, 300_000, false).unwrap();
        drop(db);
        let db = Catalog::open(&file).unwrap();
        assert_eq!(
            db.scenes().unwrap(),
            [(ids[1], 9300), (ids[2], 70_500)].into()
        );
        db.set_scene(ids[0], None).unwrap();
        assert_eq!(db.scenes().unwrap(), [(ids[2], 70_500)].into());
        db.forget(ids[2]).unwrap();
        assert!(db.scenes().unwrap().is_empty());
    }

    #[test]
    fn bookmarks_survive_playback_and_are_removed_with_the_import() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let first = db
            .import(&[Source {
                name: "South.mp4".into(),
                location: "south".into(),
            }])
            .unwrap()[0];
        for at in [12_500, 3000, 3000] {
            db.set_bookmark(first, at, true).unwrap();
        }
        db.progress(first, 25_000, 90_000, false).unwrap();
        assert_eq!(db.bookmarks(first).unwrap(), [3000, 12500]);
        db.set_bookmark(first, 3000, false).unwrap();
        assert_eq!(db.bookmarks(first).unwrap(), [12500]);
        assert!(db.set_bookmark(first, -1, true).is_err());
        db.forget(first).unwrap();
        assert!(db.bookmarks(first).unwrap().is_empty());
    }

    #[test]
    fn dismiss_one_episode_preserves_other_entries_and_resume_points() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let files = ["World.S01E01.mkv", "World.S02E02.mkv", "World.mp4"].map(|name| Source {
            location: name.into(),
            name: name.into(),
        });
        let ids = db.import(&files).unwrap();
        for (i, id) in ids.iter().enumerate() {
            db.progress(*id, 1234, 25000, i == 1).unwrap()
        }
        let hidden = |db: &Catalog, id: i64| {
            db.items()
                .unwrap()
                .into_iter()
                .find(|v| v.id == id)
                .unwrap()
                .hidden
        };
        db.hide_episode(ids[0]).unwrap();
        db.hide_episode(ids[2]).unwrap();
        assert!(hidden(&db, ids[0]));
        assert!(!hidden(&db, ids[1]) && !hidden(&db, ids[2]));
        db.hide_episode(ids[1]).unwrap();
        db.import(&files).unwrap();
        let items = db.items().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(
            items.iter().find(|v| v.id == ids[0]).unwrap().position,
            1234
        );
        assert!(hidden(&db, ids[0]) && hidden(&db, ids[1]));
        db.progress(ids[1], 2000, 25000, false).unwrap();
        assert!(hidden(&db, ids[0]) && !hidden(&db, ids[1]));
    }

    #[test]
    fn continue_watching_follows_shows_without_merging_films() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("groups.db");
        let mut db = Catalog::open(&file).unwrap();
        let source = |s: &str| Source {
            location: s.into(),
            name: s.into(),
        };
        let ids = db
            .import(&["Étoile.S01E01.mkv", "ÉTOILE.S02E02.mkv", "Étoile.mp4"].map(source))
            .unwrap();
        // Existing catalogs can retain obsolete columns. Never expose or erase them.
        db.0.execute_batch("ALTER TABLE videos ADD COLUMN saved INTEGER NOT NULL DEFAULT 0; UPDATE videos SET saved=1 WHERE id=1; PRAGMA user_version=1;")
            .unwrap();
        drop(db);
        let mut db = Catalog::open(&file).unwrap();
        let later = db.import(&[source("étoile.S03E01.mkv")]).unwrap()[0];
        db.progress(ids[1], 4543, 60000, false).unwrap();
        let items = db.items().unwrap();
        assert_eq!(items[0].id, ids[1]);
        assert_eq!(
            db.0.query_row("SELECT sum(saved) FROM videos", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        db.hide_watching(ids[0], true).unwrap();
        let items = db.items().unwrap();
        assert!(items.iter().all(|v| !v.watching()));
        assert_eq!(items[0].position, 4543);
        assert!(items.iter().all(|v| v.hidden == v.episode.is_some()));
        db.progress(later, 6700, 60000, false).unwrap();
        let items = db.items().unwrap();
        assert!(items.iter().all(|v| !v.hidden));
        assert!(items[0].watching());
        assert_eq!(db.import(&[source("Étoile.mp4")]).unwrap(), [ids[2]]);
        assert_eq!(
            db.0.query_row("SELECT sum(saved) FROM videos", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn shelves_keep_group_progress_and_add_order_separate() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let sources = [
            "Coast.S01E01.mkv",
            "Sea.mov",
            "Coast.S01E02.mp4",
            "North.mp4",
        ]
        .map(|name| Source {
            name: name.into(),
            location: name.into(),
        });
        let ids = db.import(&sources).unwrap();
        db.progress(ids[1], 100, 600, false).unwrap();
        let items = db.items().unwrap();
        let rows = group(&items);
        let shelves = shelves(&items, &rows);
        let names = |s: usize| {
            shelves[s]
                .rows
                .iter()
                .map(|&index| items[rows[index].current].title.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["Sea"]);
        assert_eq!(names(1), ["North", "Coast", "Sea"]);
        assert_eq!(names(2), ["Coast"]);
        assert_eq!(names(3), ["Sea", "North"]);
    }

    #[test]
    fn audio_files_do_not_enter_video_scans_or_movie_groups() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let song = "அலை_S01E01.FLAC";
        assert!(!is_video(Path::new(song)));
        assert!(is_audio(Path::new(song)));
        db.import(&[song, "Lake.mkv", "Lake.S01E01.mp4"].map(|s| Source {
            location: s.into(),
            name: s.into(),
        }))
        .unwrap();
        let items = db.items().unwrap();
        assert_eq!(items[2].title, "அலை S01E01");
        assert_eq!(items[2].episode, None);
        let rows = group(&items);
        let all = shelves(&items, &rows);
        for (key, expected) in [("Movies", 1), ("Shows", 0), ("Audio", 2)] {
            assert_eq!(
                all.iter().find(|s| s.title == key).unwrap().rows,
                vec![expected]
            );
        }
    }

    #[test]
    fn stream_shelf_survives_reopen_and_only_contains_played_sources() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("catalog.db");
        let mut db = Catalog::open(&path).unwrap();
        let videos = [
            ("opstream:series1", "Moon.S01E01.mkv"),
            ("opstream:series2", "Moon.S01E02.mkv"),
            ("opstream:movie", "North.mkv"),
            ("opstream:unplayed", "Unopened.mp4"),
            ("local", "Moon.S01E01.mkv"),
        ]
        .map(|(location, name)| Source {
            location: location.into(),
            name: name.into(),
        });
        let ids = db.import(&videos).unwrap();
        let items = db.items().unwrap();
        assert!(
            !shelves(&items, &group(&items))
                .iter()
                .any(|s| s.title == "Stream")
        );
        db.progress(ids[0], 60000, 60000, true).unwrap();
        db.progress(ids[2], 25000, 60000, false).unwrap();
        db.progress(ids[4], 18000, 60000, false).unwrap();
        drop(db);
        let db = Catalog::open(&path).unwrap();
        let items = db.items().unwrap();
        let groups = group(&items);
        let all = shelves(&items, &groups);
        let stream = all.iter().find(|s| s.title == "Stream").unwrap();
        let current: Vec<_> = stream
            .rows
            .iter()
            .map(|&n| &items[groups[n].current])
            .collect();
        assert_eq!(current.len(), 2);
        assert!(current.iter().any(|v| v.id == ids[1]));
        assert!(
            current
                .iter()
                .any(|v| v.id == ids[2] && v.position == 25000)
        );
        assert!(current.iter().all(|v| v.is_stream()));
    }

    #[test]
    fn episode_and_movie_names() {
        assert_eq!(
            parse_name("கடல்.S01E08.2160p.mkv"),
            ("கடல்".into(), Some(1), Some(8))
        );
        assert_eq!(
            parse_name("The_Show-s2e105.mp4"),
            ("The Show".into(), Some(2), Some(105))
        );
        assert_eq!(
            parse_name("Last.Tide.2026.4K.HDR.mp4"),
            ("Last Tide 2026".into(), None, None)
        );
        assert_eq!(parse_name("S01E09.mp4").1, None);
        assert_eq!(parse_name("A.S02E12ending.mov").2, None);
        assert!(is_video(Path::new("A.MKV")));
        assert!(!is_video(Path::new("A.srt")));
    }

    #[test]
    fn clean_release_names_without_losing_years_or_episode_numbers() {
        assert_eq!(parse_name("@MovieBox Studios X2 X Men United 2003 1080p.mkv").0, "X2 X Men United 2003");
        let name = "www.1release.ceo_-_Haiku_2026_Tamil_TRUE_WEB-DL_-_1080p_-_AVC_-_DD5.1_-_640Kbps__AAC_-_2.7GB_-_ESub";
        for file in [name.to_owned(), format!("{name}.mkv")] {
            assert_eq!(parse_name(&file), ("Haiku 2026".into(), None, None));
        }
        for (raw, expected) in [
            (
                "[www.release-site.example] - Haiku (2026) [Tamil + Telugu] 2160p.mp4",
                "Haiku 2026",
            ),
            ("[sample.example] கடல்.2023.Tamil.HDR10+.mkv", "கடல் 2023"),
            ("海.2024.10bit.AV1.mkv", "海 2024"),
            ("1917.2019.1080p.mkv", "1917 2019"),
            (
                "2001.A.Space.Odyssey.1968.4K.mkv",
                "2001 A Space Odyssey 1968",
            ),
            ("Blade.Runner.2049.2017.1080p.mkv", "Blade Runner 2049 2017"),
            ("Detour.2024.AMZN.WEB-DL.1080p.mkv", "Detour 2024"),
            ("கடல் (2024) UNCut Tamil 1080p.mkv", "கடல் 2024"),
            ("Detour-2024-REPACK-NF-WEBRip.mp4", "Detour 2024"),
            ("Johnny English.mp4", "Johnny English"),
            ("Coast 2026 Tamil HQ.mkv", "Coast 2026"),
            ("Coast_2026_Tamil_HQ_-_1080p_WEB-DL.mkv", "Coast 2026"),
            ("Coast (2026) [HQ].mkv", "Coast 2026"),
            ("Coast.2026.hq.Hindi.Dub.mp4", "Coast 2026"),
            ("Coast.HQ.720p.mp4", "Coast"),
            ("Headquarters HQ 2025.mkv", "Headquarters HQ 2025"),
            ("HQ Stories 2025.mp4", "HQ Stories 2025"),
            ("Police HQ.mkv", "Police HQ"),
            ("Concert 2026 Tamil HQ.flac", "Concert 2026 Tamil HQ"),
            ("Johnny English 1080p BluRay.mkv", "Johnny English"),
            ("Haiku_Tamil_TRUE_WEB-DL.mp4", "Haiku"),
            ("Haiku 2026 Tamil 1080p.mkv", "Haiku 2026"),
            ("North-West.2026.Tamil.True.mp4", "North-West 2026"),
        ] {
            assert_eq!(parse_name(raw).0, expected, "{raw}");
        }
        assert_eq!(
            parse_name("www.site.example_-_Sea_S02E03_Tamil.720p.mkv"),
            ("Sea".to_owned(), Some(2), Some(3))
        );
    }

    #[test]
    fn hq_upgrade_preserves_files_history_art_and_imdb_corrections() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("library.sqlite");
        let mut db = Catalog::open(&file).unwrap();
        let ids = db
            .import(&[
                Source {
                    location: "movie".into(),
                    name: "Coast 2026 Tamil HQ.mkv".into(),
                },
                Source {
                    location: "episode".into(),
                    name: "Isle.2024.HQ.S02E01.mkv".into(),
                },
            ])
            .unwrap();
        db.0.execute_batch("UPDATE videos SET title='Coast 2026 Tamil HQ' WHERE location='movie';
            UPDATE videos SET title='Isle 2024 HQ',series_key='isle 2024 hq' WHERE location='episode';
            PRAGMA user_version=2;").unwrap();
        db.progress(ids[0], 43000, 260000, false).unwrap();
        db.set_scene(ids[1], Some(15_000)).unwrap();
        db.set_metadata_id(ids[0], Some("tt1234567")).unwrap();
        db.set_metadata_id(ids[1], Some("tt7654321")).unwrap();
        drop(db);
        for _ in 0..2 {
            let db = Catalog::open(&file).unwrap();
            let items = db.items().unwrap();
            let movie = items.iter().find(|m| m.id == ids[0]).unwrap();
            assert_eq!(movie.title, "Coast 2026");
            assert_eq!(movie.name, "Coast 2026 Tamil HQ.mkv");
            assert_eq!(movie.position, 43000);
            assert_eq!(movie.metadata_id.as_deref(), Some("tt1234567"));
            let show = items.iter().find(|m| m.id == ids[1]).unwrap();
            assert_eq!(show.label(), "Isle 2024 · S02 E01");
            assert_eq!(show.metadata_id.as_deref(), Some("tt7654321"));
            assert_eq!(db.scenes().unwrap().get(&ids[1]), Some(&15_000));
        }
    }

    #[test]
    fn upgraded_catalog_keeps_resume_selections_and_scene() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("library.sqlite");
        let mut db = Catalog::open(&file).unwrap();
        let ids = db
            .import(&[Source {
                location: "content://media/4".into(),
                name: "www.source.example_-_Sea.S01E02.mkv".into(),
            }])
            .unwrap();
        let id = ids[0];
        db.0.execute_batch("UPDATE videos SET title='Old title'; PRAGMA user_version=0;")
            .unwrap();
        db.progress(id, 43000, 260000, false).unwrap();
        db.set_choices(
            id,
            &tracks::Choices {
                audio: 2,
                subtitles: -1,
                external: None,
            },
        )
        .unwrap();
        db.set_scene(id, Some(91_000)).unwrap();
        drop(db);
        let db = Catalog::open(&file).unwrap();
        let item = db.items().unwrap().pop().unwrap();
        assert_eq!(item.label(), "Sea · S01 E02");
        assert_eq!(item.position, 43000);
        assert_eq!(db.choices(id).unwrap().audio, 2);
        assert_eq!(db.choices(id).unwrap().subtitles, -1);
        assert_eq!(db.scenes().unwrap().get(&id), Some(&91000));
        db.set_scene(id, None).unwrap();
        assert!(db.scenes().unwrap().is_empty());
    }

    #[test]
    fn shows_are_sorted_by_season_and_select_the_next_unfinished_episode() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let files: Vec<_> = ["Coast.S01E02", "Coast.S02E01", "Coast.S01E01", "Coast.4K"]
            .into_iter()
            .map(|s| Source {
                location: s.into(),
                name: format!("{s}.mkv"),
            })
            .collect();
        let ids = db.import(&files).unwrap();
        db.progress(ids[2], 12000, 12000, true).unwrap();
        let items = db.items().unwrap();
        let rows = group(&items);
        assert_eq!(rows.len(), 2);
        let show = &rows[0];
        assert_eq!(
            show.entries
                .iter()
                .map(|&i| items[i].id)
                .collect::<Vec<_>>(),
            [ids[2], ids[0], ids[1]]
        );
        assert_eq!(items[show.current].id, ids[0]);
    }

    #[test]
    fn multilingual_subtitles_belong_to_one_video_and_are_deduplicated() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let id = db
            .import(&[Source {
                location: "A".into(),
                name: "A.mp4".into(),
            }])
            .unwrap()[0];
        let captions = [
            "A.தமிழ்.srt",
            "A.si.vtt",
            "A.Hindi.ass",
            "A.English.srt",
            "A.fas.srt",
        ]
        .map(|s| Subtitle {
            name: s.into(),
            location: format!("content://{s}"),
        });
        db.attach(id, &captions).unwrap();
        db.attach(id, &captions).unwrap();
        let tracks = db.subtitles(id).unwrap();
        assert_eq!(
            tracks.iter().map(Subtitle::language).collect::<Vec<_>>(),
            [Some("ta"), Some("si"), Some("hi"), Some("en"), None]
        );
        db.forget(id).unwrap();
        assert!(db.subtitles(id).unwrap().is_empty());
    }

    #[test]
    fn clear_library_removes_catalog_rows_but_keeps_media_paths_outside_db() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.sqlite");
        let media = dir.path().join("One.mkv");
        let caption = dir.path().join("One.srt");
        std::fs::write(&media, b"test media").unwrap();
        std::fs::write(&caption, b"test subtitles").unwrap();
        let mut catalog = Catalog::open(&path).unwrap();
        catalog.put_preferences("test", "keep this").unwrap();
        let ids = catalog
            .import(&[
                Source {
                    location: media.to_string_lossy().into_owned(),
                    name: "One.mkv".into(),
                },
                Source {
                    location: dir.path().join("Two.mkv").to_string_lossy().into_owned(),
                    name: "Two.mkv".into(),
                },
            ])
            .unwrap();
        catalog.progress(ids[0], 4_000, 20_000, false).unwrap();
        catalog
            .attach(
                ids[0],
                &[Subtitle {
                    name: "One.srt".into(),
                    location: caption.to_string_lossy().into_owned(),
                }],
            )
            .unwrap();
        catalog
            .edit_playlist(playlists::Edit::Save {
                id: None,
                title: "Queue".into(),
                looping: false,
                ids: vec![ids[0]],
            })
            .unwrap();
        catalog
            .clear_library_with_preferences(Some(("windows", r#"{"Scan":0}"#)))
            .unwrap();
        assert!(catalog.items().unwrap().is_empty());
        assert!(catalog.subtitles(ids[0]).unwrap().is_empty());
        assert!(
            catalog
                .playlists()
                .unwrap()
                .iter()
                .all(|list| list.ids.is_empty())
        );
        catalog.clear_library().unwrap();
        drop(catalog);
        let catalog = Catalog::open(&path).unwrap();
        assert!(catalog.items().unwrap().is_empty());
        assert_eq!(catalog.preferences("test").unwrap(), "keep this");
        assert_eq!(catalog.preferences("windows").unwrap(), r#"{"Scan":0}"#);
        assert_eq!(std::fs::read(media).unwrap(), b"test media");
        assert_eq!(std::fs::read(caption).unwrap(), b"test subtitles");
    }

    #[test]
    fn progress_survives_reimport_and_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        let mut catalog = Catalog::open(&path).unwrap();
        let files = [Source {
            location: "content://myvideos/7".into(),
            name: "Story.S01E01.mkv".into(),
        }];
        let id = catalog.import(&files).unwrap()[0];
        catalog.progress(id, 13001, 40000, false).unwrap();
        catalog.progress(id, 0, 0, false).unwrap();
        assert_eq!(catalog.import(&files).unwrap(), [id]);
        drop(catalog);
        let catalog = Catalog::open(&path).unwrap();
        let items = catalog.items().unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].played > 0);
        assert_eq!(items[0].position, 13001);
        catalog.progress(id, 40000, 40000, true).unwrap();
        let item = &catalog.items().unwrap()[0];
        assert!(item.finished);
        assert_eq!(item.position, 0);
        catalog.forget(id).unwrap();
        assert!(catalog.items().unwrap().is_empty());
    }
}
