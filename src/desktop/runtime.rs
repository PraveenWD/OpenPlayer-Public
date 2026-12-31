//! Packaged Windows builds carry the two original shared libraries. Inflate
//! each one on its worker when first needed. Never load a DLL from a media
//! directory, the current working directory or a search of PATH.
use std::{env, path::PathBuf};

fn external(name: &str) -> Result<PathBuf, String> {
    let dir = env::var_os("OPEN_PLAYER_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(|| env::current_exe().ok()?.parent().map(ToOwned::to_owned));
    dir.filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            format!("The selected runtime is missing {name}. Use the packaged Windows app.")
        })
}

macro_rules! library {
    ($accessor:ident, $name:literal) => {
        pub(super) fn $accessor() -> Result<PathBuf, String> {
            // An explicit absolute path allows compatible replacements without
            // rebuilding the player. Unpackaged development runs use siblings.
            #[cfg(open_player_bundled)]
            if env::var_os("OPEN_PLAYER_RUNTIME_DIR").is_none() {
                static READY: std::sync::OnceLock<bundle::Verified> = std::sync::OnceLock::new();
                if let Some(file) = READY.get() {
                    return Ok(file.path.clone());
                }
                let root = super::data_directory().map_err(|_| "Local app storage unavailable.")?;
                let file = bundle::prepare(
                    &root.join("Runtime"),
                    $name,
                    include_str!(concat!(env!("OPEN_PLAYER_BUNDLE_DIR"), "/", $name, ".sha256")),
                    include_bytes!(concat!(env!("OPEN_PLAYER_BUNDLE_DIR"), "/", $name, ".deflate")),
                )
                .map_err(|_| "Couldn’t prepare playback. Check free space and access to local app storage.")?;
                return Ok(READY.get_or_init(|| file).path.clone());
            }
            external($name)
        }
    };
}
library!(playback, "libmpv-2.dll");
library!(metadata, "MediaInfo.dll");

#[cfg(any(open_player_bundled, test))]
mod bundle {
    use flate2::read::DeflateDecoder;
    use sha2::{Digest, Sha256};
    use std::{
        fs::{self, File},
        io::{self, Read},
        os::windows::fs::OpenOptionsExt,
        path::{Path, PathBuf},
    };

    pub(super) struct Verified {
        pub(super) path: PathBuf,
        // Keep a read-only handle without write/delete sharing until the
        // process exits, including the gap before LoadLibraryExW.
        _guard: File,
    }

    fn verify(path: &Path, expected: &str) -> io::Result<Verified> {
        let mut file = File::options().read(true).share_mode(1).open(path)?;
        let mut hash = Sha256::new();
        io::copy(&mut file, &mut hash)?;
        if format!("{:x}", hash.finalize()) != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        Ok(Verified {
            path: path.into(),
            _guard: file,
        })
    }

    pub(super) fn prepare(
        root: &Path,
        name: &str,
        expected: &str,
        compressed: &[u8],
    ) -> io::Result<Verified> {
        let folder = root.join(expected);
        let target = folder.join(name);
        if let Ok(file) = verify(&target, expected) {
            return Ok(file);
        }
        fs::create_dir_all(&folder)?;
        let mut pending = tempfile::NamedTempFile::new_in(&folder)?;
        let mut source = DeflateDecoder::new(compressed);
        let mut hash = Sha256::new();
        let mut chunk = [0; 64 * 1024];
        loop {
            let n = source.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            hash.update(&chunk[..n]);
            std::io::Write::write_all(&mut pending, &chunk[..n])?;
        }
        if format!("{:x}", hash.finalize()) != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Atomic on the same volume. A concurrent launch may already have
        // published and locked its own copy. Verify the winner in both cases.
        drop(pending.persist(&target));
        verify(&target, expected)
    }

    #[test]
    fn embedded_runtime_repairs_corruption_and_rejects_wrong_bytes() {
        use flate2::{Compression, write::DeflateEncoder};
        use std::io::Write;
        let root = tempfile::tempdir().unwrap();
        let data = b"sample runtime";
        let hash = format!("{:x}", Sha256::digest(data));
        let mut deflate = DeflateEncoder::new(Vec::new(), Compression::fast());
        deflate.write_all(data).unwrap();
        let bytes = deflate.finish().unwrap();
        let install = |payload: &[u8]| prepare(root.path(), "sample.dll", &hash, payload);
        let first = install(&bytes).unwrap();
        assert_eq!(fs::read(&first.path).unwrap(), data);
        assert!(fs::write(&first.path, b"bad").is_err());
        assert_eq!(install(&[]).unwrap().path, first.path);
        let path = first.path.clone();
        drop(first);
        fs::write(&path, b"damaged").unwrap();
        assert!(install(&[]).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"damaged");
        assert_eq!(fs::read(&install(&bytes).unwrap().path).unwrap(), data);
    }
}
