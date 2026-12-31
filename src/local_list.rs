//! Explicit local playlist import. A playlist is data, never an engine input.
//! Its entries can only select regular media files beneath its own directory.
use crate::{
    Catalog, Source, is_audio, is_video,
    playlists::{Edit, MAX_ITEMS, MAX_NAMED},
};
use std::{
    collections::{BTreeMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

#[cfg(windows)]
pub mod refresh;
#[cfg(windows)]
pub mod sharing;

pub const EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls"];
const MAX_BYTES: u64 = 512 * 1024;
const MAX_LINES: usize = 2048;
const MAX_LINE_BYTES: usize = 4096;
const MAX_DEPTH: usize = 16;

pub fn accepts(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

#[derive(Debug)]
pub struct Imported {
    pub items: usize,
    pub skipped: usize,
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn entries(text: &str, pls: bool) -> io::Result<Vec<&str>> {
    let mut header = false;
    let mut ordered = BTreeMap::new();
    let mut tracks = Vec::new();
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if i >= MAX_LINES || raw.len() > MAX_LINE_BYTES || raw.contains('\0') {
            return Err(invalid());
        }
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // HLS manifests refer to segments, keys and potentially remote URLs.
        // Treat them as unsupported even if a segment has a video extension.
        if line
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("#EXT-X-"))
        {
            return Err(invalid());
        }
        if line.starts_with('#') || pls && line.starts_with(';') {
            continue;
        }
        if !pls {
            tracks.push(line);
        } else if !header {
            if !line.eq_ignore_ascii_case("[playlist]") {
                return Err(invalid());
            }
            header = true;
        } else {
            if line.starts_with('[') {
                return Err(invalid());
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            if !key.get(..4).is_some_and(|k| k.eq_ignore_ascii_case("file")) {
                continue;
            }
            let number = &key[4..];
            if !number.bytes().all(|b| b.is_ascii_digit()) {
                return Err(invalid());
            }
            let number = number.parse::<usize>().map_err(|_| invalid())?;
            if !(1..=MAX_ITEMS).contains(&number) || ordered.insert(number, value.trim()).is_some()
            {
                return Err(invalid());
            }
        }
        if ordered.len() + tracks.len() > MAX_ITEMS {
            return Err(invalid());
        }
    }
    if pls {
        tracks.extend(ordered.into_values());
    }
    Ok(tracks)
}

// Validate Windows names on every host so that a list cannot change meaning
// when it moves across platforms. Never decode URL escapes or expand variables.
fn valid_part(part: &str) -> bool {
    if part.is_empty()
        || part.ends_with(['.', ' '])
        || part.contains([':', '<', '>', '"', '|', '?', '*', '/', '\\'])
        || part.chars().any(char::is_control)
    {
        return false;
    }
    let stem = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return false;
    }
    !matches!(
        stem.strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT")),
        Some("0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
    )
}

fn relative_path(entry: &str) -> Option<PathBuf> {
    if entry.starts_with(['/', '\\']) || entry.ends_with('.') {
        return None;
    }
    let mut path = PathBuf::new();
    for (depth, part) in entry.split(['/', '\\']).enumerate() {
        if depth >= MAX_DEPTH {
            return None;
        }
        if part == "." {
            continue;
        }
        if !valid_part(part) {
            return None;
        }
        path.push(part);
    }
    (is_video(&path) || is_audio(&path)).then_some(path)
}

#[cfg(windows)]
fn local_drive(path: &Path) -> bool {
    use std::path::Prefix;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn QueryDosDeviceW(name: *const u16, target: *mut u16, capacity: u32) -> u32;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    // Inspect the local DOS mapping before any filesystem calls. A drive
    // letter may resolve to a network redirector or a substituted directory.
    let name = [u16::from(letter), u16::from(b':'), 0];
    let mut buffer = [0_u16; 1024];
    // SAFETY: name is terminated, and capacity is the number of writable UTF-16 units.
    let count = unsafe { QueryDosDeviceW(name.as_ptr(), buffer.as_mut_ptr(), buffer.len() as u32) };
    if count == 0 {
        return false;
    }
    let end = buffer.iter().position(|&v| v == 0).unwrap_or(buffer.len());
    let mapping = String::from_utf16_lossy(&buffer[..end]).to_ascii_lowercase();
    [
        r"\device\harddiskvolume",
        r"\device\cdrom",
        r"\device\ramdisk",
        r"\device\floppy",
    ]
    .iter()
    .any(|&prefix| {
        mapping
            .strip_prefix(prefix)
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|v| v.is_ascii_digit()))
    })
}

fn check(metadata: &fs::Metadata, directory: bool) -> io::Result<()> {
    if !(if directory {
        metadata.is_dir()
    } else {
        metadata.is_file()
    }) {
        return Err(invalid());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Exclude junctions, symlinks, mounted folders and offline placeholders.
        const REPARSE: u32 = 0x400;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_OPEN: u32 = 0x40000;
        const RECALL_ON_DATA: u32 = 0x400000;
        if metadata.file_attributes() & (REPARSE | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA) != 0 {
            return Err(invalid());
        }
    }
    Ok(())
}

fn checked_open(path: &Path, directory: bool, read: bool) -> io::Result<File> {
    check(&fs::symlink_metadata(path)?, directory)?;
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const BACKUP_SEMANTICS: u32 = 0x0200_0000;
        // Pin the component against deletion or replacement until resolution
        // finishes. Inspect links themselves even if the file just changed.
        options
            .custom_flags(OPEN_REPARSE_POINT | BACKUP_SEMANTICS)
            .share_mode(if read { 1 } else { 1 | 2 });
        if read {
            options.read(true);
        } else {
            options.access_mode(0);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = read;
        options.read(true);
    }
    let handle = options.open(path)?;
    check(&handle.metadata()?, directory)?;
    Ok(handle)
}

fn checked_directories(path: &Path, handles: &mut Vec<File>) -> io::Result<()> {
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        match part {
            Component::RootDir | Component::Prefix(_) => {}
            Component::Normal(name) if name.to_str().is_some_and(valid_part) => {
                handles.push(checked_open(&current, true, false)?);
            }
            _ => return Err(invalid()),
        }
    }
    Ok(())
}

