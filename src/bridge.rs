//! Shared request protocol for native clients. Video frames never cross this boundary.
use crate::{Catalog, Source, Subtitle, group};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    error::Error,
    path::Path,
    sync::{Mutex, OnceLock},
};

struct Database {
    path: String,
    catalog: Mutex<Catalog>,
}

static CATALOG: OnceLock<Database> = OnceLock::new();

#[cfg(target_os = "android")]
pub(crate) fn stream_catalog() -> Option<std::sync::MutexGuard<'static, Catalog>> {
    CATALOG.get()?.catalog.lock().ok()
}

pub(crate) fn execute(input: &str) -> String {
    let response = std::panic::catch_unwind(|| {
        request(input).unwrap_or_else(|err| json!({"error": err.to_string()}))
    });
    response
        .unwrap_or_else(|_| json!({"error": "Catalog unavailable"}))
        .to_string()
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase")]
enum Request {
    Open {
        path: String,
    },
    List,
    StreamTracks {
        id: i64,
        value: Option<String>,
    },
    EditPlaylist {
        change: crate::playlists::Edit,
    },
    TrackLabel {
        audio: bool,
        index: usize,
        track: crate::tracks::Descriptor,
    },
    TrackChoices {
        id: i64,
        value: Option<crate::tracks::Choices>,
    },
    Discover {
        files: Vec<crate::discovery::Candidate>,
    },
    Portraits {
        id: String,
        cast: String,
        people: Option<String>,
        media: Option<String>,
    },
    Lookup {
        query: crate::facts::Lookup,
        #[serde(default)]
        results: Option<String>,
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        aliases: Option<String>,
        #[serde(default)]
        summary: Option<Value>,
    },
    Import {
        sources: Vec<Source>,
    },
    ClearLibrary,
    Scene {
        id: i64,
        position: Option<i64>,
    },
    Marks {
        id: i64,
        position: Option<i64>,
        keep: Option<bool>,
    },
    HideEpisode {
        id: i64,
    },
    Watching {
        id: i64,
        hidden: bool,
    },
    SetMetadataId {
        id: i64,
        // A missing field is an invalid command. Only an explicit null
        // should remove a user's title correction.
        #[serde(deserialize_with = "metadata_id")]
        value: Option<String>,
    },
    Forget {
        id: i64,
    },
    RemoveMissing {
        entries: Vec<crate::MissingEntry>,
    },
    Progress {
        id: i64,
        position: i64,
        duration: i64,
        ended: bool,
    },
    Attach {
        id: i64,
        subtitles: Vec<Subtitle>,
    },
    Captions {
        id: i64,
    },
}

fn metadata_id<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    if value
        .as_deref()
        .is_some_and(|id| !crate::facts::valid_id(id))
    {
        return Err(serde::de::Error::custom("Invalid IMDb title ID"));
    }
    Ok(value)
}

// Only display fields from a successful selection are returned by the host.
// Validate them again with the same kind, year, ID and text limits. Never
// admit an image location, portrait or episode list through this path.
fn selected_summary(
    query: &crate::facts::Lookup,
    id: &str,
    mut summary: Value,
) -> Option<crate::facts::Details> {
    let fields = summary.as_object_mut()?;
    let kind = if query.series { "series" } else { "movie" };
    if fields
        .get("type")
        .is_some_and(|value| value.as_str() != Some(kind))
    {
        return None;
    }
    // Only accept the normalized Details fields returned above. In particular
    // do not allow an alternate ID or releaseInfo to replace the selected year.
    fields.retain(|key, value| {
        value.is_string()
            && matches!(
                key.as_str(),
                "id" | "description"
                    | "cast"
                    | "rating"
                    | "genres"
                    | "year"
                    | "creators"
                    | "directors"
                    | "writers"
                    | "countries"
                    | "tags"
                    | "maturity"
                    | "advisory"
                    | "runtime"
            )
    });
    fields.insert("type".into(), kind.into());
    for (key, field) in [
        ("rating", "imdbRating"),
        ("maturity", "contentRating"),
        ("advisory", "contentAdvisory"),
    ] {
        if let Some(value) = fields.remove(key) {
            fields.insert(field.into(), value);
        }
    }
    query.details(id, &json!({"meta":summary}).to_string())
}

