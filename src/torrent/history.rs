//! The catalog stores a display name, never a playable URL or tracker list.
//! A platform-protected blob is shared by all selected files of one source.
use super::{MAX_BYTES, Torrent, links::Direct};
use crate::{Catalog, Source, parse_name};
use rusqlite::{Result, TransactionBehavior, params};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS stream_sources(
    tag TEXT PRIMARY KEY, sealed BLOB NOT NULL
);
CREATE TABLE IF NOT EXISTS stream_entries(
    video INTEGER PRIMARY KEY REFERENCES videos(id) ON DELETE CASCADE,
    source TEXT NOT NULL REFERENCES stream_sources(tag), slot INTEGER NOT NULL,
    info TEXT
);
CREATE TABLE IF NOT EXISTS stream_sizes(
    video INTEGER PRIMARY KEY REFERENCES stream_entries(video) ON DELETE CASCADE,
    bytes INTEGER NOT NULL CHECK(bytes > 0)
);
CREATE TABLE IF NOT EXISTS stream_covers(
    video INTEGER NOT NULL UNIQUE REFERENCES stream_entries(video) ON DELETE CASCADE,
    sealed BLOB NOT NULL
);
CREATE INDEX IF NOT EXISTS stream_source_items ON stream_entries(source);
CREATE TRIGGER IF NOT EXISTS stream_last_reference AFTER DELETE ON stream_entries
BEGIN
    DELETE FROM stream_sources WHERE tag=old.source
        AND NOT EXISTS (SELECT 1 FROM stream_entries WHERE source=old.source);
END;";

// Only explicit x.pe hints from the user's magnet are retained inside the
// sealed source. Never persist discovered peers or a one-time permission.
const WITH_HINTS: &[u8; 4] = b"OPM1";
const POSTER_LIMIT: usize = 600 * 1024;
const COVER_PREFIX: &[u8; 5] = b"OPCV1";

impl Torrent {
    fn source_tag(&self) -> String {
        let mut hash = Sha256::new();
        if let Some(d) = &self.direct {
            hash.update(b"direct");
            hash.update(d.identity());
            hash.update(self.total.to_be_bytes());
        } else {
            hash.update(b"torrent");
            hash.update(self.hash);
        }
        data_encoding::HEXLOWER.encode(&hash.finalize())
    }

    fn source_bytes(&self) -> Option<Zeroizing<Vec<u8>>> {
        Some(Zeroizing::new(match &self.direct {
            Some(d) => d.saved(self.total, self.size)?,
            None if !self.sources.private && !self.sources.peers.is_empty() => {
                let mut envelope = WITH_HINTS.to_vec();
                for address in self.sources.peers.iter().take(16) {
                    let hint = address.to_string();
                    envelope.push(u8::try_from(hint.len()).ok()?);
                    envelope.extend_from_slice(hint.as_bytes());
                }
                envelope.push(0);
                envelope.extend_from_slice(&self.source);
                if envelope.len() > MAX_BYTES {
                    // Always preserve a valid large metainfo file.
                    self.source.clone()
                } else {
                    envelope
                }
            }
            None => self.source.clone(),
        }))
    }

    fn restored(bytes: &[u8]) -> Option<Self> {
        if bytes.is_empty() || bytes.len() > MAX_BYTES {
            return None;
        }
        if let Some(mut rest) = bytes.strip_prefix(WITH_HINTS) {
            let mut hints = Vec::new();
            loop {
                let (&len, tail) = rest.split_first()?;
                if len == 0 {
                    rest = tail;
                    break;
                }
                if len > 64 || hints.len() == 16 {
                    return None;
                }
                let (hint, next) = tail.split_at_checked(len as usize)?;
                let address = std::str::from_utf8(hint).ok()?.parse().ok()?;
                if !hints.contains(&address) {
                    hints.push(address);
                } else {
                    return None;
                }
                rest = next;
            }
            let mut meta = Self::parse(rest).ok()?;
            if meta.sources.private || hints.is_empty() {
                return None;
            }
            // Route filtering still applies when discovery consumes these.
            meta.sources.peers = hints;
            return Some(meta);
        }
        match bytes[0] {
            b'd' => Self::parse(bytes).ok(),
            b'[' => Direct::restore(bytes),
            _ => None,
        }
    }
}