fn media_file(base: &Path, root: &Path, entry: &str) -> io::Result<Source> {
    let relative = relative_path(entry).ok_or_else(invalid)?;
    let mut path = base.to_path_buf();
    let mut pins = Vec::new();
    for directory in relative.parent().ok_or_else(invalid)?.components() {
        path.push(directory);
        pins.push(checked_open(&path, true, false)?);
    }
    path.push(relative.file_name().ok_or_else(invalid)?);
    let _media = checked_open(&path, false, false)?;
    // Resolve the actual case and any short-name aliases once the chain is
    // pinned. Keep the same drive spelling used by normal Catalog imports.
    let canonical = path.canonicalize()?;
    let suffix = canonical.strip_prefix(root).map_err(|_| invalid())?;
    let path = base.join(suffix);
    if !is_video(&path) && !is_audio(&path) {
        return Err(invalid());
    }
    Ok(Source {
        name: path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or_else(invalid)?
            .into(),
        location: path.to_str().ok_or_else(invalid)?.into(),
    })
}

/// Only call this for a playlist explicitly chosen by the user. Invalid
/// references are skipped without handing the original document to a player.
pub fn import(catalog: &mut Catalog, path: &Path) -> io::Result<Imported> {
    if !path.is_absolute() || !accepts(path) {
        return Err(invalid());
    }
    #[cfg(windows)]
    if !local_drive(path) {
        return Err(invalid());
    }
    let base = path.parent().ok_or_else(invalid)?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(invalid)?;
    if !valid_part(file_name) {
        return Err(invalid());
    }
    let mut pins = Vec::new();
    checked_directories(base, &mut pins)?;
    let document = checked_open(path, false, true)?;
    if document.metadata()?.len() > MAX_BYTES {
        return Err(invalid());
    }
    let mut text = String::new();
    document.take(MAX_BYTES + 1).read_to_string(&mut text)?;
    if text.len() as u64 > MAX_BYTES {
        return Err(invalid());
    }
    let pls = path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("pls"));
    let entries = entries(&text, pls)?;
    let root = base.canonicalize()?;
    let mut seen = HashSet::new();
    let mut sources = Vec::new();
    let mut skipped = 0;
    for entry in entries {
        if let Ok(source) = media_file(base, &root, entry)
            && seen.insert(source.location.clone())
        {
            sources.push(source);
        } else {
            skipped += 1;
        }
    }
    if sources.is_empty() {
        return Err(invalid());
    }
    let lists = catalog.playlists().map_err(io::Error::other)?;
    if lists.iter().filter(|p| p.id > 0).count() >= MAX_NAMED {
        return Err(io::Error::other("Playlist limit reached"));
    }
    let ids = catalog.import(&sources).map_err(io::Error::other)?;
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    let stem = if stem.is_empty() { "Playlist" } else { stem };
    let mut title: String = stem.chars().take(60).collect();
    // Never overwrite an edited list or the play queue. Reopening the same
    // local file with the same members and order reuses the existing one.
    for n in 2..=MAX_NAMED + 2 {
        let Some(existing) = lists
            .iter()
            .find(|p| p.title.eq_ignore_ascii_case(title.trim()))
        else {
            break;
        };
        if existing.id > 0 && existing.ids == ids {
            return Ok(Imported {
                items: ids.len(),
                skipped,
            });
        }
        let suffix = format!(" ({n})");
        title = stem.chars().take(60 - suffix.len()).collect();
        title.push_str(&suffix);
    }
    let items = ids.len();
    catalog
        .edit_playlist(Edit::Save {
            id: None,
            title,
            looping: false,
            ids,
        })
        .map_err(io::Error::other)?;
    Ok(Imported { items, skipped })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> Catalog {
        Catalog::open(Path::new(":memory:")).unwrap()
    }

    #[test]
    fn local_list_unicode_and_crlf_preserve_order_and_existing_ids() {
        let temp = tempfile::tempdir().unwrap();
        let music = temp.path().join("Music");
        fs::create_dir(&music).unwrap();
        let song = music.join("மாலை FLAC.FLAC");
        let film = temp.path().join("Night.MkV");
        fs::write(&song, []).unwrap();
        fs::write(&film, []).unwrap();
        let mut catalog = db();
        let id = catalog
            .import(&[Source {
                name: "Night.MkV".into(),
                location: film.to_str().unwrap().into(),
            }])
            .unwrap()[0];
        catalog.progress(id, 4000, 90_000, false).unwrap();
        let file = temp.path().join("என் பாடல்கள்.M3U8");
        fs::write(&file, "\u{feff}#EXTM3U\r\n#EXTINF:0,Ignore supplied titles\r\n.\\Music\\மாலை FLAC.FLAC\r\nNight.MkV\r\n./Night.MkV\r\nmissing.mp3\r\n").unwrap();
        let result = import(&mut catalog, &file).unwrap();
        assert_eq!((result.items, result.skipped), (2, 2));
        let lists = catalog.playlists().unwrap();
        assert_eq!(lists.len(), 2);
        assert!(lists[0].ids.is_empty());
        assert_eq!(lists[1].title, "என் பாடல்கள்");
        assert_eq!(lists[1].ids[1], id);
        let items = catalog.items().unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items.iter().find(|v| v.id == id).unwrap().position, 4000);
        assert_eq!(
            items.iter().find(|v| v.id == lists[1].ids[0]).unwrap().name,
            "மாலை FLAC.FLAC"
        );
        import(&mut catalog, &file).unwrap();
        assert_eq!(catalog.playlists().unwrap(), lists);
        fs::write(&file, "Night.MkV\nMusic/மாலை FLAC.FLAC\n").unwrap();
        import(&mut catalog, &file).unwrap();
        let changed = catalog.playlists().unwrap();
        assert_eq!(changed[1], lists[1]);
        assert_eq!(changed[2].title, "என் பாடல்கள் (2)");
        assert_eq!(changed[2].ids, [id, lists[1].ids[0]]);
    }

    #[test]
    fn local_list_pls_uses_numeric_file_keys_without_trusting_metadata() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("Play queue.pLs");
        for name in ["One.MP3", "Two.AVI", "Ten.mp4"] {
            fs::write(temp.path().join(name), []).unwrap();
        }
        fs::write(&file, "\u{feff}; old player\n[PLAYLIST]\nFile10=Ten.mp4\nfile2 = Two.AVI\nFILE1=One.MP3\nTitle1=https://example.invalid/track.mp3\nLength1=124\nNumberOfEntries=3\nVersion=2\n").unwrap();
        let mut catalog = db();
        import(&mut catalog, &file).unwrap();
        let lists = catalog.playlists().unwrap();
        assert_eq!(lists[1].title, "Play queue (2)");
        let items = catalog.items().unwrap();
        let names: Vec<_> = lists[1]
            .ids
            .iter()
            .map(|id| {
                items
                    .iter()
                    .find(|item| item.id == *id)
                    .unwrap()
                    .name
                    .as_str()
            })
            .collect();
        assert_eq!(names, ["One.MP3", "Two.AVI", "Ten.mp4"]);
        for malformed in [
            "File1=One.MP3",
            "[playlist]\nFile1=One.MP3\nFile1=Two.AVI",
            "[playlist]\nFile257=One.MP3",
            "[playlist]\nFile0=One.MP3",
            "[playlist]\n[other]\nFile1=One.MP3",
        ] {
            fs::write(&file, malformed).unwrap();
            assert!(import(&mut catalog, &file).is_err());
        }
        assert_eq!(catalog.playlists().unwrap(), lists);
    }

    #[test]
    fn local_list_only_admits_relative_media_before_touching_disk() {
        for entry in [
            r"\\server\share\movie.mp4",
            r"\\?\UNC\server\movie.mp4",
            r"\\.\PhysicalDrive0\movie.mp4",
            r"\rooted.mp4",
            r"X:movie.mp4",
            r"D:\Movies\movie.mp4",
            "/etc/other.mp4",
            "//host/file.avi",
            "https://example.invalid/watch.mp4",
            "file:///C:/film.mkv",
            "file:movie.mp4",
            "rtsp://example.invalid/music.mp3",
            "av://lavfi:src.mp4",
            "../movie.mp4",
            r"films\..\movie.mp4",
            "films/.. /movie.mp4",
            "films/. /movie.mp4",
            "old./film.mp4",
            "movie.mkv:stream.mp4",
            "film.mp4::$DATA",
            "other:drive/film.mp4",
            "AUX.mp4",
            "con .mp3",
            "com1.mp3",
            "LPT².mp4",
            "NUL/video.mp4",
            "abc\u{0}def.mp3",
            "movie.mp4/.",
            "nested.m3u",
            "nested.m3u8",
            "nested.pls",
            "other.txt",
            "folder",
            "music/*.mp3",
            "",
        ] {
            assert!(relative_path(entry).is_none(), "Accepted {entry:?}");
        }
        assert!(relative_path(&format!("{}music.mp3", "a/".repeat(MAX_DEPTH))).is_none());
        assert!(relative_path("./film/Scene 1.mp4").is_some());
    }

    #[test]
    fn local_list_rejects_documents_segments_scans_and_oversized_input() {
        let temp = tempfile::tempdir().unwrap();
        let mut catalog = db();
        let file = temp.path().join("Night.M3u");
        fs::write(temp.path().join("film.ts"), []).unwrap();
        fs::create_dir(temp.path().join("folder.mp4")).unwrap();
        fs::write(temp.path().join("nested.pls"), "[playlist]\nFile1=film.ts").unwrap();
        for data in [
            b"folder.mp4\nnested.pls\n".to_vec(),
            b"#EXTM3U\n#EXT-X-TARGETDURATION:8\nfilm.ts\n".to_vec(),
            b"film.ts\n\xff".to_vec(),
            b"film.ts\n\x00".to_vec(),
            "film.ts\n".repeat(MAX_ITEMS + 1).into_bytes(),
            "#\n".repeat(MAX_LINES + 1).into_bytes(),
            vec![b'A'; MAX_LINE_BYTES + 1],
            vec![b' '; MAX_BYTES as usize + 1],
        ] {
            fs::write(&file, data).unwrap();
            assert!(import(&mut catalog, &file).is_err());
        }
        assert!(catalog.items().unwrap().is_empty());
        assert_eq!(catalog.playlists().unwrap().len(), 1);
        fs::write(&file, "film.ts\nnested.pls\nfolder.mp4\n").unwrap();
        let result = import(&mut catalog, &file).unwrap();
        assert_eq!((result.items, result.skipped), (1, 2));
    }

    #[test]
    #[cfg(any(unix, windows))]
    fn local_list_rejects_directory_links_in_entries_and_playlist_ancestors() {
        let temp = tempfile::tempdir().unwrap();
        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("movie.mp4"), []).unwrap();
        fs::write(outside.join("other.m3u"), "movie.mp4").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, temp.path().join("alias")).unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // A junction is available without developer-mode symlink rights.
            // Both names are fixed test fixtures, with no interpolated paths.
            let result = std::process::Command::new("cmd.exe")
                .current_dir(temp.path())
                .args(["/d", "/c", "mklink", "/J", "alias", "outside"])
                .creation_flags(0x0800_0000)
                .output()
                .unwrap();
            assert!(result.status.success());
        }
        assert!(temp.path().join("alias/movie.mp4").is_file());
        let mut catalog = db();
        let file = temp.path().join("Films.m3u");
        fs::write(&file, "alias/movie.mp4").unwrap();
        assert!(import(&mut catalog, &file).is_err());
        assert!(import(&mut catalog, &temp.path().join("alias/other.m3u")).is_err());
        assert!(catalog.items().unwrap().is_empty());
    }
}
