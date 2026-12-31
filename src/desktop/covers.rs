//! Bounded, regenerable library thumbnails. A cache hit still requires read
//! access to the movie. No seek frames, custom scenes, URLs or paths on disk.
mod embedded;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};

const MIB: u64 = 1024 * 1024;
const MAX: u64 = 8 * MIB;

// Embedded cover images can be JPEG or WebP. Preserve their compressed bytes
// and use the decoded header for the response type, even on a warm read.
fn cached_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() as u64 > MAX {
        return None;
    }
    open_player_core::facts::complete_artwork_type(bytes)
}

pub(super) fn key(root: &Path, id: i64, path: &Path, kind: &str, low: bool) -> Option<PathBuf> {
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return None;
    }
    let file = File::open(path).ok()?.metadata().ok()?;
    if !file.is_file() || file.len() == 0 {
        return None;
    }
    let mut hash = Sha256::new();
    // Old generated covers can contain flat opening frames. Let the normal
    // storage limit evict them and leave adjacent artwork untouched.
    hash.update(b"scene-selection-v3");
    hash.update(path.as_os_str().as_encoded_bytes());
    hash.update(file.len().to_le_bytes());
    hash.update(file.last_write_time().to_le_bytes());
    hash.update(file.creation_time().to_le_bytes());
    let id_hash = format!("{:x}", hash.finalize());
    let ext = if kind.starts_with("hero-") {
        "png"
    } else {
        "art"
    };
    Some(root.join(format!("{id}-{kind}{}-{}.{ext}", low as u8, &id_hash[..32])))
}

pub(super) fn read(file: &Path) -> Option<(&'static str, Vec<u8>)> {
    let metadata = file.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() > MAX {
        return None;
    }
    let image = File::open(file).ok()?;
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    (&image).take(MAX + 1).read_to_end(&mut bytes).ok()?;
    let mime = cached_type(&bytes)?;
    if metadata
        .modified()
        .ok()?
        .elapsed()
        .unwrap_or_default()
        .as_secs()
        > 3600
    {
        let _ = File::options()
            .write(true)
            .open(file)
            .and_then(|f| f.set_modified(SystemTime::now()));
    }
    Some((mime, bytes))
}

pub(super) fn save(file: &Path, bytes: &[u8], low: bool) -> io::Result<()> {
    if cached_type(bytes).is_none() {
        return Ok(());
    }
    let root = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(root)?;
    let mut tmp = tempfile::NamedTempFile::new_in(root)?;
    tmp.write_all(bytes)?;
    tmp.persist(file)?;
    trim(root, None, if low { 16 * MIB } else { 64 * MIB })
}

pub(super) fn clear(root: &Path, id: Option<i64>) {
    let _ = trim(root, id, 0);
}

fn trim(root: &Path, id: Option<i64>, budget: u64) -> io::Result<()> {
    let mut total = 0;
    let mut files = vec![];
    let prefix = id.map(|n| format!("{n}-")).unwrap_or_default();
    for entry in fs::read_dir(root)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(&prefix) || !(name.ends_with(".png") || name.ends_with(".art")) {
            continue;
        }
        let Ok(info) = entry.metadata() else { continue };
        if info.is_file() {
            files.push((info.last_write_time(), entry.path(), info.len()));
            total += info.len();
        }
    }
    let mut count = files.len();
    if total <= budget && count <= 192 {
        return Ok(());
    }
    files.sort_unstable();
    for (_, file, len) in files {
        if total <= budget && count <= 192 {
            break;
        }
        if fs::remove_file(file).is_ok() {
            total -= len;
            count -= 1;
        }
    }
    Ok(())
}

// A matching local poster or backdrop wins over a decoded frame. Only read
// bounded regular raster images whose base name matches the selected movie.
pub(super) fn adjacent(path: &Path, role: &str) -> Option<(&'static str, Vec<u8>)> {
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") || !path.is_file() {
        return None;
    }
    let stem = path.file_stem()?;
    let suffixes: &[&str] = match role {
        "poster" => &["-poster", ".poster", "-cover", ".cover", ""],
        "backdrop" => &["-fanart", "-backdrop", ".backdrop"],
        "logo" => &["-logo", ".logo"],
        _ => return None,
    };
    for suffix in suffixes {
        for ext in [".png", ".jpg", ".jpeg", ".webp"] {
            let mut name = stem.to_owned();
            name.push(suffix);
            name.push(ext);
            let candidate = path.with_file_name(name);
            let Ok(info) = candidate.symlink_metadata() else {
                continue;
            };
            if !info.is_file() || info.len() > MAX {
                continue;
            }
            let mut data = Vec::with_capacity(info.len() as usize);
            File::open(candidate)
                .ok()?
                .take(MAX + 1)
                .read_to_end(&mut data)
                .ok()?;
            if data.len() as u64 > MAX {
                continue;
            }
            if let Some(mime) = open_player_core::facts::artwork_type(&data) {
                return Some((mime, data));
            }
        }
    }
    None
}

pub(super) fn embedded_poster(path: &Path) -> Option<(&'static str, Vec<u8>)> {
    embedded::poster(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_cover_roundtrips_and_clears_with_generated_frames() {
        let temp = tempfile::tempdir().unwrap();
        let video = temp.path().join("Title.mkv");
        fs::write(&video, b"video").unwrap();
        let poster = key(temp.path(), 1, &video, "card-v3", false).unwrap();
        let frame = key(temp.path(), 1, &video, "hero-v2", false).unwrap();
        let jpg = crate::test_art::jpeg();
        save(&poster, &jpg[..jpg.len() - 2], false).unwrap();
        assert!(!poster.exists());
        save(&poster, &jpg, false).unwrap();
        let (mime, bytes) = read(&poster).unwrap();
        assert_eq!(mime, "image/jpeg");
        assert!(bytes == jpg.as_slice());
        save(
            &frame,
            include_bytes!("../../Ui/assets/open-player.png"),
            false,
        )
        .unwrap();
        assert!(frame.exists());
        clear(temp.path(), Some(1));
        assert!(!poster.exists() && !frame.exists() && video.exists());
    }

    #[test]
    fn cache_rechecks_source_and_honours_the_storage_limit() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("My film.mkv");
        let root = temp.path().join("art");
        fs::write(&file, b"a").unwrap();
        let key_for = |n| key(&root, n, &file, "card", false);
        let first = key_for(4).unwrap();
        let second = key_for(42).unwrap();
        let image = include_bytes!("../../Ui/assets/open-player.png");
        save(&first, image, false).unwrap();
        save(&second, image, false).unwrap();
        let (mime, bytes) = read(&first).unwrap();
        assert_eq!(mime, "image/png");
        assert_eq!(bytes, image.as_slice());
        clear(&root, Some(4));
        assert!(!first.exists() && second.exists());
        fs::write(&file, b"new file").unwrap();
        assert_ne!(key_for(42).unwrap(), second);
        assert!(adjacent(&file, "poster").is_none());
        fs::write(temp.path().join("My film-poster.png"), image).unwrap();
        assert_eq!(adjacent(&file, "poster").unwrap().0, "image/png");
        trim(&root, None, 1).unwrap();
        assert!(!second.exists());
        fs::remove_file(&file).unwrap();
        assert!(key_for(42).is_none() && adjacent(&file, "poster").is_none());
    }
}