impl Catalog {
    /// Insert a selected film or just the matching episodes of the selected
    /// series. Unrelated titles in a collection remain private until chosen.
    pub fn remember_stream(
        &mut self,
        meta: &Torrent,
        slot: u32,
        seal: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Result<i64> {
        let invalid = rusqlite::Error::InvalidQuery;
        let chosen = meta.movies.iter().find(|m| m.id == slot).ok_or(invalid)?;
        let (title, season, _) = parse_name(&chosen.name);
        let tag = meta.source_tag();
        let plain = meta.source_bytes().ok_or(rusqlite::Error::InvalidQuery)?;
        let sealed = seal(&plain)
            .filter(|v| !v.is_empty() && v.len() <= MAX_BYTES + 4096)
            .ok_or(rusqlite::Error::InvalidQuery)?;
        let mut inputs = Vec::new();
        let mut slots = Vec::new();
        for m in &meta.movies {
            let (other, s, e) = parse_name(&m.name);
            if m.id != slot
                && (season.is_none() || s.is_none() || title.to_lowercase() != other.to_lowercase())
            {
                continue;
            }
            let name = if let (Some(s), Some(e)) = (s, e) {
                format!("{other} S{s:02}E{e:02}.mkv")
            } else {
                format!("{other}.mkv")
            };
            inputs.push(Source {
                location: format!("opstream:{tag}:{}", m.id),
                name,
            });
            slots.push((m.id, m.bytes));
        }
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO stream_sources(tag,sealed) VALUES(?1,?2)
            ON CONFLICT(tag) DO UPDATE SET sealed=excluded.sealed",
            params![tag, sealed],
        )?;
        let ids = Self::import_rows(&tx, &inputs)?;
        let mut selected = None;
        for (video, (number, bytes)) in ids.into_iter().zip(slots) {
            tx.execute(
                "INSERT INTO stream_entries(video,source,slot) VALUES(?1,?2,?3)
                ON CONFLICT(video) DO UPDATE SET source=excluded.source,slot=excluded.slot",
                params![video, tag, number],
            )?;
            tx.execute(
                "INSERT INTO stream_sizes(video,bytes) VALUES(?1,?2)
                ON CONFLICT(video) DO UPDATE SET bytes=excluded.bytes",
                params![
                    video,
                    i64::try_from(bytes).map_err(|_| rusqlite::Error::InvalidQuery)?
                ],
            )?;
            if number == slot {
                selected = Some(video)
            }
        }
        let id = selected.ok_or(rusqlite::Error::InvalidQuery)?;
        tx.execute("UPDATE videos SET hidden=0 WHERE id=?1 OR series_key=(SELECT series_key FROM videos WHERE id=?1) AND location GLOB 'opstream:*'",[id])?;
        tx.execute(
            "UPDATE videos SET played=CAST(unixepoch('subsec')*1000 AS INTEGER) WHERE id=?1",
            [id],
        )?;
        tx.commit()?;
        Ok(id)
    }

