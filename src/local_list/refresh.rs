//! Read-only checks for files removed outside the app. Never infer deletion
//! from a failed open, a disconnected volume or a vanished parent directory.
use super::{checked_directories, local_drive, valid_part};
use crate::MissingEntry;
use std::{
    collections::{HashMap, HashSet},
    fs::{self, OpenOptions},
    io::ErrorKind,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Component, Path, PathBuf, Prefix},
};
use windows_sys::Win32::{
    Storage::FileSystem::GetDriveTypeW,
    System::{
        IO::DeviceIoControl,
        Ioctl::{IOCTL_STORAGE_GET_HOTPLUG_INFO, STORAGE_HOTPLUG_INFO},
    },
};

fn fixed_disk(letter: u8) -> bool {
    const DRIVE_FIXED: u32 = 3;
    let root = [letter as u16, 58, 92, 0];
    // SAFETY: The four units encode a drive root and a terminator.
    if unsafe { GetDriveTypeW(root.as_ptr()) } != DRIVE_FIXED {
        return false;
    }
    // A USB disk can also report DRIVE_FIXED. Query properties only, without
    // requesting read/write access to the contents of the volume.
    let Ok(volume) = OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .open(format!(r"\\.\{}:", letter as char))
    else {
        return false;
    };
    let mut info = STORAGE_HOTPLUG_INFO::default();
    let mut returned = 0;
    let size = size_of::<STORAGE_HOTPLUG_INFO>() as u32;
    // SAFETY: the volume handle is live and the output buffer is writable
    // for exactly size bytes. This synchronous property query takes no input.
    unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_GET_HOTPLUG_INFO,
            std::ptr::null(),
            0,
            (&raw mut info).cast(),
            size,
            &mut returned,
            std::ptr::null_mut(),
        ) != 0
            && returned >= size
            && !info.MediaRemovable
            && !info.MediaHotplug
            && !info.DeviceHotplug
    }
}

fn missing_leaves(folder: &Path, entries: Vec<MissingEntry>, out: &mut Vec<MissingEntry>) -> bool {
    let mut handles = Vec::new();
    if checked_directories(folder, &mut handles).is_err() {
        return false;
    }
    // One complete listing per parent, even for a series with hundreds of
    // episodes. If enumeration fails partway through, preserve the whole group.
    let Ok(listing) = fs::read_dir(folder) else {
        return false;
    };
    let Ok(names) = listing
        .map(|f| f.map(|e| e.file_name()))
        .collect::<Result<HashSet<_>, _>>()
    else {
        return false;
    };
    for entry in entries {
        let path = Path::new(&entry.location);
        // Check once more to handle case differences, short names and a file
        // restored while the folder was being enumerated.
        if path.file_name().is_some_and(|s| !names.contains(s))
            && fs::symlink_metadata(path).is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            out.push(entry)
        }
    }
    true
}

#[derive(Default)]
pub struct Report {
    pub missing: Vec<MissingEntry>,
    pub unavailable: bool,
}
pub fn check(snapshot: Vec<MissingEntry>) -> Report {
    let mut report = Report::default();
    let mut drives = HashMap::new();
    let mut folders = HashMap::<PathBuf, Vec<MissingEntry>>::new();
    for entry in snapshot {
        let path = Path::new(&entry.location);
        if let Some(Component::Prefix(prefix)) = path.components().next()
            && let Prefix::Disk(letter) = prefix.kind()
            && path.is_absolute()
            && path
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(valid_part)
            && let Some(folder) = path.parent()
            && *drives
                .entry(letter)
                .or_insert_with(|| local_drive(path) && fixed_disk(letter))
        {
            folders.entry(folder.to_owned()).or_default().push(entry);
        } else {
            report.unavailable = true;
        }
    }
    for (folder, entries) in folders {
        if !missing_leaves(&folder, entries, &mut report.missing) {
            report.unavailable = true;
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_checks_existing_directories_and_preserves_unavailable_ones() {
        let temp = tempfile::tempdir().unwrap();
        let entry = |id, leaf: &str| MissingEntry {
            id,
            location: temp.path().join(leaf).to_string_lossy().into_owned(),
        };
        fs::write(temp.path().join("film.mp4"), b"untouched").unwrap();
        let mut removed = vec![];
        assert!(missing_leaves(
            temp.path(),
            vec![entry(1, "film.mp4"), entry(2, "gone.mkv")],
            &mut removed
        ));
        assert!(!missing_leaves(
            &temp.path().join("absent"),
            vec![entry(3, "absent\\missing.mp4")],
            &mut removed
        ));
        assert_eq!(removed.iter().map(|i| i.id).collect::<Vec<_>>(), [2]);
        assert_eq!(
            fs::read(temp.path().join("film.mp4")).unwrap(),
            b"untouched"
        );
        let network = check(vec![MissingEntry {
            id: 4,
            location: r"\\offline\drive\film.mp4".into(),
        }]);
        assert!(network.unavailable && network.missing.is_empty());
    }
    #[test]
    #[ignore = "requires an internal Windows test volume"]
    fn live_fixed_volume_detects_deleted_title() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("deleted.mkv");
        fs::write(&path, b"test").unwrap();
        let snapshot = || {
            vec![MissingEntry {
                id: 42,
                location: path.to_string_lossy().into_owned(),
            }]
        };
        assert!(check(snapshot()).missing.is_empty());
        fs::remove_file(path.clone()).unwrap();
        let result = check(snapshot());
        assert!(!result.unavailable);
        assert_eq!(result.missing.len(), 1);
    }
}
