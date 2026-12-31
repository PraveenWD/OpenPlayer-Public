//! Optional, on-demand actor photos. Only the selected film's public identifier
//! is searched. Match both the film credit and the full name, never a first
//! search hit. An absent or ambiguous match stays a text credit.
use super::{clean, displayable, identity, parse, valid_id};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Debug, Clone, Serialize)]
pub struct Portrait {
    pub index: usize,
    pub name: String,
    pub author: String,
    pub licence: String,
    pub source: String,
    pub terms: String,
    pub thumbnail: String,
}

const FILE: &str = "commons.wikimedia.org/wiki/Special:FilePath/";
pub const IMAGES: &str = "https://thumb.wikimedia.org";
pub const DATA: &str = "https://query.wikidata.org";
pub const COMMONS: &str = "https://commons.wikimedia.org";
const MAX: usize = 6;

pub(super) fn encode(value: &str) -> String {
    use std::fmt::Write;
    let mut result = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            result.push(byte as char);
        } else {
            let _ = write!(result, "%{byte:02X}");
        }
    }
    result
}

pub fn lookup(id: &str) -> Option<String> {
    if !valid_id(id) {
        return None;
    }
    // Keep people without images in the credits. Group spellings under
    // the same actor and preserve billing order when the film provides it.
    // Keep the three properties in one bounded join against this film.
    // Separate UNION branches materialize a very large intermediate result.
    let query = format!(
        "SELECT ?id ?role ?person ?name ?image (GROUP_CONCAT(DISTINCT ?alias;separator=\"|\") AS ?aliases) WHERE {{ \
         VALUES ?id {{ \"{id}\" }} ?film wdt:P345 ?id . \
         VALUES (?role ?credit) {{ (\"cast\" wdt:P161) (\"director\" wdt:P57) (\"writer\" wdt:P58) }} \
         ?film ?credit ?person . ?person rdfs:label ?name . FILTER(LANG(?name)=\"en\") \
         OPTIONAL {{ ?person wdt:P18 ?image }} \
         OPTIONAL {{ ?film p:P161 ?claim . ?claim ps:P161 ?person ; pq:P1545 ?position }} \
         OPTIONAL {{ ?person (skos:altLabel|rdfs:label) ?alias . \
         FILTER(LANG(?alias) IN (\"en\",\"ta\",\"te\",\"ml\",\"hi\",\"kn\",\"ko\",\"ja\",\"zh\",\"fr\",\"es\",\"de\",\"it\",\"pt\",\"ar\")) }} \
         }} GROUP BY ?id ?role ?person ?name ?image \
         ORDER BY (?role=\"cast\") COALESCE(MIN(xsd:integer(?position)),99999) ?name LIMIT 64"
    );
    Some(format!(
        "{DATA}/sparql?format=json&query={}",
        encode(&query)
    ))
}

fn filename(raw: &str) -> Option<String> {
    if raw.len() > 840 || raw.is_empty() {
        return None;
    }
    let mut text = Vec::new();
    let mut bytes = raw.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let digit = |v: u8| (v as char).to_digit(16);
            text.push((digit(bytes.next()?)? * 16 + digit(bytes.next()?)?) as u8);
        } else {
            text.push(byte)
        }
    }
    let name = String::from_utf8(text).ok()?.replace('_', " ");
    let lower = name.to_lowercase();
    (!name.contains(['/', '\\', ':', '?', '#', '|', '%', '<', '>'])
        && !name.contains("..")
        && !name.chars().any(char::is_control)
        && [".jpg", ".jpeg", ".png", ".webp"]
            .iter()
            .any(|ext| lower.ends_with(ext))
        && name.len() <= 250)
        .then_some(name)
}

#[derive(Debug)]
pub struct Credit {
    index: usize,
    name: String,
    file: String,
}
fn person_id(row: &Value) -> Option<&str> {
    let uri = row["person"]["value"].as_str()?;
    let id = uri
        .strip_prefix("http://www.wikidata.org/entity/Q")
        .or_else(|| uri.strip_prefix("https://www.wikidata.org/entity/Q"))?;
    ((1..=15).contains(&id.len()) && !id.starts_with('0') && id.bytes().all(|v| v.is_ascii_digit()))
        .then_some(id)
}

#[derive(Default)]
pub struct Billing {
    pub cast: String,
    pub directors: String,
    pub writers: String,
}

fn role(row: &Value) -> &str {
    row["role"]["value"].as_str().unwrap_or("cast")
}

