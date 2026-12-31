//! Explicit, local IMDb corrections. Each imported video owns its match.
//! The last episode's removal also removes the last copy for that show.
use crate::{Catalog, facts::valid_id, is_video, party::GUEST_ID};
use rusqlite::{Connection, Error, Result, params};
use std::{collections::HashMap, path::Path};

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS title_matches (
        video INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
        imdb_id TEXT NOT NULL CHECK (
            length(imdb_id) BETWEEN 9 AND 14 AND substr(imdb_id,1,2)='tt'
            AND substr(imdb_id,3) NOT GLOB '*[^0-9]*'
        )
    );
    CREATE TRIGGER IF NOT EXISTS clear_replaced_match
        AFTER UPDATE OF name,series_key ON videos
        WHEN OLD.name IS NOT NEW.name OR OLD.series_key IS NOT NEW.series_key
        BEGIN DELETE FROM title_matches WHERE video=NEW.id; END;";

const SAVE: &str = "
    INSERT INTO title_matches(video,imdb_id) VALUES(?1,?2)
    ON CONFLICT(video) DO UPDATE SET imdb_id=excluded.imdb_id
    WHERE title_matches.imdb_id<>excluded.imdb_id";

pub(crate) fn eligible(id: i64, name: &str) -> bool {
    id > 0 && id != GUEST_ID && is_video(Path::new(name))
}

impl Catalog {
    /// Choose or reset an IMDb match. Movies stay independent, even when
    /// their titles coincide. Episode edits cover all seasons atomically.
    pub fn set_metadata_id(&self, id: i64, value: Option<&str>) -> Result<()> {
        if id <= 0 || id == GUEST_ID || value.is_some_and(|v| !valid_id(v)) {
            return Err(Error::InvalidQuery);
        }
        let tx = self.0.unchecked_transaction()?;
        let (name, series): (String, Option<String>) = tx.query_row(
            "SELECT name,series_key FROM videos WHERE id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if !eligible(id, &name) {
            return Err(Error::InvalidQuery);
        }
        // A correction, including a reset to automatic, invalidates only
        // cached information for the affected movie or series.
        tx.execute(
            "DELETE FROM shelf_matches WHERE video=?1 OR video IN (
                SELECT id FROM videos WHERE series_key=?2
            )",
            params![id, series],
        )?;
        if let Some(value) = value {
            let mut save = tx.prepare(SAVE)?;
            save.execute(params![id, value])?;
            if let Some(key) = series {
                let mut episodes =
                    tx.prepare("SELECT id,name FROM videos WHERE series_key=?1 AND id<>?2")?;
                let mut rows = episodes.query(params![key, id])?;
                while let Some(row) = rows.next()? {
                    let episode: i64 = row.get(0)?;
                    if eligible(episode, &row.get::<_, String>(1)?) {
                        save.execute(params![episode, value])?;
                    }
                }
            }
        } else {
            tx.execute(
                "DELETE FROM title_matches WHERE video=?1 OR video IN (
                    SELECT id FROM videos WHERE series_key=?2
                )",
                params![id, series],
            )?;
        }
        tx.commit()
    }
}

/// Capture only corrected shows before an import can change group membership.
/// This keeps a rescan independent of the order of renamed and new episodes.
pub(crate) fn corrected_series(db: &Connection) -> Result<HashMap<String, String>> {
    // Keep the much smaller corrections table on the outside of the join.
    // Otherwise SQLite scans the series index on every single-file import,
    // even when the library has no manual matches.
    let mut query = db.prepare(
        "SELECT v.series_key,min(m.imdb_id) FROM title_matches m
         CROSS JOIN videos v ON v.id=m.video WHERE v.series_key IS NOT NULL
         GROUP BY v.series_key HAVING min(m.imdb_id)=max(m.imdb_id)",
    )?;
    let mut rows = query.query([])?;
    let mut series = HashMap::new();
    while let Some(row) = rows.next()? {
        let value: String = row.get(1)?;
        if valid_id(&value) {
            series.insert(row.get(0)?, value);
        }
    }
    Ok(series)
}

