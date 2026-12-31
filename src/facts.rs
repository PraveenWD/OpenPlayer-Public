//! Metadata-only catalogue queries. Callers opt in and own the HTTPS transport.
//! Queries use a cleaned title, a matched identifier, or a public artwork name.
pub mod portraits;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::LazyLock;

const ROOT: &str = "https://v3-cinemeta.strem.io";
pub const LIMIT: usize = 1_572_864;

#[derive(Deserialize, Clone, PartialEq, Eq)]
pub struct Lookup {
    pub title: String,
    pub series: bool,
}
#[derive(Serialize, Debug, Clone, Default)]
pub struct Details {
    pub id: String,
    pub description: String,
    pub cast: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub portraits: Vec<portraits::Portrait>,
    pub rating: String,
    pub genres: String,
    pub year: String,
    #[serde(rename = "releaseDate", skip_serializing_if = "String::is_empty")]
    pub release_date: String,
    pub creators: String,
    pub directors: String,
    pub writers: String,
    pub countries: String,
    pub tags: String,
    pub maturity: String,
    pub advisory: String,
    pub runtime: String,
    pub episodes: Vec<Episode>,
}

impl Details {
    /// Keep the primary response authoritative. A catalogue preview can
    /// supply a missing field, but never override a different film or year.
    pub fn fill_missing(&mut self, other: &Details) {
        if !valid_id(&self.id)
            || self.id != other.id
            || (!self.year.is_empty() && !other.year.is_empty() && self.year != other.year)
        {
            return;
        }
        for (current, source) in [
            (&mut self.description, &other.description),
            (&mut self.cast, &other.cast),
            (&mut self.rating, &other.rating),
            (&mut self.genres, &other.genres),
            (&mut self.year, &other.year),
            (&mut self.release_date, &other.release_date),
            (&mut self.creators, &other.creators),
            (&mut self.directors, &other.directors),
            (&mut self.writers, &other.writers),
            (&mut self.countries, &other.countries),
            (&mut self.tags, &other.tags),
            (&mut self.maturity, &other.maturity),
            (&mut self.advisory, &other.advisory),
            (&mut self.runtime, &other.runtime),
        ] {
            if current.is_empty() && displayable(source) {
                current.clone_from(source);
            }
        }
        // Portrait indices are meaningful only for this exact cast order.
        if self.portraits.is_empty() && !self.cast.is_empty() && self.cast == other.cast {
            self.portraits.clone_from(&other.portraits);
        }
        if self.episodes.is_empty() {
            self.episodes.clone_from(&other.episodes);
        }
    }
}
#[derive(Serialize, Debug, Clone)]
pub struct Episode {
    pub season: u32,
    pub number: u32,
    pub title: String,
    pub summary: String,
    pub date: String,
}
fn episode(v: &Value) -> Option<Episode> {
    let number = |x: &Value| {
        x.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .or_else(|| x.as_str()?.parse().ok())
    };
    let text = |a: &str, b: &str, count| {
        clean(
            v[a].as_str().or_else(|| v[b].as_str()).unwrap_or_default(),
            count,
        )
    };
    let date = text("released", "firstAired", 10);
    Some(Episode {
        season: number(&v["season"])?,
        number: number(&v["episode"]).or_else(|| number(&v["number"]))?,
        title: text("name", "title", 115),
        summary: text("overview", "description", 380),
        date: if date.len() == 10
            && date.chars().enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    c == '-'
                } else {
                    c.is_ascii_digit()
                }
            }) {
            date
        } else {
            String::new()
        },
    })
}
fn clean(value: &str, max: usize) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect()
}
fn displayable(value: &str) -> bool {
    !value.is_empty()
        && !value.contains("://")
        && !["n/a", "null", "unknown", "none", "tba"]
            .iter()
            .any(|s| value.eq_ignore_ascii_case(s))
}
// Keep only display text. Some providers send strings, others an array
// or a list of categorized links. Never pass their URLs to the interface.
fn labels(meta: &Value, fields: &[&str], categories: &[&str], limit: usize) -> String {
    let mut result = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut add = |raw: &str| {
        if result.len() >= limit {
            return;
        }
        let value = clean(raw, 76);
        if displayable(&value) && seen.insert(value.to_lowercase()) {
            result.push(value);
        }
    };
    for item in fields
        .iter()
        .map(|key| &meta[*key])
        .chain(fields.iter().map(|key| &meta["credits"][*key]))
    {
        if let Some(s) = item.as_str() {
            for v in s.split(',').take(limit) {
                add(v);
            }
        }
        for v in item.as_array().into_iter().flatten().take(64) {
            if let Some(s) = v.as_str().or_else(|| v["name"].as_str()) {
                add(s);
            }
        }
    }
    for v in meta["links"].as_array().into_iter().flatten().take(160) {
        if let (Some(cat), Some(name)) = (v["category"].as_str(), v["name"].as_str())
            && categories.iter().any(|s| s.eq_ignore_ascii_case(cat))
        {
            add(name);
        }
    }
    result.join(", ")
}
fn runtime(meta: &Value) -> String {
    static LENGTH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^\s*(\d{1,4})\s*(?:min(?:ute)?s?|m)?\s*$").unwrap());
    static HOURS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^\s*(\d{1,2})\s*h(?:ours?|rs?)?(?:\s*([0-5]?\d)\s*(?:min(?:ute)?s?|m))?\s*$",
        )
        .unwrap()
    });
    let value = &meta["runtime"];
    let raw = value
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| value.to_string());
    let Some(n) = LENGTH
        .captures(&raw)
        .and_then(|c| c[1].parse::<u32>().ok())
        .or_else(|| {
            let parts = HOURS.captures(&raw)?;
            let hours = parts[1].parse::<u32>().ok()?;
            let minutes = parts
                .get(2)
                .map_or(Some(0), |m| m.as_str().parse::<u32>().ok())?;
            Some(hours * 60 + minutes)
        })
        .filter(|n| (1..=1440).contains(n))
    else {
        return String::new();
    };
    match (n / 60, n % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}