#[cfg(test)]
pub fn cast(id: &str, raw: &str) -> Option<String> {
    let names = billing(id, raw)?.cast;
    (!names.is_empty()).then_some(names)
}

/// Fill missing credits only from the film already selected by the catalogue.
/// The same response is used for portraits, including when none are usable.
pub fn billing(id: &str, raw: &str) -> Option<Billing> {
    if !valid_id(id) {
        return None;
    }
    let data = parse(raw)?;
    let rows = data["results"]["bindings"].as_array()?;
    if rows.len() > 64
        || rows
            .iter()
            .any(|row| row["id"]["value"].as_str() != Some(id))
    {
        return None;
    }
    Some(Billing {
        cast: names(rows, "cast", 20),
        directors: names(rows, "director", 8),
        writers: names(rows, "writer", 8),
    })
}

fn names(rows: &[Value], wanted: &str, limit: usize) -> String {
    let mut people = std::collections::HashSet::new();
    let mut labels = std::collections::HashSet::new();
    let names: Vec<_> = rows
        .iter()
        .filter(|row| role(row) == wanted)
        .filter_map(|row| {
            let person = person_id(row)?;
            let value = row["name"]["value"].as_str()?;
            if value.len() > 304 || value.contains(['<', '>', '@']) {
                return None;
            }
            let name = clean(&value.replace(',', " "), 77);
            (name.chars().count() <= 76
                && displayable(&name)
                && name.chars().any(char::is_alphabetic)
                && people.insert(person)
                && labels.insert(identity(&name)))
            .then_some(name)
        })
        .take(limit)
        .collect();
    names.join(", ")
}

pub fn credits(cast: &str, raw: &str) -> Option<Vec<Credit>> {
    let data = parse(raw)?;
    let rows = data["results"]["bindings"].as_array()?;
    if rows.len() > 64 {
        return None;
    }
    let mut credits = Vec::new();
    for (index, name) in cast.split(',').map(str::trim).take(MAX).enumerate() {
        if name.is_empty() || name.chars().count() > 76 {
            continue;
        }
        let label = identity(name);
        let mut matches = rows
            .iter()
            .filter(|row| role(row) == "cast")
            .filter_map(|row| {
                let person = person_id(row);
                let canonical = row["name"]["value"].as_str()?;
                if canonical.len() > 600
                    || label.is_empty()
                    || (!row["person"].is_null() && person.is_none())
                {
                    return None;
                }
                let exact = identity(canonical) == label;
                let alias = || {
                    person.is_some()
                        && row["aliases"]["value"].as_str().is_some_and(|names| {
                            names
                                .split('|')
                                .take(128)
                                .any(|name| name.len() <= 600 && identity(name) == label)
                        })
                };
                if !exact && !alias() {
                    return None;
                }
                // Two identically named actors are still ambiguous when only
                // one of them has a photo.
                let image = row["image"]["value"].as_str().and_then(|path| {
                    let path = path
                        .strip_prefix("http://")
                        .or_else(|| path.strip_prefix("https://"))?;
                    filename(path.strip_prefix(FILE)?)
                });
                Some((person, image))
            });
        if let Some((person, Some(file))) = matches.next()
            && matches.all(|(other, image)| other == person && image.as_ref() == Some(&file))
        {
            credits.push(Credit {
                index,
                name: name.to_owned(),
                file,
            });
        }
    }
    (!credits.is_empty()).then_some(credits)
}
pub fn attribution_query(people: &[Credit]) -> Option<String> {
    if people.is_empty() {
        return None;
    }
    let names = people
        .iter()
        .take(MAX)
        .map(|entry| format!("File:{}", entry.file))
        .collect::<Vec<_>>()
        .join("|");
    Some(format!(
        "{COMMONS}/w/api.php?action=query&format=json&formatversion=2&prop=imageinfo&iiprop=url%7Cextmetadata&iiurlwidth=120&iiextmetadatafilter=Artist%7CLicenseShortName%7CLicenseUrl%7CAttribution&titles={}",
        encode(&names)
    ))
}

fn author(meta: &Value) -> Option<String> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());
    let raw = ["Attribution", "Artist"]
        .iter()
        .find_map(|key| meta[*key]["value"].as_str().filter(|v| !v.is_empty()))?;
    let result = TAG
        .replace_all(raw, "")
        .replace("&amp;", "&")
        .replace("&#039;", "'")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ");
    let name = clean(&result, 180);
    (!name.is_empty() && !name.contains("://") && !name.contains('@') && !name.contains(['<', '>']))
        .then_some(name)
}