pub(crate) fn inherit(db: &Connection, id: i64, name: &str, value: &str) -> Result<()> {
    if eligible(id, name) {
        db.prepare_cached(SAVE)?.execute(params![id, value])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Item, Source};
    use std::path::Path;

    fn source(name: &str) -> Source {
        Source {
            name: name.into(),
            location: name.into(),
        }
    }

    fn item(db: &Catalog, id: i64) -> Item {
        db.items()
            .unwrap()
            .into_iter()
            .find(|v| v.id == id)
            .unwrap()
    }

    #[test]
    fn movie_corrections_are_independent_and_leave_the_catalog_unchanged() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let files = ["Twin.mp4", "Twin.mkv", "Twin.S01E01.mp4"].map(source);
        let ids = db.import(&files).unwrap();
        db.progress(ids[0], 5400, 55555, false).unwrap();
        db.set_bookmark(ids[0], 2500, true).unwrap();
        let before = serde_json::to_value(item(&db, ids[0])).unwrap();
        assert!(before.get("metadataId").is_none());
        db.set_metadata_id(ids[0], Some("tt1234567")).unwrap();
        assert_eq!(db.import(&files).unwrap(), ids);
        let movie = item(&db, ids[0]);
        assert_eq!(movie.lookup_title(), "tt1234567");
        let mut after = serde_json::to_value(movie).unwrap();
        assert_eq!(
            after.as_object_mut().unwrap().remove("metadataId").unwrap(),
            "tt1234567"
        );
        assert_eq!(before, after);
        assert_eq!(db.bookmarks(ids[0]).unwrap(), [2500]);
        for id in &ids[1..] {
            let v = item(&db, *id);
            assert_eq!(v.lookup_title(), v.title);
            assert!(v.metadata_id.is_none());
        }
        db.set_metadata_id(ids[0], None).unwrap();
        assert_eq!(before, serde_json::to_value(item(&db, ids[0])).unwrap());
    }

    #[test]
    fn corrections_follow_existing_and_future_episodes_and_reset_as_a_group() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("catalog.db");
        let mut db = Catalog::open(&path).unwrap();
        let files = [
            "Étoile.S01E01.mkv",
            "ÉTOILE.S02E03.mkv",
            "Étoile.mp4",
            "Other.S01E01.mkv",
        ]
        .map(source);
        let ids = db.import(&files).unwrap();
        db.set_scene(ids[0], Some(3333)).unwrap();
        db.progress(ids[1], 5000, 10000, false).unwrap();
        db.set_metadata_id(ids[0], Some("tt1234567")).unwrap();
        db.set_metadata_id(ids[1], Some("tt999999999999")).unwrap();
        drop(db);
        let mut db = Catalog::open(&path).unwrap();
        let late = db.import(&[source("étoile.S03E01.mp4")]).unwrap()[0];
        assert_eq!(db.import(&files).unwrap(), ids);
        for id in [ids[0], ids[1], late] {
            assert_eq!(item(&db, id).metadata_id.as_deref(), Some("tt999999999999"));
        }
        assert!(item(&db, ids[2]).metadata_id.is_none());
        assert!(item(&db, ids[3]).metadata_id.is_none());
        assert_eq!(db.scenes().unwrap().get(&ids[0]), Some(&3333));
        assert_eq!(item(&db, ids[1]).position, 5000);
        db.forget(ids[0]).unwrap();
        db.forget(ids[1]).unwrap();
        assert_eq!(item(&db, late).lookup_title(), "tt999999999999");
        let next = db.import(&[source("Étoile.S04E01.mp4")]).unwrap()[0];
        assert_eq!(item(&db, next).lookup_title(), "tt999999999999");
        db.set_metadata_id(next, None).unwrap();
        db.import(&files).unwrap();
        assert!(
            db.items()
                .unwrap()
                .iter()
                .all(|item| item.metadata_id.is_none())
        );
    }

    #[test]
    fn replacement_and_forget_do_not_leak_old_matches() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let ids = db
            .import(&["One.mp4", "Two.S01E01.mkv", "Three.S01E01.mkv"].map(source))
            .unwrap();
        for (id, value) in ids.iter().zip(["tt1000001", "tt2000002", "tt3000003"]) {
            db.set_metadata_id(*id, Some(value)).unwrap();
        }
        let new = [
            Source {
                location: "One.mp4".into(),
                name: "Different.mp4".into(),
            },
            Source {
                location: "Two.S01E01.mkv".into(),
                name: "Three.S01E02.mp4".into(),
            },
            Source {
                location: "Three.S01E01.mkv".into(),
                name: "Two.S02E03.mp4".into(),
            },
        ];
        assert_eq!(db.import(&new).unwrap(), ids);
        assert!(item(&db, ids[0]).metadata_id.is_none());
        assert_eq!(item(&db, ids[1]).lookup_title(), "tt3000003");
        assert_eq!(item(&db, ids[2]).lookup_title(), "tt2000002");
        for id in ids {
            db.forget(id).unwrap();
        }
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM title_matches", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        db.import(&new).unwrap();
        assert!(
            db.items()
                .unwrap()
                .iter()
                .all(|item| item.metadata_id.is_none())
        );
    }

    #[test]
    fn invalid_corrections_and_non_video_targets_are_rejected() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let ids = db
            .import(&["Movie.mp4", "Song.mp3", "Other.txt", "Film.S01E02.bin"].map(source))
            .unwrap();
        for id in [0, -1, GUEST_ID, 999, ids[1], ids[2], ids[3]] {
            assert!(db.set_metadata_id(id, Some("tt1234567")).is_err());
            assert!(db.set_metadata_id(id, None).is_err());
        }
        db.set_metadata_id(ids[0], Some("tt1234567")).unwrap();
        for value in [
            "",
            "tt123456",
            "tt1234567890123",
            "TT1234567",
            "tt０１２３４５６",
            "tt1234567/",
            "tt1234567 ",
            "tt1234567\0",
            "tt1234567?x=1",
            "https://example.org/title/tt1234567",
        ] {
            assert!(db.set_metadata_id(ids[0], Some(value)).is_err());
        }
        assert_eq!(item(&db, ids[0]).lookup_title(), "tt1234567");
        db.0.execute_batch(
            "PRAGMA ignore_check_constraints=ON; UPDATE title_matches SET imdb_id='../../invalid';",
        )
        .unwrap();
        assert_eq!(item(&db, ids[0]).lookup_title(), "Movie");
    }

    #[test]
    fn series_inheritance_skips_non_video_entries_and_recovers_after_a_rescan() {
        let mut db = Catalog::open(Path::new(":memory:")).unwrap();
        let ids = db
            .import(&["Show.S01E01.mp4", "Show.S01E02.bin"].map(source))
            .unwrap();
        db.set_metadata_id(ids[0], Some("tt1234567")).unwrap();
        let new = [
            Source {
                location: "Show.S01E01.mp4".into(),
                name: "Show.S01E01.m4v".into(),
            },
            source("Show.S01E03.srt"),
        ];
        let updated = db.import(&new).unwrap();
        assert_eq!(updated[0], ids[0]);
        assert_eq!(item(&db, ids[0]).lookup_title(), "tt1234567");
        assert!(item(&db, ids[1]).metadata_id.is_none());
        assert!(item(&db, updated[1]).metadata_id.is_none());
        db.forget(ids[0]).unwrap();
        let next = db.import(&[source("Show.S02E01.mkv")]).unwrap()[0];
        assert!(item(&db, next).metadata_id.is_none());
    }
}
