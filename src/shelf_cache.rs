//! On-device shelf index. Persist public labels separately from replaceable
//! image bytes. Neither table stores URLs, credentials, file names or paths.
use crate::{Catalog, facts::valid_id, title_matches::eligible};
use rusqlite::{Error, OptionalExtension, Result, params};
use serde::Serialize;
use std::path::PathBuf;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS shelf_matches(
    video INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    imdb TEXT NOT NULL, genres TEXT NOT NULL, year TEXT NOT NULL, released TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS shelf_by_title ON shelf_matches(imdb);
CREATE TABLE IF NOT EXISTS shelf_images(
    imdb TEXT NOT NULL, role TEXT NOT NULL, data BLOB NOT NULL,
    UNIQUE(imdb,role)
);
CREATE TRIGGER IF NOT EXISTS clear_replaced_shelf
    AFTER UPDATE OF name,title,series_key ON videos
    WHEN OLD.name IS NOT NEW.name OR OLD.title IS NOT NEW.title OR OLD.series_key IS NOT NEW.series_key
    BEGIN DELETE FROM shelf_matches WHERE video=NEW.id; END;
CREATE TRIGGER IF NOT EXISTS forget_last_shelf_image
    AFTER DELETE ON shelf_matches WHEN NOT EXISTS(SELECT 1 FROM shelf_matches WHERE imdb=OLD.imdb)
    BEGIN DELETE FROM shelf_images WHERE imdb=OLD.imdb; END;
CREATE TRIGGER IF NOT EXISTS forget_reassigned_shelf_image
    AFTER UPDATE OF imdb ON shelf_matches WHEN OLD.imdb<>NEW.imdb AND NOT EXISTS(SELECT 1 FROM shelf_matches WHERE imdb=OLD.imdb)
    BEGIN DELETE FROM shelf_images WHERE imdb=OLD.imdb; END;";

// A separate bound for artwork lets hundreds of classifications survive eviction.
const IMAGE_BUDGET: i64 = 48 * 1024 * 1024;
const IMAGE_LIMIT: usize = crate::facts::LIMIT;

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ShelfMatch {
    pub id: i64,
    pub imdb: String,
    pub genres: String,
    pub year: String,
    pub release_date: String,
    pub poster: bool,
}

fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() > IMAGE_LIMIT {
        return None;
    }
    crate::facts::complete_artwork_type(bytes)
}

fn category(text: &str) -> String {
    text.split([',', ';', '|', '/'])
        .map(str::trim)
        .filter(|name| {
            !name.is_empty()
                && name.chars().count() <= 40
                && !matches!(
                    name.to_ascii_lowercase().as_str(),
                    "n/a" | "unknown" | "none" | "local" | "null" | "undefined" | "not available"
                )
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || " &.'’-".contains(c))
        })
        .take(10)
        .collect::<Vec<_>>()
        .join(", ")
}