fn request(input: &str) -> Result<Value, Box<dyn Error>> {
    let command = serde_json::from_str(input)?;
    if let Request::TrackLabel {
        audio,
        index,
        track,
    } = command
    {
        return Ok(serde_json::to_value(track.label(audio, index))?);
    }
    // Title matching is stateless. A catalog import need not hold up the
    // visible title or an opted-in shelf lookup.
    if let Request::Lookup {
        query,
        results,
        id,
        aliases,
        summary,
    } = command
    {
        return Ok(match (results, id, aliases) {
            (None, None, None) => json!({"url":query.search()}),
            (Some(body), None, aliases) => {
                let id = query.select(&body).or_else(|| {
                    aliases
                        .as_deref()
                        .and_then(|data| query.select_alias(&body, data))
                });
                if id.is_none()
                    && aliases.is_none()
                    && let Some(url) = query.alias_query(&body)
                {
                    return Ok(json!({"aliasUrl":url}));
                }
                let facts = id.as_deref().and_then(|s| query.catalog_details(s, &body));
                json!({"url":id.as_deref().and_then(|s|query.metadata(s)),"id":id,"facts":facts})
            }
            (Some(body), Some(id), None) => {
                let mut facts = query.details(&id, &body);
                if query.direct_id().is_none()
                    && let Some(full) = facts.as_mut()
                    && let Some(other) = summary.and_then(|s| selected_summary(&query, &id, s))
                {
                    full.fill_missing(&other);
                }
                json!({"facts":facts})
            }
            _ => json!({}),
        });
    }
    if let Request::Portraits {
        id,
        mut cast,
        people,
        media,
    } = command
    {
        use crate::facts::portraits;
        let Some(url) = portraits::lookup(&id) else {
            return Ok(json!({}));
        };
        let Some(raw) = people else {
            return Ok(json!({"url":url}));
        };
        // The same Wikidata response supplies both missing names and public
        // image references. A text credit never depends on an available photo.
        let mut reply = json!({});
        let Some(names) = portraits::billing(&id, &raw) else {
            return Ok(reply);
        };
        if !names.directors.is_empty() {
            reply["directors"] = json!(names.directors);
        }
        if !names.writers.is_empty() {
            reply["writers"] = json!(names.writers);
        }
        if cast.trim().is_empty() {
            if names.cast.is_empty() {
                return Ok(reply);
            }
            cast = names.cast;
            reply["cast"] = json!(cast);
        }
        if let Some(credits) = portraits::credits(&cast, &raw) {
            match media {
                None => reply["url"] = json!(portraits::attribution_query(&credits)),
                Some(data) => reply["portraits"] = json!(portraits::photos(&credits, &data)),
            }
        }
        return Ok(reply);
    }
    if let Request::Open { path } = command {
        if CATALOG.get().is_none() {
            let db = Catalog::open(Path::new(&path))?;
            let _ = CATALOG.set(Database {
                path: path.clone(),
                catalog: Mutex::new(db),
            });
        }
        if CATALOG.get().is_some_and(|db| db.path != path) {
            return Err("A different library is already open".into());
        }
        return Ok(json!({}));
    }
    let mut db = CATALOG
        .get()
        .ok_or("Catalog is closed")?
        .catalog
        .lock()
        .map_err(|_| "Catalog interrupted")?;
    match command {
        Request::Open { .. }
        | Request::TrackLabel { .. }
        | Request::Lookup { .. }
        | Request::Portraits { .. } => unreachable!(),
        Request::StreamTracks { id, value } => {
            return Ok(json!({"info":db.stream_tracks(id,value.as_deref())}));
        }
        Request::TrackChoices { id, value } => {
            if let Some(choice) = value {
                db.set_choices(id, &choice)?;
            }
            return Ok(serde_json::to_value(db.choices(id)?)?);
        }
        Request::Discover { files } => {
            let indexes: Vec<_> = files
                .iter()
                .enumerate()
                .filter(|(_, v)| v.include())
                .map(|(i, _)| i)
                .collect();
            return Ok(json!({"indexes":indexes}));
        }
        Request::EditPlaylist { change } => {
            let selected = db.edit_playlist(change)?;
            return Ok(json!({"selected":selected,"playlists":db.playlists()?}));
        }
        Request::List => {
            let items = db.items()?;
            let rows = group(&items);
            let shelves = crate::shelves(&items, &rows);
            return Ok(
                json!({"rows":rows,"shelves":shelves,"matches":db.shelf_matches().unwrap_or_default(),"items":items,"scenes":db.scenes()?,"playlists":db.playlists()?}),
            );
        }
        Request::Import { sources } => return Ok(json!({"ids": db.import(&sources)?})),
        Request::ClearLibrary => {
            db.clear_library()?;
            return Ok(json!({}));
        }
        Request::Scene { id, position } => db.set_scene(id, position)?,
        Request::Marks { id, position, keep } => {
            if id <= 0 {
                return Err("Invalid video".into());
            }
            match (position, keep) {
                (None, None) => {}
                (Some(at), Some(keep)) => db.set_bookmark(id, at, keep)?,
                _ => return Err("Incomplete bookmark".into()),
            }
            return Ok(json!({"times":db.bookmarks(id)?}));
        }
        Request::HideEpisode { id } => db.hide_episode(id)?,
        Request::Watching { id, hidden } => db.hide_watching(id, hidden)?,
        Request::SetMetadataId { id, value } => db.set_metadata_id(id, value.as_deref())?,
        Request::Forget { id } => db.forget(id)?,
        Request::RemoveMissing { entries } => {
            if entries.len() > 128 {
                return Err("Too many entries".into());
            }
            return Ok(json!({"ids":db.remove_missing(&entries)?}));
        }
        Request::Progress {
            id,
            position,
            duration,
            ended,
        } => db.progress(id, position, duration, ended)?,
        Request::Attach { id, subtitles } => db.attach(id, &subtitles)?,
        Request::Captions { id } => {
            let subtitles = db.subtitles(id)?;
            let result: Vec<_> = subtitles
                .iter()
                .map(|sub| {
                    json!({
                        "location":sub.location,"name":sub.name,"language":sub.language(),"label":sub.label()
                    })
                })
                .collect();
            return Ok(json!({"tracks":result}));
        }
    }
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refresh_native_batch_requires_original_locations() {
        let parse = |entry: Value| {
            serde_json::from_value::<Request>(json!({"cmd":"removeMissing","entries":[entry]}))
        };
        assert!(
            matches!(parse(json!({"id":2,"location":"content://media/2"})),
            Ok(Request::RemoveMissing { entries }) if entries.len()==1 && entries[0].id==2)
        );
        assert!(parse(json!({"id":2})).is_err());
        assert!(parse(json!({"location":"content://media/2"})).is_err());
        assert!(parse(json!({"id":2,"location":"content://media/2","force":true})).is_err());
    }

    #[test]
    fn title_correction_requires_an_explicit_id_or_null() {
        let parse = |value: Value| {
            serde_json::from_value::<Request>(json!({"cmd":"setMetadataId","id":1,"value":value}))
        };
        for id in ["tt1234567", "tt123456789012"] {
            assert!(matches!(
                parse(json!(id)),
                Ok(Request::SetMetadataId { id: 1, value: Some(v) }) if v == id
            ));
        }
        assert!(matches!(
            parse(Value::Null),
            Ok(Request::SetMetadataId { id: 1, value: None })
        ));
        assert!(serde_json::from_str::<Request>(r#"{"cmd":"setMetadataId","id":1}"#).is_err());
        assert!(
            serde_json::from_str::<Request>(r#"{"cmd":"setMetadataId","id":"1","value":null}"#)
                .is_err()
        );
        for bad in [
            json!(false),
            json!(0),
            json!([]),
            json!({}),
            json!(""),
            json!("tt123456"),
            json!("tt1234567890123"),
            json!("tt123456７"),
            json!("TT1234567"),
            json!("tt1234567 "),
            json!("tt1234567/credits"),
        ] {
            assert!(parse(bad).is_err());
        }
    }

    #[test]
    fn corrected_series_uses_one_verified_metadata_response_with_episodes() {
        let mut input = json!({"cmd":"lookup","query":{"title":"tt1234567","series":true}});
        let url = "https://v3-cinemeta.strem.io/meta/series/tt1234567.json";
        assert_eq!(request(&input.to_string()).unwrap(), json!({"url":url}));
        let mut response = json!({"meta":{"type":"series","id":"tt1234567",
            "name":"Wave", "description":"A quiet journey", "cast":["Actor A"],
            "videos":[{"season":1,"episode":2,"name":"Crossing"}]}});
        input["results"] = response.to_string().into();
        let selected = request(&input.to_string()).unwrap();
        assert_eq!(selected["id"], "tt1234567");
        assert_eq!(selected["url"], url);
        assert_eq!(selected["facts"]["description"], "A quiet journey");
        assert_eq!(selected["facts"]["cast"], "Actor A");
        assert_eq!(selected["facts"]["episodes"][0]["title"], "Crossing");
        for (id, kind) in [("tt7654321", "series"), ("tt1234567", "movie")] {
            response["meta"]["id"] = id.into();
            response["meta"]["type"] = kind.into();
            input["results"] = response.to_string().into();
            let rejected = request(&input.to_string()).unwrap();
            assert!(rejected["id"].is_null() && rejected["facts"].is_null());
            assert!(rejected.get("aliasUrl").is_none());
        }
    }

    #[test]
    fn selected_title_supplies_safe_missing_fields_but_never_overrides_full_metadata() {
        let query = json!({"title":"Wave 2025","series":false});
        let results = json!({"metas":[
            {"name":"Wave","type":"movie","id":"tt7654321","year":1990,"description":"Remake"},
            {"name":"Wave","type":"movie","id":"tt1234567","year":2025,"cast":["Actor A"],
             "description":"Original story","poster":"https://example.invalid/poster"}
        ]});
        let select = json!({"cmd":"lookup","query":query,"results":results.to_string()});
        let matched = request(&select.to_string()).unwrap();
        assert_eq!(matched["id"], "tt1234567");
        assert_eq!(matched["facts"]["description"], "Original story");
        assert_eq!(matched["facts"]["cast"], "Actor A");
        assert!(!matched.to_string().contains("example.invalid"));

        let meta = json!({"meta":{"id":"tt1234567","type":"movie","year":2025,"cast":["Actor B"]}});
        let mut details = json!({"cmd":"lookup","query":query,"id":"tt1234567",
            "results":meta.to_string(),"summary":matched["facts"]});
        let merged = request(&details.to_string()).unwrap();
        assert_eq!(merged["facts"]["description"], "Original story");
        assert_eq!(merged["facts"]["cast"], "Actor B");

        details["summary"]["id"] = "tt7654321".into();
        assert_eq!(
            request(&details.to_string()).unwrap()["facts"]["description"],
            ""
        );
        details["summary"]["id"] = "tt1234567".into();
        details["summary"]["year"] = "1990".into();
        details["summary"]["releaseInfo"] = "2025".into();
        assert_eq!(
            request(&details.to_string()).unwrap()["facts"]["description"],
            ""
        );
        details["summary"]["year"] = "2025".into();
        details["summary"]["type"] = "series".into();
        assert_eq!(
            request(&details.to_string()).unwrap()["facts"]["description"],
            ""
        );
        details["results"] = "{}".into();
        assert!(request(&details.to_string()).unwrap()["facts"].is_null());
    }

    #[test]
    fn cast_fallback_preserves_text_without_photos_and_existing_credits() {
        let first = json!({"id":{"value":"tt1234567"},
            "person":{"value":"http://www.wikidata.org/entity/Q123"},
            "name":{"value":"Name One"}});
        let second = json!({"id":{"value":"tt1234567"},
            "person":{"value":"http://www.wikidata.org/entity/Q456"},
            "name":{"value":"Name Two"},
            "image":{"value":"http://commons.wikimedia.org/wiki/Special:FilePath/Name_Two.jpg"}});
        let ask = |id: &str, cast: &str, rows: Value| {
            let people = json!({"results":{"bindings":rows}}).to_string();
            let input = json!({"cmd":"portraits","id":id,"cast":cast,"people":people});
            request(&input.to_string()).unwrap()
        };
        assert_eq!(
            ask("tt1234567", "", json!([first])),
            json!({"cast":"Name One"})
        );
        assert_eq!(ask("tt7654321", "", json!([first])), json!({}));
        let both = ask("tt1234567", "", json!([first, second]));
        assert_eq!(both["cast"], "Name One, Name Two");
        assert!(
            both["url"]
                .as_str()
                .unwrap()
                .starts_with("https://commons.wikimedia.org/w/api.php?")
        );
        let known = ask("tt1234567", "Name Two", json!([first, second]));
        assert!(known.get("cast").is_none());
        assert_eq!(known["url"], both["url"]);
    }

    #[test]
    fn title_aliases_use_one_optional_step_and_preserve_direct_matches() {
        let mut input = json!({
            "cmd":"lookup",
            "query":{"title":"அலை 2025","series":false},
            "results":json!({"metas":[{
                "name":"Wave","type":"movie","releaseInfo":"2025","id":"tt1234567"
            }]}).to_string()
        });
        let first = request(&input.to_string()).unwrap();
        let url = first["aliasUrl"].as_str().unwrap();
        assert!(url.starts_with("https://query.wikidata.org/sparql?"));
        assert!(url.contains("tt1234567"));
        assert!(!url.contains("அலை") && !url.contains("%E0%AE") && !url.contains("Wave"));
        assert!(first["id"].is_null());

        input["aliases"] = json!({"results":{"bindings":[{
            "id":{"value":"tt1234567"},"alias":{"value":"அலை"}
        }]}})
        .to_string()
        .into();
        let matched = request(&input.to_string()).unwrap();
        assert_eq!(matched["id"], "tt1234567");
        assert_eq!(
            matched["url"],
            "https://v3-cinemeta.strem.io/meta/movie/tt1234567.json"
        );
        assert!(matched.get("aliasUrl").is_none());

        input["aliases"] = "{}".into();
        let failed = request(&input.to_string()).unwrap();
        assert!(failed["id"].is_null() && failed.get("aliasUrl").is_none());
        input["aliases"] = Value::Null;
        input["query"]["title"] = "Wave 2025".into();
        assert_eq!(request(&input.to_string()).unwrap(), matched);
    }
}
