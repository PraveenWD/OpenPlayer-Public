//! Turn an explicitly picked local folder into a bounded set of read-only
//! handles. Files are never re-opened by name after the user reviews the list.
use super::{checked_directories, checked_open, local_drive, valid_part};
use crate::{is_audio, is_video, parse_name, party::ServerFile};
use std::{
    fs::{self, File},
    os::windows::{
        fs::{FileExt, MetadataExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
};

pub const LIMIT: usize = 128;
const SMALLER: &str = "Choose a smaller folder. You can share up to 128 files at a time.";
const INVALID: &str = "Choose a folder on a local drive.";
const EMPTY: &str = "No readable videos or audio files were found in this folder.";

pub struct Picked {
    pub name: String,
    pub files: Vec<ServerFile>,
    pub skipped: usize,
    pub root: PathBuf,
}

fn visible(name: &str) -> bool {
    !name.starts_with('.') && valid_part(name) &&
        !name.chars().any(|c| matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn single_link(file: &File) -> bool {
    let mut info = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
    // SAFETY: file is live for the call. Success initializes the whole struct.
    unsafe {
        GetFileInformationByHandle(file.as_raw_handle(), info.as_mut_ptr()) != 0
            && info.assume_init().nNumberOfLinks == 1
    }
}

// In particular a .ts source file must never become network media. A file
// extension alone also cannot identify e.g. an MP4 downloaded as an HTML page.
fn signature(file: &File) -> bool {
    let mut buf = [0u8; 4096];
    let Ok(n) = file.seek_read(&mut buf, 0) else {
        return false;
    };
    crate::party::media_signature(&buf[..n])
}

/// A file picker grants one handle only. Never scan its parent or expose
/// the source directory when the user chooses to share a single title.
pub fn pick_file(path: &Path) -> Result<Picked, &'static str> {
    const BAD: &str = "Choose a readable video or audio file on this device.";
    if !path.is_absolute() || !local_drive(path) || !(is_audio(path) || is_video(path)) {
        return Err(BAD);
    }
    let mut pinned = Vec::new();
    checked_directories(path.parent().ok_or(BAD)?, &mut pinned).map_err(|_| BAD)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| visible(n))
        .ok_or(BAD)?;
    let file = checked_open(path, false, true).map_err(|_| BAD)?;
    if !single_link(&file) || !signature(&file) {
        return Err(BAD);
    }
    let (mut title, season, episode) = parse_name(name);
    if let (Some(s), Some(e)) = (season, episode) {
        title = format!("{title} · S{s:02} E{e:02}")
    }
    Ok(Picked {
        name: "Selected file".to_string(),
        root: path.canonicalize().map_err(|_| BAD)?,
        skipped: 0,
        files: vec![ServerFile {
            file,
            folder: "Selected file".to_string(),
            title: title.chars().take(180).collect(),
            audio_only: is_audio(path),
        }],
    })
}

/// A thumbnail decoder requires a path. Derive it from a live read handle,
/// pin the parent directories, and verify the file identity before decoding.
/// No path supplied by a guest or the interface is ever accepted here.
pub fn preview<T>(file: &File, decode: impl FnOnce(&Path) -> Option<T>) -> Option<T> {
    use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
    let mut wide = vec![0u16; 32768];
    // SAFETY: the input handle is open and the path buffer stays writable.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            wide.as_mut_ptr(),
            wide.len() as u32,
            0,
        )
    } as usize;
    if len == 0 || len >= wide.len() {
        return None;
    }
    let raw = String::from_utf16(&wide[..len]).ok()?;
    let path = Path::new(raw.strip_prefix(r"\\?\")?);
    if !path.is_absolute() || !local_drive(path) || !is_video(path) {
        return None;
    }
    let mut guards = Vec::new();
    checked_directories(path.parent()?, &mut guards).ok()?;
    let other = checked_open(path, false, true).ok()?;
    fn identity(f: &File) -> Option<(u32, u32, u32)> {
        let mut buf = std::mem::MaybeUninit::<BY_HANDLE_FILE_INFORMATION>::uninit();
        // SAFETY: the open handle fills the struct only on success.
        let info = unsafe {
            if GetFileInformationByHandle(f.as_raw_handle(), buf.as_mut_ptr()) == 0 {
                return None;
            }
            buf.assume_init()
        };
        Some((
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
        ))
    }
    if identity(file)? != identity(&other)? || !single_link(&other) {
        return None;
    }
    decode(path)
}

struct Scan {
    remaining: usize,
    entries: usize,
    picked: Picked,
}
impl Scan {
    fn visit(&mut self, dir: &Path, depth: usize) -> Result<(), &'static str> {
        if depth > 16 {
            return Err("Too many subfolders. Pick a folder closer to your media.");
        }
        let entries = fs::read_dir(dir).map_err(|_| INVALID)?;
        for entry in entries {
            self.entries += 1;
            if self.entries > 16384 {
                return Err("This folder is too large to list. Choose a smaller media folder.");
            }
            let Ok(entry) = entry else {
                self.picked.skipped += 1;
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|s| visible(s)) else {
                continue;
            };
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                self.picked.skipped += 1;
                continue;
            };
            if meta.file_attributes() & (0x2 | 0x4 | 0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
                continue;
            }
            if meta.is_dir() {
                // Pin each component while walking. No junction or symlink can
                // redirect the scan out of the selected directory.
                let Ok(_guard) = checked_open(&path, true, false) else {
                    self.picked.skipped += 1;
                    continue;
                };
                self.visit(&path, depth + 1)?;
            } else if is_audio(&path) || is_video(&path) {
                let Ok(file) = checked_open(&path, false, true) else {
                    self.picked.skipped += 1;
                    continue;
                };
                if !single_link(&file) || !signature(&file) {
                    self.picked.skipped += 1;
                    continue;
                }
                if self.picked.files.len() >= self.remaining {
                    return Err(SMALLER);
                }
                let (mut title, season, episode) = parse_name(name);
                if let (Some(s), Some(e)) = (season, episode) {
                    title = format!("{title} · S{s:02} E{e:02}")
                }
                self.picked.files.push(ServerFile {
                    file,
                    folder: self.picked.name.clone(),
                    title: title.chars().take(180).collect(),
                    audio_only: is_audio(&path),
                });
            }
        }
        Ok(())
    }
}