    pub fn saved_stream(
        &self,
        id: i64,
        open: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Option<(Torrent, u32)> {
        let (tag, slot, protected): (String, u32, Vec<u8>) = self
            .0
            .query_row(
                "SELECT tag,slot,sealed FROM stream_sources JOIN stream_entries ON source=tag
           JOIN videos ON videos.id=video WHERE video=?1 AND location='opstream:'||tag||':'||slot
           AND length(sealed) BETWEEN 1 AND ?2",
                params![id, (MAX_BYTES + 4096) as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .ok()?;
        let plain = Zeroizing::new(open(&protected)?);
        let meta = Torrent::restored(&plain)?;
        if meta.source_tag() != tag {
            return None;
        }
        let movie = meta.movies.iter().find(|movie| movie.id == slot)?;
        // Older entries have no byte count. Populate it on the first verified
        // reopen, without decrypting an entire library at startup.
        let _ = self.0.execute(
            "INSERT OR IGNORE INTO stream_sizes(video,bytes) VALUES(?1,?2)",
            params![id, i64::try_from(movie.bytes).ok()?],
        );
        Some((meta, slot))
    }

    /// Store one reduced still per video. Its native source, slot and type
    /// are bound to the payload before using the device's protected storage.
    fn cover_identity(&self, id: i64) -> Option<Vec<u8>> {
        self.0
            .query_row(
                "SELECT source,slot FROM stream_entries WHERE video=?1 AND length(source)=64",
                [id],
                |row| {
                    let source: String = row.get(0)?;
                    let slot: u32 = row.get(1)?;
                    let mut tag = COVER_PREFIX.to_vec();
                    tag.extend_from_slice(source.as_bytes());
                    tag.extend_from_slice(&slot.to_be_bytes());
                    Ok(tag)
                },
            )
            .ok()
    }

    pub fn save_stream_cover(
        &self,
        id: i64,
        image: &[u8],
        seal: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Option<()> {
        if image.len() > POSTER_LIMIT || crate::facts::artwork_type(image).is_none() {
            return None;
        }
        let tag = self.cover_identity(id)?;
        let mut input = Zeroizing::new(tag.clone());
        input.extend_from_slice(image);
        let sealed = seal(&input).filter(|b| !b.is_empty() && b.len() <= POSTER_LIMIT + 4096)?;
        let tx = self.0.unchecked_transaction().ok()?;
        if self.cover_identity(id)? != tag {
            return None;
        }
        tx.execute(
            "INSERT OR REPLACE INTO stream_covers(video,sealed) VALUES(?1,?2)",
            params![id, sealed],
        )
        .ok()?;
        // Capped independently of public images. Keep the latest 48 captures.
        tx.execute("DELETE FROM stream_covers WHERE rowid IN (SELECT rowid FROM stream_covers ORDER BY rowid DESC LIMIT -1 OFFSET 48)",[]).ok()?;
        tx.commit().ok()
    }

    /// A series card can advance to an episode which has not yet played.
    /// Read its own image first, then a saved still from the same streamed show.
    /// Always authenticate the image against its original source and slot.
    pub fn stream_card(
        &self,
        id: i64,
        open: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Option<(&'static str, Vec<u8>)> {
        let poster: i64 = self.0.query_row(
            "SELECT video FROM stream_covers WHERE video=?1
             UNION ALL
             SELECT video FROM (
               SELECT c.video FROM videos requested
               JOIN stream_entries s ON s.video=requested.id
               JOIN stream_covers c ON c.video<>requested.id
               JOIN videos candidate ON candidate.id=c.video
               WHERE requested.id=?1 AND requested.episode IS NOT NULL
                 AND candidate.episode IS NOT NULL AND candidate.title=requested.title COLLATE NOCASE
               ORDER BY candidate.played DESC, c.rowid DESC LIMIT 1
             ) LIMIT 1",
            [id],
            |row| row.get(0),
        ).ok()?;
        self.stream_cover(poster, open)
    }

    pub fn stream_cover(
        &self,
        id: i64,
        open: impl FnOnce(&[u8]) -> Option<Vec<u8>>,
    ) -> Option<(&'static str, Vec<u8>)> {
        let tag = self.cover_identity(id)?;
        let sealed:Vec<u8>=self.0.query_row(
            "SELECT sealed FROM stream_covers WHERE video=?1 AND length(sealed) BETWEEN 1 AND ?2",
            params![id,(POSTER_LIMIT+4096) as i64],|row|row.get(0)).ok()?;
        let plain = Zeroizing::new(open(&sealed)?);
        let image = plain.strip_prefix(tag.as_slice())?;
        if image.len() > POSTER_LIMIT {
            return None;
        }
        Some((crate::facts::artwork_type(image)?, image.to_vec()))
    }

    /// Optional local cache of display labels gathered by the active decoder.
    /// Inspecting a title never contacts a content server or peer.
    pub fn stream_tracks(&self, id: i64, update: Option<&str>) -> Option<String> {
        if let Some(value) = update.filter(|v| !v.is_empty() && v.len() <= 128 * 1024) {
            self.0
                .execute(
                    "UPDATE stream_entries SET info=?2 WHERE video=?1",
                    params![id, value],
                )
                .ok()?;
        }
        self.0
            .query_row(
                "SELECT info FROM stream_entries WHERE video=?1",
                [id],
                |r| r.get(0),
            )
            .ok()
    }
}
