//! Read cover bytes from the library file itself. Skip video payloads and
//! unrelated attachments. No playback engine or external process is started.
use super::MAX;
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};
type Image = (&'static str, Vec<u8>);

struct Reader<R> {
    file: R,
    left: u16,
}

#[derive(Clone, Copy)]
struct Span {
    start: u64,
    end: u64,
}
impl Span {
    fn skip(self, n: u64) -> Option<Self> {
        let start = self.start.checked_add(n)?;
        (start <= self.end).then_some(Self {
            start,
            end: self.end,
        })
    }
}

impl<R: Read + Seek> Reader<R> {
    fn bytes<const N: usize>(&mut self, span: &mut Span) -> Option<[u8; N]> {
        *span = span.skip(N as u64)?;
        let mut bytes = [0; N];
        self.file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    // EBML IDs retain the length bit. Size fields discard it.
    fn vint(&mut self, span: &mut Span, id: bool) -> Option<u64> {
        let [first] = self.bytes(span)?;
        let count = first.leading_zeros();
        if count >= if id { 4 } else { 8 } {
            return None;
        }
        let mut number = u64::from(if id { first } else { first ^ (0x80 >> count) });
        for _ in 0..count {
            number = (number << 8) + u64::from(self.bytes::<1>(span)?[0]);
        }
        if !id && number == ((1u64 << (7 * (count + 1))) - 1) {
            return Some(u64::MAX);
        }
        Some(number)
    }

    fn next(&mut self, rest: &mut Span, mkv: bool) -> Option<(u64, Span)> {
        self.left = self.left.checked_sub(1)?;
        let mut body = *rest;
        self.file.seek(SeekFrom::Start(body.start)).ok()?;
        let (kind, end) = if mkv {
            let kind = self.vint(&mut body, true)?;
            let length = self.vint(&mut body, false)?;
            let end = if length == u64::MAX && kind == 0x18538067 {
                rest.end // Unknown segment size is legal for streaming MKVs.
            } else {
                body.start.checked_add(length)?
            };
            (kind, end)
        } else {
            let length = u32::from_be_bytes(self.bytes(&mut body)?);
            let kind = u32::from_be_bytes(self.bytes(&mut body)?);
            let end = match length {
                0 => rest.end,
                1 => rest
                    .start
                    .checked_add(u64::from_be_bytes(self.bytes(&mut body)?))?,
                size => rest.start.checked_add(u64::from(size))?,
            };
            (u64::from(kind), end)
        };
        if end < body.start || end > rest.end {
            return None;
        }
        rest.start = end;
        body.end = end;
        Some((kind, body))
    }

    fn find(&mut self, mut span: Span, key: u64, mkv: bool) -> Option<Span> {
        while span.start < span.end {
            let (kind, body) = self.next(&mut span, mkv)?;
            if kind == key {
                return Some(body);
            }
        }
        None
    }

    fn read(&mut self, span: Span, max: u64) -> Option<Vec<u8>> {
        let size = span.end.checked_sub(span.start)?;
        if size == 0 || size > max {
            return None;
        }
        self.file.seek(SeekFrom::Start(span.start)).ok()?;
        let mut data = vec![0; size as usize];
        self.file.read_exact(&mut data).ok()?;
        Some(data)
    }

    // Attachments usually precede the first Cluster. Some muxers append them
    // to the file instead. Follow a bounded SeekHead entry in that case,
    // without walking all the clusters in a long movie on every cache miss.
    fn attachments(&mut self, segment: Span) -> Option<Span> {
        const ATTACHMENTS: u64 = 0x1941a469;
        let mut top = segment;
        let mut index = None;
        while top.start < top.end {
            let (kind, body) = self.next(&mut top, true)?;
            match kind {
                ATTACHMENTS => return Some(body),
                0x114d9b74 => index = Some(body), // SeekHead
                0x1f43b675 => break,              // Cluster
                _ => {}
            }
        }
        let mut index = index?;
        while index.start < index.end {
            let (kind, entry) = self.next(&mut index, true)?;
            if kind != 0x4dbb {
                continue;
            }
            let id = self.find(entry, 0x53ab, true)?;
            if self.read(id, 4)? != (ATTACHMENTS as u32).to_be_bytes() {
                continue;
            }
            let pos = self.find(entry, 0x53ac, true)?;
            let offset = self
                .read(pos, 8)?
                .into_iter()
                .fold(0u64, |n, b| (n << 8) | u64::from(b));
            let mut at = segment.skip(offset)?;
            let (target, data) = self.next(&mut at, true)?;
            return (target == ATTACHMENTS).then_some(data);
        }
        None
    }

    fn mkv(&mut self, root: Span) -> Option<Span> {
        let segment = self.find(root, 0x18538067, true)?;
        let mut attachments = self.attachments(segment)?;
        let mut alternate = None;
        while attachments.start < attachments.end {
            let (kind, entry) = self.next(&mut attachments, true)?;
            if kind != 0x61a7 {
                continue;
            }
            let Some(name) = self
                .find(entry, 0x466e, true)
                .and_then(|s| self.read(s, 100))
            else {
                continue;
            };
            let Ok(name) = std::str::from_utf8(&name) else {
                continue;
            };
            let Some((stem, ext)) = name.rsplit_once('.') else {
                continue;
            };
            if !matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            ) {
                continue;
            }
            let Some(data) = self.find(entry, 0x465c, true) else {
                continue;
            };
            match stem.to_ascii_lowercase().as_str() {
                "cover" | "poster" | "front" => return Some(data),
                "small_cover" | "cover_land" | "small_cover_land" => alternate = Some(data),
                _ => {}
            }
        }
        alternate
    }

    fn mp4(&mut self, root: Span) -> Option<Span> {
        let mut at = root;
        for atom in [b"moov", b"udta", b"meta", b"ilst", b"covr", b"data"] {
            at = self.find(at, u64::from(u32::from_be_bytes(*atom)), false)?;
            if atom == b"meta" {
                at = at.skip(4)?
            }
        }
        at.skip(8) // image type and locale
    }

    fn extract(mut self, size: u64, mkv: bool) -> Option<Image> {
        let root = Span {
            start: 0,
            end: size,
        };
        let span = if mkv {
            self.mkv(root)?
        } else {
            self.mp4(root)?
        };
        let data = self.read(span, MAX)?;
        Some((open_player_core::facts::artwork_type(&data)?, data))
    }
}

pub(super) fn poster(path: &Path) -> Option<Image> {
    if !path.is_absolute() || path.to_string_lossy().starts_with(r"\\") {
        return None;
    }
    let mkv = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "mkv" | "webm" => true,
        "mp4" | "m4v" | "mov" => false,
        _ => return None,
    };
    let file = File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() {
        return None;
    }
    Reader {
        file: BufReader::new(file),
        left: 128,
    }
    .extract(meta.len(), mkv)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn extract(bytes: &[u8], mkv: bool) -> Option<Image> {
        Reader {
            file: Cursor::new(bytes),
            left: 128,
        }
        .extract(bytes.len() as u64, mkv)
    }
    fn ebml(id: &[u8], data: &[u8]) -> Vec<u8> {
        [id, &[128 + data.len() as u8], data].concat()
    }
    fn atom(key: &[u8; 4], data: &[u8]) -> Vec<u8> {
        [&((8 + data.len()) as u32).to_be_bytes()[..], key, data].concat()
    }
    const IMAGE: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x0a\0\0\0\x14";
    #[test]
    fn only_a_named_mkv_cover_is_displayed() {
        let build = |name: &[u8]| {
            let cover = [ebml(&[0x46, 0x6e], name), ebml(&[0x46, 0x5c], IMAGE)].concat();
            ebml(
                &[0x18, 0x53, 0x80, 0x67],
                &ebml(&[0x19, 0x41, 0xa4, 0x69], &ebml(&[0x61, 0xa7], &cover)),
            )
        };
        assert_eq!(extract(&build(b"cover.png"), true).unwrap().1, IMAGE);
        assert!(extract(&build(b"unrelated.png"), true).is_none());
        assert!(extract(&build(b"cover.png")[..10], true).is_none());
    }
    #[test]
    fn late_mkv_cover_uses_a_valid_index_without_scanning_video() {
        let cover = [
            ebml(&[0x46, 0x6e], b"cover.png"),
            ebml(&[0x46, 0x5c], IMAGE),
        ]
        .concat();
        let id = [0x19, 0x41, 0xa4, 0x69];
        let art = ebml(&id, &ebml(&[0x61, 0xa7], &cover));
        let index = |offset: u8| {
            let entry = [ebml(&[0x53, 0xab], &id), ebml(&[0x53, 0xac], &[offset])].concat();
            ebml(&[0x11, 0x4d, 0x9b, 0x74], &ebml(&[0x4d, 0xbb], &entry))
        };
        let video = ebml(&[0x1f, 0x43, 0xb6, 0x75], &[0; 20]);
        let build = |offset| {
            ebml(
                &[0x18, 0x53, 0x80, 0x67],
                &[index(offset), video.clone(), art.clone()].concat(),
            )
        };
        let offset = (index(0).len() + video.len()) as u8;
        assert_eq!(extract(&build(offset), true).unwrap().1, IMAGE);
        assert!(extract(&build(0), true).is_none());
        assert!(extract(&build(255), true).is_none());
    }

    #[test]
    fn mp4_cover_skips_media_and_bounds_nested_sizes() {
        let data = atom(b"data", &[&[0; 8][..], IMAGE].concat());
        let ilst = atom(b"ilst", &atom(b"covr", &data));
        let meta = atom(b"meta", &[&[0; 4][..], &ilst].concat());
        let file = [
            atom(b"mdat", &[0; 128]),
            atom(b"moov", &atom(b"udta", &meta)),
        ]
        .concat();
        assert_eq!(extract(&file, false).unwrap().1, IMAGE);
        for end in 0..file.len() {
            assert!(extract(&file[..end], false).is_none());
        }
        assert!(extract(b"\0\0\0\x01moov\xff\xff\xff\xff\xff\xff\xff\xff", false).is_none());
    }
    #[test]
    #[ignore = "requires OPEN_PLAYER_COVER_FIXTURES with local media containers"]
    fn real_embedded_posters() {
        let dir = std::path::PathBuf::from(std::env::var_os("OPEN_PLAYER_COVER_FIXTURES").unwrap());
        let original = std::fs::read(dir.join("cover.jpg")).unwrap();
        for name in ["sample.mp4", "sample.mkv"] {
            let (mime, data) = poster(&dir.join(name)).expect(name);
            assert_eq!(mime, "image/jpeg");
            assert!(data == original, "{name} poster changed");
        }
    }
}
