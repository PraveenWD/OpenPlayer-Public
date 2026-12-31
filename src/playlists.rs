//! Ordered local playback. Only catalog identifiers cross the player boundary.
use crate::Catalog;
use rusqlite::{Error, Result, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

pub(crate) const MAX_NAMED: usize = 48;
pub(crate) const MAX_ITEMS: usize = 256;
pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS playlists (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        title TEXT NOT NULL COLLATE NOCASE UNIQUE,
        looping INTEGER NOT NULL DEFAULT 0 CHECK(looping IN (0,1))
    );
    INSERT OR IGNORE INTO playlists(id,title) VALUES (0, 'Play queue');
    CREATE TABLE IF NOT EXISTS playlist_videos (
        list INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
        video INTEGER NOT NULL REFERENCES videos(id) ON DELETE CASCADE,
        ordinal INTEGER NOT NULL,
        PRIMARY KEY (list,ordinal),
        UNIQUE (list,video)
    );
    CREATE INDEX IF NOT EXISTS playlists_by_video ON playlist_videos(video);";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Playlist {
    pub id: i64,
    pub title: String,
    pub looping: bool,
    pub ids: Vec<i64>,
}

impl Playlist {
    pub fn next(&self, current: i64) -> Option<i64> {
        let position = self.ids.iter().position(|id| *id == current)?;
        self.ids
            .get(position + 1)
            .copied()
            .or_else(|| self.looping.then(|| self.ids[0]))
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", deny_unknown_fields)]
pub enum Edit {
    Save {
        id: Option<i64>,
        title: String,
        looping: bool,
        ids: Vec<i64>,
    },
    Delete {
        id: i64,
    },
}

impl Catalog {
    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        let mut query = self.0.prepare(
            "SELECT p.id,p.title,p.looping,v.video
             FROM playlists p LEFT JOIN playlist_videos v ON v.list=p.id
             ORDER BY p.id,v.ordinal",
        )?;
        let mut rows = query.query([])?;
        let mut lists: Vec<Playlist> = Vec::new();
        while let Some(row) = rows.next()? {
            let id = row.get::<_, i64>(0)?;
            if lists.last().is_none_or(|v| v.id != id) {
                lists.push(Playlist {
                    id,
                    title: row.get(1)?,
                    looping: row.get(2)?,
                    ids: Vec::new(),
                });
            }
            if let Some(video) = row.get(3)? {
                lists.last_mut().unwrap().ids.push(video);
            }
        }
        Ok(lists)
    }

    // Rename, replace and reorder are atomic. A removed video or duplicate
    // entry rolls back the entire edit, including the old order and title.
    pub fn edit_playlist(&mut self, edit: Edit) -> Result<i64> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = match edit {
            Edit::Delete { id } => {
                if id <= 0 || tx.execute("DELETE FROM playlists WHERE id=?1", [id])? != 1 {
                    return Err(Error::InvalidQuery);
                }
                0
            }
            Edit::Save {
                id,
                title,
                looping,
                ids,
            } => {
                let title = title.trim();
                if title.is_empty()
                    || title.chars().count() > 60
                    || title.chars().any(char::is_control)
                    || ids.len() > MAX_ITEMS
                    || ids.iter().any(|id| *id <= 0)
                {
                    return Err(Error::InvalidQuery);
                }
                let target = if let Some(id) = id {
                    if id < 0
                        || (id == 0 && title != "Play queue")
                        || tx.execute(
                            "UPDATE playlists SET title=?2,looping=?3 WHERE id=?1",
                            params![id, title, looping],
                        )? != 1
                    {
                        return Err(Error::InvalidQuery);
                    }
                    tx.execute("DELETE FROM playlist_videos WHERE list=?1", [id])?;
                    id
                } else {
                    let count: i64 =
                        tx.query_row("SELECT count(*) FROM playlists WHERE id>0", [], |r| {
                            r.get(0)
                        })?;
                    if count >= MAX_NAMED as i64 {
                        return Err(Error::InvalidQuery);
                    }
                    tx.execute(
                        "INSERT INTO playlists(title,looping) VALUES(?1,?2)",
                        params![title, looping],
                    )?;
                    tx.last_insert_rowid()
                };
                let mut add =
                    tx.prepare("INSERT INTO playlist_videos(list,video,ordinal) VALUES(?1,?2,?3)")?;
                for (ordinal, id) in ids.into_iter().enumerate() {
                    add.execute(params![target, id, ordinal as i64])?;
                }
                target
            }
        };
        tx.commit()?;
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    fn edit(id: Option<i64>, title: &str, ids: &[i64]) -> Edit {
        Edit::Save {
            id,
            title: title.into(),
            looping: true,
            ids: ids.into(),
        }
    }
    #[test]
    fn ordered_lists_survive_restart_and_forgotten_items_never_return() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.sqlite");
        let mut db = Catalog::open(&file).unwrap();
        let ids = db
            .import(&["Lake.mp4", "Sky.mkv", "City.mp4"].map(|name| Source {
                name: name.into(),
                location: format!("local/{name}"),
            }))
            .unwrap();
        db.edit_playlist(edit(Some(0), "Play queue", &ids)).unwrap();
        let named = db
            .edit_playlist(edit(None, "  பிடித்தவை  ", &[ids[2], ids[1], ids[0]]))
            .unwrap();
        drop(db);
        let mut db = Catalog::open(&file).unwrap();
        let lists = db.playlists().unwrap();
        assert_eq!(lists.len(), 2);
        assert_eq!(lists[0].next(ids[2]), Some(ids[0]));
        assert_eq!(lists[0].next(777), None);
        assert_eq!(lists[1].title, "பிடித்தவை");
        assert_eq!(lists[1].next(ids[2]), Some(ids[1]));
        assert!(!serde_json::to_string(&lists).unwrap().contains("Lake"));
        db.forget(ids[1]).unwrap();
        let lists = db.playlists().unwrap();
        assert_eq!(lists[0].ids, [ids[0], ids[2]]);
        assert_eq!(lists[1].ids, [ids[2], ids[0]]);
        db.edit_playlist(Edit::Delete { id: named }).unwrap();
        assert_eq!(db.playlists().unwrap().len(), 1);
        assert_eq!(db.items().unwrap().len(), 2);
    }
    #[test]
    fn edits_are_bounded_and_invalid_replacements_roll_back() {
        let mut db = Catalog::open(std::path::Path::new(":memory:")).unwrap();
        let id = db
            .import(&[Source {
                location: "local".into(),
                name: "Sky.mp4".into(),
            }])
            .unwrap()[0];
        let list = db.edit_playlist(edit(None, "Morning", &[id])).unwrap();
        let snapshot = db.playlists().unwrap();
        for bad in [
            edit(Some(0), "Rename", &[]),
            Edit::Delete { id: 0 },
            edit(None, "morning", &[]),
            edit(Some(list), " \n", &[]),
            edit(Some(list), "a\nb", &[]),
            edit(None, &"z".repeat(61), &[]),
            edit(Some(list), "Night", &[id, id]),
            edit(Some(list), "Night", &[id, 100]),
            edit(Some(list), "Night", &[id; MAX_ITEMS + 1]),
            edit(Some(123), "Removed", &[]),
        ] {
            assert!(db.edit_playlist(bad).is_err());
            assert_eq!(db.playlists().unwrap(), snapshot);
        }
        db.edit_playlist(Edit::Save {
            id: Some(list),
            title: "Night".into(),
            looping: false,
            ids: vec![id],
        })
        .unwrap();
        assert_eq!(db.playlists().unwrap()[1].next(id), None);
        assert!(serde_json::from_str::<Edit>(r#"{"op":"delete","id":1,"path":"x"}"#).is_err());
    }
}