impl Catalog {
    /// Used only by a native artwork worker. No path is sent to the UI.
    pub fn shelf_database(&self) -> Option<PathBuf> {
        self.0
            .path()
            .filter(|s| !s.is_empty() && *s != ":memory:")
            .map(PathBuf::from)
    }
    pub fn remember_shelf(
        &self,
        id: i64,
        imdb: &str,
        genres: &str,
        year: &str,
        released: &str,
        full: bool,
    ) -> Result<()> {
        if !valid_id(imdb) {
            return Err(Error::InvalidQuery);
        }
        let names = category(&genres.replace("N/A", "").replace("n/a", ""));
        let year = year
            .get(..4)
            .filter(|s| s.bytes().all(|c| c.is_ascii_digit()))
            .unwrap_or("");
        let date = released
            .get(..10)
            .filter(|s| {
                s.bytes().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        c == b'-'
                    } else {
                        c.is_ascii_digit()
                    }
                })
            })
            .unwrap_or("");
        let tx = self.0.unchecked_transaction()?;
        let name: String = tx.query_row(
            "SELECT v.name FROM videos v LEFT JOIN title_matches t ON t.video=v.id
            WHERE v.id=?1 AND (t.imdb_id IS NULL OR t.imdb_id=?2)",
            params![id, imdb],
            |r| r.get(0),
        )?;
        if !eligible(id, &name) {
            return Err(Error::InvalidQuery);
        }
        // Search responses often lack genres or list them in a different order.
        // A late thumbnail response must not replace a complete title record.
        tx.execute("INSERT INTO shelf_matches(video,imdb,genres,year,released) VALUES(?1,?2,?3,?4,?5)
            ON CONFLICT(video) DO UPDATE SET
            imdb=excluded.imdb,
            genres=CASE WHEN imdb<>?2 OR (genres='' OR ?6) AND ?3<>'' THEN ?3 ELSE genres END,
            year=CASE WHEN imdb<>?2 OR ?4<>'' AND (year='' OR ?6) THEN ?4 ELSE year END,
            released=CASE WHEN imdb<>?2 OR ?5<>'' AND (released='' OR ?6) THEN ?5 ELSE released END
            WHERE imdb<>?2 OR (?3<>'' AND genres<>?3 AND (genres='' OR ?6))
                OR (?4<>'' AND year<>?4 AND (year='' OR ?6)) OR (?5<>'' AND released<>?5 AND (released='' OR ?6))",
            params![id,imdb,names,year,date,full])?;
        tx.commit()
    }

    pub fn shelf_matches(&self) -> Result<Vec<ShelfMatch>> {
        let mut q = self.0.prepare_cached(
            "SELECT s.video,s.imdb,s.genres,s.year,s.released,
            EXISTS(SELECT 1 FROM shelf_images i WHERE i.imdb=s.imdb AND i.role='poster')
            FROM shelf_matches s LEFT JOIN title_matches t ON t.video=s.video
            WHERE t.imdb_id IS NULL OR t.imdb_id=s.imdb",
        )?;
        q.query_map([], |r| {
            Ok(ShelfMatch {
                id: r.get(0)?,
                imdb: r.get(1)?,
                genres: r.get(2)?,
                year: r.get(3)?,
                release_date: r.get(4)?,
                poster: r.get(5)?,
            })
        })?
        .collect()
    }

    pub fn shelf_image(&self, id: i64, role: &str) -> Option<(&'static str, Vec<u8>)> {
        if !matches!(role, "poster" | "backdrop" | "logo") {
            return None;
        }
        let bytes:Vec<u8>=self.0.query_row("SELECT i.data FROM shelf_matches s
            JOIN shelf_images i ON i.imdb=s.imdb WHERE s.video=?1 AND i.role=?2 AND length(i.data) BETWEEN 1 AND ?3",
            params![id,role,IMAGE_LIMIT as i64],|r|r.get(0)).ok()?;
        Some((image_type(&bytes)?, bytes))
    }

    pub fn store_shelf_image(&self, id: i64, imdb: &str, role: &str, data: &[u8]) -> Result<()> {
        if !matches!(role, "poster" | "backdrop" | "logo")
            || image_type(data).is_none()
            || !valid_id(imdb)
        {
            return Err(Error::InvalidQuery);
        }
        let tx = self.0.unchecked_transaction()?;
        // A delayed response for a title removed or corrected mid-flight is ignored.
        if tx.execute(
            "INSERT INTO shelf_images(imdb,role,data)
            SELECT imdb,?3,?4 FROM shelf_matches WHERE video=?1 AND imdb=?2
            ON CONFLICT(imdb,role) DO UPDATE SET data=excluded.data
            WHERE shelf_images.data != excluded.data",
            params![id, imdb, role, data],
        )? > 0
        {
            let mut remaining: i64 = tx.query_row(
                "SELECT coalesce(sum(length(data)),0) FROM shelf_images",
                [],
                |r| r.get(0),
            )?;
            while remaining > IMAGE_BUDGET {
                // Prefer keeping the card grid over the larger hero artwork.
                let Some((row, size)) = tx
                    .query_row(
                        "SELECT rowid,length(data) FROM shelf_images
                    ORDER BY role='poster',rowid LIMIT 1",
                        [],
                        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
                    )
                    .optional()?
                else {
                    break;
                };
                tx.execute("DELETE FROM shelf_images WHERE rowid=?1", [row])?;
                remaining -= size;
            }
        }
        tx.commit()
    }
    pub fn clear_shelf_images(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM shelf_images", [])?;
        tx.execute("DELETE FROM stream_covers", [])?;
        tx.commit()
    }
    pub fn forget_shelves(&self) -> Result<()> {
        let tx = self.0.unchecked_transaction()?;
        tx.execute("DELETE FROM shelf_matches", [])?;
        tx.execute("DELETE FROM shelf_images", [])?;
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    const IMAGE: &[u8] = include_bytes!("../Ui/assets/open-player.png");
    const MATCH: &str = "tt1234567";
    fn video(name: &str) -> Source {
        Source {
            name: name.into(),
            location: format!("fixtures/{name}"),
        }
    }
    #[test]
    fn restart_preserves_cached_poster_genres_and_date_until_correction_or_removal() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.sqlite");
        let id = {
            let mut db = Catalog::open(&file).unwrap();
            let id = db.import(&[video("Rain 2023.mkv")]).unwrap()[0];
            db.remember_shelf(id, MATCH, "Adventure, Drama", "2023", "2023-11-03", true)
                .unwrap();
            db.store_shelf_image(id, MATCH, "poster", IMAGE).unwrap();
            db.remember_shelf(id, MATCH, "Drama", "2023", "", false)
                .unwrap();
            db.remember_shelf(id, MATCH, "", "", "", true).unwrap();
            db.progress(id, 30000, 99999, false).unwrap();
            id
        };
        let db = Catalog::open(&file).unwrap();
        let rows = db.shelf_matches().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].genres, "Adventure, Drama");
        assert_eq!(rows[0].release_date, "2023-11-03");
        assert!(rows[0].poster);
        assert_eq!(db.shelf_image(id, "poster").unwrap().1, IMAGE);
        db.set_metadata_id(id, Some("tt1111111")).unwrap();
        assert!(db.shelf_matches().unwrap().is_empty());
        assert!(
            db.remember_shelf(id, MATCH, "Adventure", "", "", true)
                .is_err()
        );
        db.store_shelf_image(id, MATCH, "poster", IMAGE).unwrap();
        assert!(db.shelf_image(id, "poster").is_none());
        db.remember_shelf(id, "tt1111111", "Thriller", "", "", true)
            .unwrap();
        db.forget(id).unwrap();
        assert!(db.shelf_matches().unwrap().is_empty());
    }

    #[test]
    fn interrupted_poster_is_replaced_without_losing_the_matching_title() {
        let mut db = Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let id = db.import(&[video("The Court.mkv")]).unwrap()[0];
        db.remember_shelf(id, MATCH, "Drama", "2021", "", false)
            .unwrap();
        let truncated = &IMAGE[..IMAGE.len() - 10];
        db.0.execute(
            "INSERT INTO shelf_images(imdb,role,data) VALUES(?1,'poster',?2)",
            params![MATCH, truncated],
        )
        .unwrap();
        assert!(db.shelf_image(id, "poster").is_none());
        assert!(
            db.store_shelf_image(id, MATCH, "poster", truncated)
                .is_err()
        );
        db.store_shelf_image(id, MATCH, "poster", IMAGE).unwrap();
        assert_eq!(db.shelf_image(id, "poster").unwrap().1, IMAGE);
        assert_eq!(db.shelf_matches().unwrap()[0].genres, "Drama");
    }

    #[test]
    fn series_shares_bytes_and_clearing_art_keeps_categories() {
        let mut db = Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let ids = db
            .import(&[video("Coast S01E01.mkv"), video("Coast S01E02.mkv")])
            .unwrap();
        for &id in &ids {
            db.remember_shelf(id, MATCH, "History, Drama", "", "", false)
                .unwrap();
        }
        let id = ids[0];
        assert!(db.store_shelf_image(id, MATCH, "face-0", IMAGE).is_err());
        assert!(
            db.store_shelf_image(id, MATCH, "poster", b"<html>")
                .is_err()
        );
        db.store_shelf_image(id, MATCH, "poster", IMAGE).unwrap();
        assert_eq!(db.shelf_image(ids[1], "poster").unwrap().1, IMAGE);
        db.clear_shelf_images().unwrap();
        assert!(db.shelf_image(id, "poster").is_none());
        assert_eq!(db.shelf_matches().unwrap().len(), 2);
        db.store_shelf_image(id, MATCH, "poster", IMAGE).unwrap();
        db.forget(id).unwrap();
        assert!(db.shelf_image(ids[1], "poster").is_some());
        db.forget_shelves().unwrap();
        assert!(db.shelf_image(ids[1], "poster").is_none());
        assert!(db.shelf_matches().unwrap().is_empty());
    }
}