fn maturity(meta: &Value) -> String {
    ["contentRating", "ageRating", "certification", "mpaa"]
        .into_iter()
        .find_map(|k| {
            meta[k].as_str().map(|s| clean(s, 24)).filter(|s| {
                !s.is_empty()
                    && s.len() <= 18
                    && !["n/a", "null", "unknown", "none"]
                        .contains(&s.to_ascii_lowercase().as_str())
                    && s.chars().all(|c| c.is_alphanumeric() || " /+-".contains(c))
            })
        })
        .unwrap_or_default()
}
fn identity(s: &str) -> String {
    let mut value = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        if c.is_ascii_punctuation()
            || c.is_whitespace()
            || matches!(c, '‐'..='―' | '‘'..='‟' | '…' | '·' | '：' | '，' | '！')
        {
            continue;
        }
        // Canonically equivalent Tamil vowels can arrive as one code point
        // or two. Preserve all vowel signs and pulli when comparing names.
        match c {
            '\u{0b94}' => value.push_str("\u{0b92}\u{0bd7}"),
            '\u{0bca}' => value.push_str("\u{0bc6}\u{0bbe}"),
            '\u{0bcb}' => value.push_str("\u{0bc7}\u{0bbe}"),
            '\u{0bcc}' => value.push_str("\u{0bc6}\u{0bd7}"),
            _ => value.push(c),
        }
    }
    value
}
/// Only a canonical IMDb title identifier is accepted as a local correction.
pub fn valid_id(s: &str) -> bool {
    s.strip_prefix("tt")
        .is_some_and(|n| (7..=12).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A metadata match may supply an ID. Never follow an image URL from a file
/// or from a metadata response.
pub fn artwork_path(id: &str, role: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    let size = match role {
        "poster" => "poster/small",
        "logo" => "logo/medium",
        "backdrop" => "background/medium",
        _ => return None,
    };
    Some(format!("/{size}/{id}/img"))
}

/// Some verified titles have a full cover but no small thumbnail. Derive
/// the one allowed alternative locally, without accepting a redirected URL.
pub fn alternate_poster(path: &str) -> Option<String> {
    let id = path.strip_prefix("/poster/small/")?.strip_suffix("/img")?;
    valid_id(id).then(|| format!("/poster/medium/{id}/img"))
}

/// Only finite raster formats. Bound decoded size as well as transfer size.
pub fn artwork_type(data: &[u8]) -> Option<&'static str> {
    let mut offset = 2;
    let be32 = |start| {
        Some(u32::from_be_bytes(
            data.get(start..start + 4)?.try_into().ok()?,
        ))
    };
    let be16 =
        |start| Some(u16::from_be_bytes(data.get(start..start + 2)?.try_into().ok()?) as u32);
    let le16 =
        |start| Some(u16::from_le_bytes(data.get(start..start + 2)?.try_into().ok()?) as u32);
    let (mime, width, height) = if data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        ("image/png", be32(16)?, be32(20)?)
    } else if data.starts_with(b"\xff\xd8\xff") {
        let (w, h) = loop {
            if offset > 524288 || data.get(offset)? != &255 {
                return None;
            }
            while data.get(offset)? == &255 {
                offset += 1;
            }
            let tag = data[offset];
            offset += 1;
            let length = be16(offset)? as usize;
            if length < 2 || offset + length > data.len() {
                return None;
            }
            if (0xc0..=0xc3).contains(&tag) && length >= 8 {
                break (be16(offset + 5)?, be16(offset + 3)?);
            }
            if tag == 0xda || tag == 0xd9 {
                return None;
            }
            offset += length;
        };
        ("image/jpeg", w, h)
    } else if data.starts_with(b"RIFF") && data.get(8..12)? == b"WEBP" {
        let (w, h) = match data.get(12..16)? {
            b"VP8 " if data.get(23..26)? == b"\x9d\x01\x2a" => {
                (le16(26)? & 16383, le16(28)? & 16383)
            }
            b"VP8X" if data.get(20)? & 2 == 0 => (
                1 + le16(24)? + ((data.get(26).copied()? as u32) << 16),
                1 + le16(27)? + ((data.get(29).copied()? as u32) << 16),
            ),
            b"VP8L" if data.get(20)? == &0x2f => {
                let dim = u32::from_le_bytes(data.get(21..25)?.try_into().ok()?);
                (1 + (dim & 16383), 1 + ((dim >> 14) & 16383))
            }
            _ => return None,
        };
        ("image/webp", w, h)
    } else {
        return None;
    };
    ((1..=4096).contains(&width) && (1..=4096).contains(&height) && width * height <= 8_388_608)
        .then_some(mime)
}

/// A header alone can survive an interrupted transfer. Never save it as a
/// successful match, or later visits can keep reading the same broken image.
pub fn complete_artwork_type(bytes: &[u8]) -> Option<&'static str> {
    let mime = artwork_type(bytes)?;
    match mime {
        "image/png" if !bytes.ends_with(b"IEND\xaeB\x60\x82") => None,
        "image/jpeg" if !bytes.ends_with(b"\xff\xd9") => None,
        "image/webp"
            if u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize
                != bytes.len().checked_sub(8)? =>
        {
            None
        }
        _ => Some(mime),
    }
}