fn portrait(credit: &Credit, page: &Value) -> Option<Portrait> {
    let title = page["title"]
        .as_str()?
        .strip_prefix("File:")?
        .replace('_', " ");
    if title != credit.file {
        return None;
    }
    let file = page["imageinfo"].as_array()?.first()?;
    let path = file["thumburl"].as_str()?.split('?').next()?;
    let path = path
        .strip_prefix(IMAGES)
        .or_else(|| path.strip_prefix("https://upload.wikimedia.org"))?;
    let relative = path.strip_prefix("/wikipedia/commons/thumb/")?;
    let mut segments = relative.split('/');
    let first = segments.next()?;
    let second = segments.next()?;
    let original = segments.next()?;
    let thumb = segments.next()?;
    if first.len() != 1
        || second.len() != 2
        || !second.starts_with(first)
        || !second.bytes().all(|b| b.is_ascii_hexdigit())
        || segments.next().is_some()
        || filename(original)? != title
        || filename(thumb.strip_prefix("120px-")?)? != title
        || !path.is_ascii()
        || path.contains(['\\', '#', ' '])
    {
        return None;
    }
    let meta = &file["extmetadata"];
    let licence = meta["LicenseShortName"]["value"].as_str()?;
    let terms = match licence {
        "Public domain" => "https://creativecommons.org/publicdomain/mark/1.0/".into(),
        "CC0" => "https://creativecommons.org/publicdomain/zero/1.0/".into(),
        _ => {
            let (family, v) = licence
                .split_once(' ')
                .and_then(|(_, s)| s.split_once(' '))?;
            if !matches!(family, "BY" | "BY-SA")
                || !matches!(v, "1.0" | "2.0" | "2.5" | "3.0" | "4.0")
                || !licence.starts_with("CC ")
            {
                return None;
            }
            let link = format!(
                "https://creativecommons.org/licenses/{}/{v}/",
                family.to_lowercase()
            );
            if meta["LicenseUrl"]["value"].as_str()?.trim_end_matches('/')
                != link.trim_end_matches('/')
            {
                return None;
            }
            link
        }
    };
    Some(Portrait {
        index: credit.index,
        name: credit.name.clone(),
        author: author(meta)?,
        licence: licence.to_string(),
        source: format!("{COMMONS}/?curid={}", page["pageid"].as_u64()?),
        terms,
        thumbnail: format!("{IMAGES}{path}"),
    })
}
pub fn photos(people: &[Credit], raw: &str) -> Option<Vec<Portrait>> {
    let data = parse(raw)?;
    let pages = data["query"]["pages"].as_array()?;
    Some(
        people
            .iter()
            .filter_map(|person| {
                pages
                    .iter()
                    .take(MAX)
                    .find_map(|page| portrait(person, page))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn crew_and_cast_are_separate_and_bound_to_the_chosen_id() {
        let row = |role: &str, name: &str| {
            serde_json::json!({
                "id":{"value":"tt0816692"}, "role":{"value":role},
                "person":{"value":"http://www.wikidata.org/entity/Q123"},"name":{"value":name},
                "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Example.jpg"}
            })
        };
        let raw = serde_json::json!({"results":{"bindings":[
            row("cast","One Actor"),row("writer","A Writer"),row("director","A Director"),
            row("director","A Director"),row("ignored","Other")
        ]}})
        .to_string();
        let names = billing("tt0816692", &raw).unwrap();
        assert_eq!(names.cast, "One Actor");
        assert_eq!(names.directors, "A Director");
        assert_eq!(names.writers, "A Writer");
        assert!(billing("tt7654321", &raw).is_none());
        assert!(credits("A Director, A Writer", &raw).is_none());
        let url = lookup("tt0816692").unwrap();
        assert!(url.contains("P57") && url.contains("P58") && url.contains("P161"));
    }

    #[test]
    fn cast_fallback_requires_the_selected_film_and_keeps_credits_without_images() {
        let mut rows = json!({"results":{"bindings":[
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q123"},"name":{"value":"Name One"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q456"},"name":{"value":"Name Two"},
             "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Name_Two.jpg"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q123"},"name":{"value":"Name One"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q7"},"name":{"value":"https://example.org/test"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q8"},"name":{"value":"unknown"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://example.org/entity/Q99"},"name":{"value":"Invalid Person"}}
        ]}});
        let raw = rows.to_string();
        let names = cast("tt1234567", &raw).unwrap();
        assert_eq!(names, "Name One, Name Two");
        let photos = credits(&names, &raw).unwrap();
        assert_eq!(photos.len(), 1);
        assert_eq!(photos[0].index, 1);
        assert_eq!(photos[0].name, "Name Two");
        assert!(cast("tt9876543", &raw).is_none());
        assert!(cast("tt1234567?", &raw).is_none());
        rows["results"]["bindings"][0]["id"]["value"] = json!("tt7654321");
        assert!(cast("tt1234567", &rows.to_string()).is_none());
    }

    #[test]
    fn duplicate_cast_names_cannot_borrow_a_photo() {
        let rows = json!({"results":{"bindings":[
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q1"},"name":{"value":"Same Name"},
             "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Name_A.jpg"}},
            {"id":{"value":"tt1234567"},"person":{"value":"http://www.wikidata.org/entity/Q2"},"name":{"value":"Same Name"}}
        ]}}).to_string();
        assert_eq!(cast("tt1234567", &rows).as_deref(), Some("Same Name"));
        assert!(credits("Same Name", &rows).is_none());
    }

    #[test]
    fn aliases_require_a_unique_credited_person_and_complete_name() {
        let first = json!({
            "name":{"value":"Kamal Haasan"},
            "aliases":{"value":"Kamal Hassan|கமல் ஹாசன்|கமல்ஹாஸன்"},
            "person":{"value":"http://www.wikidata.org/entity/Q12345"},
            "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Portrait_A.jpg"}
        });
        let data = json!({"results":{"bindings":[first.clone()]}}).to_string();
        let people = credits("Other,கமல் ஹாசன்", &data).unwrap();
        assert_eq!(people[0].index, 1);
        assert_eq!(people[0].name, "கமல் ஹாசன்");
        assert!(credits("Kamal Hassan", &data).is_some());
        assert!(credits("Kamal", &data).is_none());
        let mut second = first.clone();
        second["person"]["value"] = json!("http://www.wikidata.org/entity/Q54321");
        let data = json!({"results":{"bindings":[first,second]}}).to_string();
        assert!(credits("Kamal Hassan", &data).is_none());
        let unverified = json!({"results":{"bindings":[{
            "name":{"value":"Name One"}, "aliases":{"value":"Alternate"},
            "person":{"value":"https://example.org/entity/Q12345"},
            "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Portrait_A.jpg"}
        }]}})
        .to_string();
        assert!(credits("Alternate", &unverified).is_none());
    }

    #[test]
    fn portraits_are_bound_to_credited_names_and_validated_commons_files() {
        assert!(lookup("tt1234567?").is_none());
        assert!(!lookup("tt1234567").unwrap().contains("Actor"));
        let credit = json!({"name":{"value":"Actor A"},"image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Actor_A.jpg"}});
        let result = json!({"results":{"bindings":[credit]}});
        let people = credits("Other, Actor A", &result.to_string()).unwrap();
        assert_eq!(people[0].index, 1);
        assert!(
            attribution_query(&people)
                .unwrap()
                .contains("File%3AActor%20A.jpg")
        );
        let mut reply = json!({"query":{"pages":[{"title":"File:Actor A.jpg","pageid":3,"imageinfo":[{
            "thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a1/Actor_A.jpg/120px-Actor_A.jpg?ignored=true",
            "extmetadata":{"Artist":{"value":"<a>Photographer</a>"},"LicenseShortName":{"value":"CC BY 4.0"},
            "LicenseUrl":{"value":"https://creativecommons.org/licenses/by/4.0"}}
        }]}]}});
        let p = photos(&people, &reply.to_string()).unwrap();
        assert_eq!(p[0].author, "Photographer");
        assert!(!p[0].thumbnail.contains('?'));
        for bad in [
            "https://thumb.wikimedia.org.example.org/file.jpg",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a1/Actor_A.jpg/120px-Other.jpg",
            "https://thumb.wikimedia.org/wikipedia/commons/thumb/a/a1/%2e%2e%2Ftest.jpg/120px-test.jpg",
        ] {
            reply["query"]["pages"][0]["imageinfo"][0]["thumburl"] = json!(bad);
            assert!(photos(&people, &reply.to_string()).unwrap().is_empty());
        }
        assert!(credits("Wrong Person", &result.to_string()).is_none());
        assert!(filename("Bad%2Ffile.jpg").is_none());
        assert!(filename("Bad%25file.jpg").is_none());
        assert!(filename("Bad.svg").is_none());
    }
}