pub fn pick(path: &Path, remaining: usize) -> Result<Picked, &'static str> {
    if remaining == 0 {
        return Err(SMALLER);
    }
    if !path.is_absolute() || !local_drive(path) {
        return Err(INVALID);
    }
    let mut pinned = Vec::new();
    checked_directories(path, &mut pinned).map_err(|_| INVALID)?;
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| visible(n))
        .ok_or(INVALID)?;
    let root = path.canonicalize().map_err(|_| INVALID)?;
    let mut scan = Scan {
        remaining: remaining.min(LIMIT),
        entries: 0,
        picked: Picked {
            name: name.chars().take(100).collect(),
            files: Vec::new(),
            skipped: 0,
            root,
        },
    };
    scan.visit(path, 0)?;
    if scan.picked.files.is_empty() {
        return Err(EMPTY);
    }
    scan.picked
        .files
        .sort_by_cached_key(|v| v.title.to_lowercase());
    Ok(scan.picked)
}

#[cfg(test)]
mod tests {
    use super::*;
    const MOVIE: &[u8] = b"\0\0\0\x20ftypisom\0\0\0\x01";
    #[test]
    fn file_choice_never_grants_siblings_or_discloses_parent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Ocean.2024.mp4");
        fs::write(&path, MOVIE).unwrap();
        fs::write(dir.path().join("Another.mp4"), MOVIE).unwrap();
        let chosen = pick_file(&path).unwrap();
        assert_eq!(chosen.files.len(), 1);
        assert_eq!(chosen.files[0].folder, "Selected file");
        assert_eq!(
            preview(&chosen.files[0].file, |p| Some(p.to_path_buf())).unwrap(),
            path
        );
        let trap = dir.path().join("Some.mp4");
        fs::write(&trap, b"hidden text").unwrap();
        assert!(pick_file(&trap).is_err());
    }
    #[test]
    fn local_server_shares_only_reviewed_media_and_never_sends_paths() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("Cinema");
        let season = dir.join("Season one");
        fs::create_dir_all(&season).unwrap();
        fs::write(season.join("Coast.S01E03.1080p.mp4"), MOVIE).unwrap();
        fs::write(dir.join("Music.wav"), b"RIFF\0\0\0\0WAVEdata").unwrap();
        fs::write(dir.join("unrelated.ts"), b"export const sample=false").unwrap();
        fs::write(dir.join("secret.mp4"), b"<!doctype html>plain text").unwrap();
        fs::write(dir.join("list.m3u"), b"https://example.invalid/private").unwrap();
        let other = temp.path().join("Outside.mp4");
        fs::write(&other, MOVIE).unwrap();
        fs::hard_link(&other, dir.join("Linked.mp4")).unwrap();
        let _ = std::os::windows::fs::symlink_file(&other, dir.join("More.mp4"));
        let chosen = pick(&dir, 128).unwrap();
        assert_eq!(chosen.files.len(), 2);
        assert_eq!(chosen.files[0].title, "Coast · S01 E03");
        assert!(chosen.files[1].audio_only);
        assert!(chosen.files.iter().all(|f| f.folder == "Cinema"));
        assert!(fs::write(season.join("Coast.S01E03.1080p.mp4"), b"new file").is_err());
        assert_eq!(pick(&dir, 1).err(), Some(SMALLER));
        drop(chosen);
        fs::write(season.join("Coast.S01E03.1080p.mp4"), b"new file").unwrap();
    }

    #[test]
    fn local_server_rejects_remote_roots_relative_and_unreviewed_files() {
        for s in [
            r"\\private.invalid\disk\media",
            r"C:\",
            r"media",
            r".\video",
            r"C:\a\..\private",
        ] {
            assert_eq!(pick(Path::new(s), 128).err(), Some(INVALID));
        }
        let temp = tempfile::tempdir().unwrap();
        let selected = temp.path().join("Selected");
        fs::create_dir(&selected).unwrap();
        fs::write(selected.join("movie.txt"), MOVIE).unwrap();
        assert_eq!(pick(&selected, 128).err(), Some(EMPTY));
    }
}