fn release_date(v: &Value) -> String {
    ["released", "releaseDate", "firstAired", "releaseInfo"]
        .iter()
        .filter_map(|key| v[*key].as_str()?.trim().get(..10))
        .find(|date| {
            let raw = date.as_bytes();
            raw[4] == b'-'
                && raw[7] == b'-'
                && raw
                    .iter()
                    .enumerate()
                    .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
                && matches!(date[..4].parse::<u16>(), Ok(1800..=2099))
                && matches!(date[5..7].parse::<u8>(), Ok(1..=12))
                && matches!(date[8..].parse::<u8>(), Ok(1..=31))
        })
        .unwrap_or_default()
        .into()
}
fn year(v: &Value) -> String {
    for key in [
        "releaseInfo",
        "year",
        "released",
        "releaseDate",
        "firstAired",
    ] {
        if let Some(n @ 1800..=2099) = v[key].as_u64() {
            return n.to_string();
        }
        if let Some(s) = v[key].as_str().map(str::trim)
            && let Some(first) = s.get(..4)
            && matches!(first.parse::<u16>(), Ok(1800..=2099))
            && !s.as_bytes().get(4).is_some_and(u8::is_ascii_digit)
        {
            return first.into();
        }
    }
    String::new()
}
fn parse(raw: &str) -> Option<Value> {
    if raw.len() > LIMIT {
        return None;
    }
    serde_json::from_str(raw).ok()
}

// Some catalogue rows omit id and retain imdb_id. A disagreement between
// both fields is never a usable match, even if one ID looks valid.
fn movie_id(item: &Value) -> Option<&str> {
    let id = item["id"].as_str();
    let imdb = item["imdb_id"].as_str();
    if id.is_some() && imdb.is_some() && id != imdb {
        return None;
    }
    id.or(imdb).filter(|s| valid_id(s))
}

// The catalogue alternates between "Part I", "Part One" and "Part 1".
// Require a release year and a numbered installment marker. Never shorten
// a title or treat an unrelated number (such as 2049) as a sequel.
fn title_identity(title: &str, dated: bool) -> String {
    if !dated {
        return identity(title);
    }
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(part|chapter|volume|vol)[\s._:‐-―-]+(one|two|three|four|five|six|seven|eight|nine|ten|i|ii|iii|iv|v|vi|vii|viii|ix|x|0?[1-9]|10)\b").unwrap()
    });
    let numbered = PART.replace_all(title, |m: &regex::Captures<'_>| {
        let marker = match m[1].to_ascii_lowercase().as_str() {
            "vol" | "volume" => "volume",
            "part" => "part",
            _ => "chapter",
        };
        let number = match m[2].to_ascii_lowercase().as_str() {
            "one" | "i" => "1",
            "two" | "ii" => "2",
            "three" | "iii" => "3",
            "four" | "iv" => "4",
            "five" | "v" => "5",
            "six" | "vi" => "6",
            "seven" | "vii" => "7",
            "eight" | "viii" => "8",
            "nine" | "ix" => "9",
            "ten" | "x" => "10",
            _ => m[2].trim_start_matches('0'),
        };
        format!("{marker}{number}")
    });
    identity(&numbered)
}

fn title_matches(item: &Value, expected: &str, dated: bool) -> bool {
    let matches = |s: &str| s.len() <= 600 && title_identity(s, dated) == expected;
    [
        "name",
        "title",
        "originalName",
        "originalTitle",
        "original_name",
        "original_title",
    ]
    .iter()
    .any(|key| item[*key].as_str().is_some_and(matches))
        || ["aliases", "aka", "alternativeTitles", "alternative_titles"]
            .iter()
            .any(|key| {
                let values = &item[*key];
                values.as_str().is_some_and(matches)
                    || values
                        .as_array()
                        .into_iter()
                        .flatten()
                        .take(64)
                        .any(|entry| {
                            entry
                                .as_str()
                                .or_else(|| entry["title"].as_str())
                                .or_else(|| entry["name"].as_str())
                                .is_some_and(matches)
                        })
            })
}

struct Matches {
    title: String,
    year: String,
    exact: Vec<String>,
    candidates: Vec<String>,
}

impl Matches {
    fn can_verify_alias(&self) -> bool {
        !self.year.is_empty()
            && self
                .title
                .chars()
                .any(|c| !c.is_ascii() && c.is_alphabetic())
            && self.exact.is_empty()
            && (1..=6).contains(&self.candidates.len())
    }
}

impl Lookup {
    /// Only a complete, validated identifier is a direct match. Never
    /// search inside a filename, a pasted URL or an ordinary display title.
    pub fn direct_id(&self) -> Option<&str> {
        valid_id(&self.title).then_some(self.title.as_str())
    }

    fn kind(&self) -> &'static str {
        if self.series { "series" } else { "movie" }
    }
    fn parts(&self) -> Option<(String, String)> {
        // Remove known release labels only after an explicit year. A film
        // like Johnny English must retain its last word.
        static YEAR: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?ix)(?:\s+|[\[(._‐-―-])((?:19|20)[0-9]{2})[])]?
                (?:[\s._\[\]()+&-]+(?:tamil|telugu|malayalam|kannada|hindi|english|sinhala|
                தமிழ்|తెలుగు|हिन्दी|tam|tel|hin|mal|kan|eng|multi|dual|audio|dubbed|true|
                hq|hd|fhd|uhd|[48]k|(?:480|720|1080|2160)p|web[\s._-]?(?:dl|rip)|
                e?subs?|subtitles?|blu[\s._-]?ray|hdrip|dvdrip|b[rd]rip|remux|hevc|avc|[xh]26[45]))*
                [\s\])]*$",
            )
            .unwrap()
        });
        if self.title.contains(['/', '\\', ':', '@', '?', '#'])
            || self.title.chars().any(char::is_control)
        {
            return None;
        }
        let mut title = self.title.trim();
        let mut release = "";
        if let Some(c) = YEAR.captures(title)
            && c.get(0)?.start() > 0
        {
            release = c.get(1)?.as_str();
            title = title.get(..c.get(0)?.start())?.trim_end_matches(|c: char| {
                c.is_whitespace() || matches!(c, '(' | '[' | '-' | '‐'..='―' | '.' | '_')
            });
        }
        if !title.chars().any(char::is_alphanumeric) || title.chars().count() > 108 {
            return None;
        }
        Some((title.into(), release.into()))
    }
    pub fn search(&self) -> Option<String> {
        if let Some(id) = self.direct_id() {
            return self.metadata(id);
        }
        let (title, _) = self.parts()?;
        let encoded = portraits::encode(&title);
        Some(format!(
            "{ROOT}/catalog/{}/top/search={encoded}.json",
            self.kind()
        ))
    }
    fn matches(&self, raw: &str) -> Option<Matches> {
        let v = parse(raw)?;
        self.match_rows(v["metas"].as_array()?)
    }
    fn match_rows(&self, rows: &[Value]) -> Option<Matches> {
        let (title, expected_year) = self.parts()?;
        let normalized = title_identity(&title, !expected_year.is_empty());
        if rows.len() > 50 {
            return None;
        }
        let mut exact = Vec::new();
        let mut candidates = Vec::new();
        for item in rows {
            if item["type"].as_str() != Some(self.kind())
                || (!expected_year.is_empty() && year(item) != expected_year)
            {
                continue;
            }
            let Some(id) = movie_id(item) else { continue };
            if title_matches(item, &normalized, !expected_year.is_empty())
                && !exact.iter().any(|s| s == id)
            {
                exact.push(id.to_owned());
            }
            if !candidates.iter().any(|s| s == id) {
                candidates.push(id.to_owned());
            }
        }
        Some(Matches {
            title: normalized,
            year: expected_year,
            exact,
            candidates,
        })
    }
    pub fn select(&self, raw: &str) -> Option<String> {
        if let Some(id) = self.direct_id() {
            return self.details(id, raw).map(|details| details.id);
        }
        let mut found = self.matches(raw)?.exact;
        (found.len() == 1).then(|| found.remove(0))
    }

    // A local-script search can return only English display names. Verify
    // aliases for a small batch of same-year IDs. Never submit the user's
    // title here, and never use a secondary provider to break a remake tie.
    fn alias_candidates(&self, results: &str) -> Option<Matches> {
        if self.direct_id().is_some() {
            return None;
        }
        let found = self.matches(results)?;
        found.can_verify_alias().then_some(found)
    }
    pub fn alias_query(&self, results: &str) -> Option<String> {
        let ids = self.alias_candidates(results)?.candidates.join("\" \"");
        let query = format!(
            "SELECT DISTINCT ?id (STR(?label) AS ?alias) WHERE {{ VALUES ?id {{ \"{ids}\" }} ?film wdt:P345 ?id . ?film (rdfs:label|skos:altLabel|wdt:P1476) ?label }} LIMIT 512"
        );
        Some(format!(
            "{}/sparql?format=json&query={}",
            portraits::DATA,
            portraits::encode(&query)
        ))
    }
    pub fn select_alias(&self, results: &str, aliases: &str) -> Option<String> {
        let expected = self.alias_candidates(results)?;
        let data = parse(aliases)?;
        let rows = data["results"]["bindings"].as_array()?;
        if rows.len() >= 512 {
            return None;
        }
        let mut found = None;
        for row in rows {
            let Some(alias) = row["alias"]["value"].as_str() else {
                continue;
            };
            if alias.len() > 600 || title_identity(alias, true) != expected.title {
                continue;
            }
            let id = row["id"]["value"].as_str()?;
            if !expected.candidates.iter().any(|candidate| candidate == id)
                || found.is_some_and(|previous| previous != id)
            {
                return None;
            }
            found = Some(id);
        }
        found.map(str::to_owned)
    }
    pub fn metadata(&self, id: &str) -> Option<String> {
        (valid_id(id) && self.direct_id().is_none_or(|selected| selected == id))
            .then(|| format!("{ROOT}/meta/{}/{id}.json", self.kind()))
    }
    /// Use only with the ID already returned by select or select_alias.
    /// Search rows sometimes carry cast or story information. Even an ID
    /// and year alone allow matched artwork if the details service is down.
    pub fn catalog_details(&self, id: &str, raw: &str) -> Option<Details> {
        if self.direct_id().is_some() {
            // The single ID request already fetched all details, including
            // the episode guide. A second lookup would be redundant.
            return self.details(id, raw);
        }
        let response = parse(raw)?;
        let rows = response["metas"].as_array()?;
        let matched = self.match_rows(rows)?;
        let direct = matched.exact.len() == 1 && matched.exact[0] == id;
        if !(direct || matched.can_verify_alias() && matched.candidates.iter().any(|s| s == id)) {
            return None;
        }
        let mut summary: Option<Details> = None;
        for row in rows {
            if movie_id(row) != Some(id)
                || row["type"].as_str() != Some(self.kind())
                || (!matched.year.is_empty() && year(row) != matched.year)
                || (direct && !title_matches(row, &matched.title, !matched.year.is_empty()))
            {
                continue;
            }
            let details = Self::fields(id, row, false);
            if let Some(previous) = &mut summary {
                previous.fill_missing(&details);
            } else {
                summary = Some(details);
            }
        }
        summary
    }
    pub fn details(&self, id: &str, raw: &str) -> Option<Details> {
        let v = parse(raw)?;
        let m = &v["meta"];
        let (_, expected) = self.parts()?;
        let reported = year(m);
        if self.direct_id().is_some_and(|selected| selected != id)
            || movie_id(m) != Some(id)
            || m["type"].as_str() != Some(self.kind())
            || (!expected.is_empty() && !reported.is_empty() && expected != reported)
        {
            return None;
        }
        Some(Self::fields(id, m, self.series))
    }
    fn fields(id: &str, m: &Value, episodes: bool) -> Details {
        let rating = m["imdbRating"]
            .as_str()
            .and_then(|r| r.parse::<f64>().ok())
            .or_else(|| m["imdbRating"].as_f64())
            .filter(|r| (0.0..=10.0).contains(r))
            .map(|r| format!("{r:.1}"))
            .unwrap_or_default();
        Details {
            id: id.to_owned(),
            description: ["description", "overview", "plot", "summary"]
                .iter()
                .filter_map(|field| m[*field].as_str())
                .map(|value| clean(value, 650))
                .find(|value| displayable(value))
                .unwrap_or_default(),
            rating,
            portraits: Vec::new(),
            cast: labels(
                m,
                &["cast", "actors", "stars", "starring"],
                &["cast", "actor", "actors", "stars", "starring"],
                20,
            ),
            genres: labels(m, &["genres", "genre"], &["genres", "genre"], 10),
            directors: labels(m, &["director", "directors"], &["director", "directors"], 6),
            creators: labels(m, &["creator", "creators"], &["creator", "creators"], 6),
            writers: labels(m, &["writer", "writers"], &["writer", "writers"], 8),
            countries: labels(m, &["country", "countries"], &["country"], 6),
            tags: labels(
                m,
                &["tags", "keywords", "moods"],
                &["tags", "keywords", "mood"],
                12,
            ),
            maturity: maturity(m),
            advisory: labels(m, &["contentAdvisory", "contentWarnings"], &[], 6),
            runtime: runtime(m),
            year: year(m),
            release_date: release_date(m),
            episodes: if episodes {
                m["videos"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(2500)
                    .filter_map(episode)
                    .collect()
            } else {
                vec![]
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn thumbnail_fallback_is_fixed_to_the_same_imdb_title_and_runs_only_once() {
        let alt = alternate_poster("/poster/small/tt1234567/img").unwrap();
        assert_eq!(alt, "/poster/medium/tt1234567/img");
        for path in [
            alt.as_str(),
            "/poster/small/tt1234567/img?file",
            "/poster/small/tt1234567/extra/img",
            "/poster/small/unknown/img",
            "/background/medium/tt1234567/img",
        ] {
            assert_eq!(alternate_poster(path), None);
        }
        let bytes = crate::test_art::jpeg();
        assert_eq!(complete_artwork_type(&bytes), Some("image/jpeg"));
        assert!(complete_artwork_type(&bytes[..bytes.len() - 2]).is_none());
    }

    #[test]
    fn direct_identifiers_require_a_whole_valid_id_and_one_matching_response() {
        let mut q = Lookup {
            title: "tt1234567".into(),
            series: true,
        };
        let raw = json!({"meta":{"type":"series","id":"tt1234567","name":"Original title",
            "cast":["Actor"],"year":2022,"videos":[{"name":"Pilot","season":1,"episode":1}]}})
        .to_string();
        let wrong = raw.replace("tt1234567", "tt7654321");
        assert_eq!(q.direct_id(), Some("tt1234567"));
        assert_eq!(
            q.search().unwrap(),
            format!("{ROOT}/meta/series/tt1234567.json")
        );
        assert_eq!(q.select(&raw).as_deref(), q.direct_id());
        let full = q.catalog_details("tt1234567", &raw).unwrap();
        assert_eq!(full.cast, "Actor");
        assert_eq!(full.episodes.len(), 1);
        assert_eq!(full.episodes[0].title, "Pilot");
        assert!(q.select(&wrong).is_none());
        assert!(q.metadata("tt7654321").is_none());
        assert!(q.details("tt7654321", &wrong).is_none());
        assert!(q.catalog_details("tt7654321", &wrong).is_none());
        assert!(q.catalog_details("tt1234567", &wrong).is_none());
        for malformed in [
            "",
            "null",
            "[]",
            "{}",
            r#"{"meta":{"type":"series"}}"#,
            r#"{"metas":[{"name":"tt1234567","type":"series","id":"tt1234567"}]}"#,
        ] {
            assert!(q.select(malformed).is_none());
            assert!(q.catalog_details("tt1234567", malformed).is_none());
            assert!(q.alias_query(malformed).is_none());
        }
        q.series = false;
        assert_eq!(
            q.search().unwrap(),
            format!("{ROOT}/meta/movie/tt1234567.json")
        );
        assert!(q.select(&raw).is_none());
        assert!(q.catalog_details("tt1234567", &raw).is_none());
        assert_eq!(
            q.select(&raw.replace("series", "movie")).as_deref(),
            q.direct_id()
        );
        q.title = "tt123456789012".into();
        assert_eq!(q.direct_id(), Some("tt123456789012"));
        for invalid in [
            "",
            "TT1234567",
            "tt123456",
            "tt1234567890123",
            "tt１２３４５６７",
            "tt1234567 ",
            " tt1234567",
            "tt1234567\n",
            "tt1234567?",
            "tt1234567.mp4",
            "Movie tt1234567",
            "https://www.imdb.com/title/tt1234567/",
        ] {
            q.title = invalid.into();
            assert!(q.direct_id().is_none());
            assert!(
                q.search()
                    .is_none_or(|url| url.starts_with(&format!("{ROOT}/catalog/")))
            );
        }
    }

    #[test]
    fn search_summary_reuses_only_the_selected_row_and_sanitizes_the_preview() {
        let q = Lookup {
            title: "Wave 2025".into(),
            series: false,
        };
        let mut rows = json!({"metas":[
            {"name":"Wave","id":"tt7654321","type":"movie","year":1999,"cast":["Remake"]},
            {"name":"Wave","id":"tt1234567","type":"series","year":2025,"description":"Wrong kind"},
            {"name":"Other","id":"tt1234567","type":"movie","year":2025,"description":"Wrong name"},
            {"name":"Wave","id":"tt1234567","type":"movie","year":2025,
                "overview":"A story\n about a town.","cast":["Name One", "https://example.org/"],
                "links":[{"category":"Cast","name":"Name Two","url":"https://example.org/"}],
                "poster":"https://example.org/outside.jpg","runtime":"2h 15m"},
            {"name":"Wave","id":"tt1234567","type":"movie","releaseInfo":"2025",
                "description":"Keep the first description.","director":"Name Three"}
        ]});
        let raw = rows.to_string();
        let id = q.select(&raw).unwrap();
        let summary = q.catalog_details(&id, &raw).unwrap();
        assert_eq!(summary.description, "A story about a town.");
        assert_eq!(summary.cast, "Name One, Name Two");
        assert_eq!(summary.directors, "Name Three");
        assert_eq!(summary.runtime, "2h 15m");
        assert!(
            !serde_json::to_string(&summary)
                .unwrap()
                .contains("example.org")
        );
        assert!(q.catalog_details("tt7654321", &raw).is_none());
        assert!(q.catalog_details("tt9999999", &raw).is_none());
        assert!(q.catalog_details("../", &raw).is_none());
        rows["metas"][0]["year"] = json!(2025);
        assert!(q.catalog_details(&id, &rows.to_string()).is_none());
    }

    #[test]
    fn an_id_and_year_alone_still_support_artwork_without_invented_cast() {
        let q = Lookup {
            title: "Vikram 2022".into(),
            series: false,
        };
        let raw = json!({"metas":[{"id":"tt9179430","imdb_id":"tt9179430","type":"movie",
            "name":"Vikram","releaseInfo":"2022","links":[],"behaviorHints":{"defaultVideoId":"other"}}]}).to_string();
        let id = q.select(&raw).unwrap();
        let details = q.catalog_details(&id, &raw).unwrap();
        assert_eq!(details.id, "tt9179430");
        assert_eq!(details.year, "2022");
        assert!(details.cast.is_empty() && details.description.is_empty());
        assert!(details.portraits.is_empty() && details.episodes.is_empty());
        assert_eq!(
            artwork_path(&details.id, "poster").unwrap(),
            "/poster/small/tt9179430/img"
        );
    }

    #[test]
    fn verified_alias_summary_retains_same_year_and_kind() {
        let q = Lookup {
            title: "அலை 2025".into(),
            series: true,
        };
        let raw = json!({"metas":[
            {"id":"tt1234567","name":"Wave","type":"series","year":2025,"cast":["Name One"],
             "videos":[{"season":1,"episode":1,"name":"Not in a preview"}]},
            {"id":"tt9876543","name":"Wave","type":"movie","year":2025,"cast":["Wrong kind"]},
            {"id":"tt1111111","name":"Wave","type":"series","year":2011,"overview":"Wrong year"}
        ]})
        .to_string();
        let aliases = json!({"results":{"bindings":[
            {"id":{"value":"tt1234567"},"alias":{"value":"அலை"}}
        ]}})
        .to_string();
        assert!(q.select(&raw).is_none());
        let confirmed = q.select_alias(&raw, &aliases).unwrap();
        let summary = q.catalog_details(&confirmed, &raw).unwrap();
        assert_eq!(summary.cast, "Name One");
        assert!(summary.episodes.is_empty());
        assert!(q.catalog_details("tt9876543", &raw).is_none());
        assert!(q.catalog_details("tt1111111", &raw).is_none());
    }

    #[test]
    fn full_details_win_and_conflicting_fallbacks_cannot_supply_missing_fields() {
        let q = Lookup {
            title: "Wave 2025".into(),
            series: false,
        };
        let raw = json!({"meta":{"id":"tt1234567","type":"movie","cast":["Name One"],
            "year":2025,"runtime":120,"imdbRating":7.5}})
        .to_string();
        let mut full = q.details("tt1234567", &raw).unwrap();
        let mut fallback = Details {
            id: "tt7654321".into(),
            year: "2025".into(),
            description: "The correct story".into(),
            cast: "Another".into(),
            runtime: "1h 15m".into(),
            rating: "3.4".into(),
            genres: "Drama".into(),
            ..Default::default()
        };
        full.fill_missing(&fallback);
        assert!(full.description.is_empty());
        fallback.id = full.id.clone();
        fallback.year = "1986".into();
        full.fill_missing(&fallback);
        assert!(full.description.is_empty());
        fallback.year = "2025".into();
        full.fill_missing(&fallback);
        assert_eq!(full.cast, "Name One");
        assert_eq!(full.runtime, "2h");
        assert_eq!(full.rating, "7.5");
        assert_eq!(full.description, "The correct story");
        assert_eq!(full.genres, "Drama");
    }

    #[test]
    fn installment_numbers_match_only_with_the_same_marker_title_and_year() {
        for (input, listed, year) in [
            ("Dune Part 2", "Dune: Part Two", 2024),
            ("Ponniyin Selvan Part 1", "Ponniyin Selvan: Part I", 2022),
            ("K G F Chapter II", "K.G.F: Chapter 2", 2022),
            (
                "Mission Impossible Dead Reckoning Part 1",
                "Mission: Impossible - Dead Reckoning Part One",
                2023,
            ),
        ] {
            let mut q = Lookup {
                title: format!("{input} — {year} [Tamil] ESubs"),
                series: false,
            };
            let raw = json!({"metas":[
                {"name":listed,"type":"movie","year":year,"id":"tt1234567"},
                {"name":listed,"type":"movie","year":year-1,"id":"tt7654321"}
            ]})
            .to_string();
            assert_eq!(q.parts().unwrap(), (input.to_owned(), year.to_string()));
            assert_eq!(q.select(&raw).as_deref(), Some("tt1234567"));
            q.title = input.to_owned();
            assert!(q.select(&raw).is_none());
        }
        assert_ne!(
            title_identity("Dune Part I", true),
            title_identity("Dune Part 2", true)
        );
        assert_ne!(
            title_identity("Dune", true),
            title_identity("Dune Part 2", true)
        );
        assert_ne!(
            title_identity("Dune Chapter 2", true),
            title_identity("Dune Part 2", true)
        );
        assert_ne!(
            title_identity("Dune Part Two", false),
            title_identity("Dune Part 2", false)
        );
        assert_ne!(
            title_identity("Dune Two", true),
            title_identity("Dune 2", true)
        );
    }

    #[test]
    fn known_release_suffixes_leave_titles_and_remake_years_intact() {
        let mut q = Lookup {
            title: "Vikram (2022) [Tamil + Telugu] HQ".into(),
            series: false,
        };
        assert_eq!(q.parts(), Some(("Vikram".into(), "2022".into())));
        assert!(q.search().unwrap().ends_with("search=Vikram.json"));
        let results = json!({"metas":[
            {"name":"Vikram","type":"movie","releaseInfo":"2022"},
            {"name":"Vikram","type":"movie","id":"tt0320736","year":1986},
            {"name":"Vikram","type":"movie","id":"tt9179430","releaseInfo":"2022"},
            {"name":"Vikram Vedha","type":"movie","id":"tt13131350","releaseInfo":"2022"},
            {"name":"Vikram","type":"movie","imdb_id":"tt9179430","releaseDate":"2022-06-03"}
        ]});
        assert_eq!(q.select(&results.to_string()).as_deref(), Some("tt9179430"));
        q.title = "Vikram 1986".into();
        assert_eq!(q.select(&results.to_string()).as_deref(), Some("tt0320736"));
        q.title = "Vikram".into();
        assert!(q.select(&results.to_string()).is_none());
        q.title = "Johnny English".into();
        assert_eq!(q.parts(), Some(("Johnny English".into(), String::new())));
        q.title = "1917 2019 Tamil HQ".into();
        assert_eq!(q.parts(), Some(("1917".into(), "2019".into())));
        q.title = "Blade Runner 2049 2017".into();
        assert_eq!(q.parts(), Some(("Blade Runner 2049".into(), "2017".into())));
    }

    #[test]
    fn original_and_alternate_names_still_require_an_unambiguous_kind_and_year() {
        let mut q = Lookup {
            title: "அலை 2025".into(),
            series: false,
        };
        let mut data = json!({"metas":[
            {"name":"Wave","type":"movie","id":"tt1234567","original_title":"அலை","releaseInfo":"2025"},
            {"name":"Surf","type":"movie","id":"tt7654321","aliases":[{"title":"அலை"}],"year":2024},
            {"name":"அலை","type":"series","id":"tt2345678","year":2025},
            {"name":"அலை","type":"movie","id":"tt1234568","imdb_id":"tt9999999","year":2025}
        ]});
        assert_eq!(q.select(&data.to_string()).as_deref(), Some("tt1234567"));
        assert!(q.alias_query(&data.to_string()).is_none());
        data["metas"][1]["year"] = json!(2025);
        assert!(q.select(&data.to_string()).is_none());
        assert!(q.alias_query(&data.to_string()).is_none());
        data["metas"][0]["original_title"] = json!("அலைகள்");
        assert_eq!(q.select(&data.to_string()).as_deref(), Some("tt7654321"));
        q.title = "அல 2025".into();
        assert!(q.select(&data.to_string()).is_none());
        assert_ne!(identity("கல்"), identity("கல"));
        assert_eq!(identity("கோ"), identity("க\u{0bc7}\u{0bbe}"));
        assert_ne!(identity("கோ"), identity("கொ"));
        assert_eq!(identity("O’Brien – Part II"), identity("O'Brien - Part II"));
    }

    #[test]
    fn alias_checks_send_only_same_year_ids_and_require_exact_unique_confirmation() {
        let mut q = Lookup {
            title: "விக்ரம் 2022".into(),
            series: false,
        };
        let results = json!({"metas":[
            {"name":"Vikram","type":"movie","id":"tt9179430","releaseInfo":"2022"},
            {"name":"Vikram Vedha","type":"movie","id":"tt13131350","releaseInfo":"2022"},
            {"name":"Vikram","type":"movie","id":"tt0320736","releaseInfo":"1986"},
            {"name":"Vikram","type":"series","id":"tt7654321","year":2022},
            {"name":"Vikram","type":"movie","id":"tt7777777"},
            {"name":"Vikram","type":"movie","id":"tt1234567?extra","year":2022}
        ]})
        .to_string();
        let url = q.alias_query(&results).unwrap();
        assert!(url.starts_with("https://query.wikidata.org/sparql?"));
        assert!(url.contains("tt9179430") && url.contains("tt13131350"));
        for excluded in [
            "tt0320736",
            "tt7654321",
            "tt7777777",
            "tt1234567",
            "Vikram",
            "2022",
            "%E0%AE",
        ] {
            assert!(!url.contains(excluded));
        }
        let mut data = json!({"results":{"bindings":[
            {"id":{"value":"tt9179430"},"alias":{"value":"விக்ரம்"}},
            {"id":{"value":"tt13131350"},"alias":{"value":"விக்ரம் வேதா"}}
        ]}});
        assert_eq!(
            q.select_alias(&results, &data.to_string()).as_deref(),
            Some("tt9179430")
        );
        data["results"]["bindings"][1]["alias"]["value"] = json!("விக்ரம்");
        assert!(q.select_alias(&results, &data.to_string()).is_none());
        data["results"]["bindings"][1]["id"]["value"] = json!("tt0320736");
        assert!(q.select_alias(&results, &data.to_string()).is_none());
        assert!(q.select_alias(&results, "{}").is_none());
        q.title = "விக்ரம்".into();
        assert!(q.alias_query(&results).is_none());
        q.title = "Random 2022".into();
        assert!(q.alias_query(&results).is_none());
    }

    #[test]
    fn incomplete_details_use_only_reported_credits_for_the_confirmed_id() {
        let q = Lookup {
            title: "Wave 2025".into(),
            series: false,
        };
        let mut data = json!({"meta":{
            "imdb_id":"tt1234567", "type":"movie","year":2025,"description":"N/A",
            "overview":"A short film.","cast":["unknown"],"stars":["Name One", "Name Two"],
            "credits":{"cast":[{"name":"Name One"},{"name":"Name Three"}]},
            "links":[{"category":"Starring","name":"Name Four"}]
        }});
        let details = q.details("tt1234567", &data.to_string()).unwrap();
        assert_eq!(details.description, "A short film.");
        assert_eq!(details.cast, "Name One, Name Two, Name Three, Name Four");
        assert!(details.directors.is_empty() && details.portraits.is_empty());
        data["meta"]["year"] = json!(1995);
        assert!(q.details("tt1234567", &data.to_string()).is_none());
        data["meta"]["year"] = json!(2025);
        data["meta"]["id"] = json!("tt7654321");
        assert!(q.details("tt1234567", &data.to_string()).is_none());
    }

    #[test]
    fn restrict_artwork_to_expected_ids_and_bounded_rasters() {
        assert_eq!(
            artwork_path("tt1234567", "logo").unwrap(),
            "/logo/medium/tt1234567/img"
        );
        assert!(artwork_path("tt1234/../", "backdrop").is_none());
        assert!(artwork_path("tt1234567", "../../other").is_none());
        assert!(artwork_type(b"<svg><script/></svg>").is_none());
        assert!(artwork_type(b"\xff\xd8\xff").is_none());
        assert_eq!(
            artwork_type(include_bytes!("../Ui/assets/open-player.png")),
            Some("image/png")
        );
        assert_eq!(artwork_type(&crate::test_art::jpeg()), Some("image/jpeg"));
        assert!(artwork_type(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xff\xff\xff\0\0\0\x02").is_none());
    }

    #[test]
    fn queries_do_not_send_paths_or_untrusted_hosts() {
        let mut q = Lookup {
            title: "Last Tide (2024)".into(),
            series: false,
        };
        assert_eq!(
            q.search().unwrap(),
            format!("{ROOT}/catalog/movie/top/search=Last%20Tide.json")
        );
        let results = r#"{"metas":[{"name":"Last Tide","type":"movie","id":"tt1234567","releaseInfo":"2024"},{"name":"Last Tide","type":"movie","id":"tt7654321","releaseInfo":"1989"}]}"#;
        assert_eq!(q.select(results).as_deref(), Some("tt1234567"));
        q.title = "Last Tide".into();
        assert_eq!(q.select(results), None);
        q.title = "Blade Runner 2049 2017".into();
        assert_eq!(q.parts(), Some(("Blade Runner 2049".into(), "2017".into())));
        q.title = "C:\\Movies\\my video.mp4".into();
        assert_eq!(q.search(), None);
        assert_eq!(q.metadata("../file"), None);
    }
    #[test]
    fn episodes_require_a_season_and_number() {
        let q = Lookup {
            title: "Sea".into(),
            series: true,
        };
        let data = r#"{"meta":{"id":"tt1234567","type":"series","videos":[{"name":"Sun","number":2,"season":1,"released":"2024-11-01T18:00","overview":"A morning"},{"name":"Invalid episode"}]}}"#;
        let details = q.details("tt1234567", data).unwrap();
        assert_eq!(details.episodes.len(), 1);
        let ep = &details.episodes[0];
        assert_eq!(
            (ep.season, ep.number, ep.title.as_str(), ep.date.as_str()),
            (1, 2, "Sun", "2024-11-01")
        );
    }
    #[test]
    fn merge_real_credits_without_inventing_missing_fields() {
        let q = Lookup {
            title: "North".into(),
            series: false,
        };
        let sample = r#"{"meta":{"id":"tt1234567","type":"movie","cast":["Kavi","Ling"],"writer":["Maya"],
            "links":[{"category":"Cast","name":"KAVI"},{"category":"actor","name":"Ari"},
                {"category":"Directors","name":"John"},{"category":"Genres","name":"Drama"},
                {"category":"Writers","name":"https://example.org/"}],
            "country":"India, Sri Lanka","runtime":"169 min","imdbRating":"8.71"}}"#;
        let info = q.details("tt1234567", sample).unwrap();
        assert_eq!(info.runtime, "2h 49m");
        assert_eq!(info.cast, "Kavi, Ling, Ari");
        assert_eq!(info.directors, "John");
        assert_eq!(info.writers, "Maya");
        assert_eq!(info.countries, "India, Sri Lanka");
        assert_eq!(info.genres, "Drama");
        assert!(info.creators.is_empty() && info.maturity.is_empty() && info.tags.is_empty());
        assert_eq!(info.rating, "8.7");
        let extra = r#"{"meta":{"id":"tt1234567","type":"movie","runtime":120,"contentRating":"U/A 13+",
           "keywords":["Warm",{"name":"Mystery"}],"contentWarnings":["Language"],"imdbRating":16}}"#;
        let info = q.details("tt1234567", extra).unwrap();
        assert_eq!(info.runtime, "2h");
        assert_eq!(info.maturity, "U/A 13+");
        assert_eq!(info.tags, "Warm, Mystery");
        assert_eq!(info.advisory, "Language");
        assert!(info.rating.is_empty());
    }
    #[test]
    fn extracts_only_displayable_metadata() {
        let q = Lookup {
            title: "அலை".into(),
            series: true,
        };
        assert!(q.search().unwrap().contains("/series/top/search=%"));
        let data = r#"{"meta":{"id":"tt7654321","type":"series","cast":["A","B"],"description":"Waves\n  return.","imdbRating":"7.3","releaseInfo":"2024–"}}"#;
        let result = q.details("tt7654321", data).unwrap();
        assert_eq!(
            (
                result.description.as_str(),
                result.cast.as_str(),
                result.rating.as_str(),
                result.year.as_str()
            ),
            ("Waves return.", "A, B", "7.3", "2024")
        );
        assert!(q.details("tt1234567", data).is_none());
        assert!(q.select("not json").is_none());
    }
}
