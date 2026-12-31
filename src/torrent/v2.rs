//! BEP 52. A v2 file is piece-aligned. Hash the actual last block, then pad
//! the tree with zero digests, never with bytes from the following file.
//! Magnet metadata omits the piece layers. Request one aligned group from a
//! peer and verify its entire path to the trusted file root before caching it.
use super::{bencode::Value, meta::label};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;

type Hash = [u8; 32];
const BLOCK: usize = 16384;
const GROUP: usize = 512;
const MAX_PIECES: usize = 262144;
const BAD: &str = "This v2 torrent has an invalid file tree or piece hashes.";
const LIMIT: &str = "This torrent exceeds the file or piece limit.";

pub(super) struct Layout {
    size: usize,
    pub files: Vec<File>,
    pub count: usize,
}
pub(super) struct File {
    pub path: Vec<String>,
    pub first: usize,
    pub len: u64,
    root: Hash,
    count: usize,
    layers: Vec<OnceLock<Vec<Hash>>>,
}
fn parent(left: Hash, right: Hash) -> Hash {
    Sha256::new()
        .chain_update(left)
        .chain_update(right)
        .finalize()
        .into()
}
fn reduce(hashes: &mut [Hash]) -> Hash {
    debug_assert!(hashes.len().is_power_of_two());
    let mut n = hashes.len();
    while n > 1 {
        n /= 2;
        for i in 0..n {
            hashes[i] = parent(hashes[2 * i], hashes[2 * i + 1]);
        }
    }
    hashes[0]
}
fn padding(layer: u32) -> Hash {
    (0..layer).fold([0; 32], |h, _| parent(h, h))
}
fn file_hash(data: &[u8], leaves: usize) -> Hash {
    let mut blocks = Vec::with_capacity(leaves);
    for block in data.chunks(BLOCK) {
        blocks.push(Sha256::digest(block).into());
    }
    blocks.resize(leaves, [0; 32]);
    reduce(&mut blocks)
}
impl Layout {
    pub fn parse(root: &Value<'_>, info: &Value<'_>, size: usize) -> Result<Self, &'static str> {
        if !size.is_power_of_two() || size < BLOCK {
            return Err(BAD);
        }
        let mut layout = Self {
            size,
            files: vec![],
            count: 0,
        };
        let layers = match root.get(b"piece layers") {
            Some(Value::Dict(_, items)) => Some(items),
            None => None,
            _ => return Err(BAD),
        };
        layout.walk(info.get(b"file tree").ok_or(BAD)?, &mut Vec::new())?;
        let mut needed = std::collections::HashSet::new();
        for file in &layout.files {
            if file.count <= 1 {
                continue;
            }
            needed.insert(file.root);
            if let Some(map) = layers {
                let raw = map
                    .get(file.root.as_slice())
                    .and_then(Value::bytes)
                    .ok_or(BAD)?;
                if raw.len() != file.count * 32 {
                    return Err(BAD);
                }
                let hashes = raw.as_chunks::<32>().0;
                let mut nodes = hashes.to_vec();
                nodes.resize(
                    file.count.next_power_of_two(),
                    padding((size / BLOCK).ilog2()),
                );
                if reduce(&mut nodes) != file.root {
                    return Err(BAD);
                }
                for (slot, chunk) in file.layers.iter().zip(hashes.chunks(GROUP)) {
                    slot.set(chunk.to_vec()).map_err(|_| BAD)?;
                }
            }
        }
        if layers.is_some_and(|v| v.len() != needed.len()) {
            return Err(BAD);
        }
        Ok(layout)
    }
    fn walk(&mut self, tree: &Value<'_>, path: &mut Vec<String>) -> Result<(), &'static str> {
        let Value::Dict(_, children) = tree else {
            return Err(BAD);
        };
        if children.is_empty() || path.len() > 18 {
            return Err(BAD);
        }
        if let Some(value) = children.get(b"".as_slice()) {
            if children.len() != 1 || path.is_empty() {
                return Err(BAD);
            }
            let attr = value
                .get(b"attr")
                .and_then(Value::bytes)
                .unwrap_or_default();
            if attr.contains(&b'l') {
                return Ok(());
            }
            let len = value.get(b"length").and_then(Value::uint).ok_or(BAD)?;
            if len == 0 {
                return Ok(());
            }
            let root: Hash = value
                .get(b"pieces root")
                .and_then(Value::bytes)
                .and_then(|v| v.try_into().ok())
                .ok_or(BAD)?;
            let count = usize::try_from(len.div_ceil(self.size as u64)).map_err(|_| LIMIT)?;
            if count > MAX_PIECES - self.count || self.files.len() >= 4096 {
                return Err(LIMIT);
            }
            self.files.push(File {
                first: self.count,
                len,
                path: path.clone(),
                count,
                root,
                layers: (0..count.div_ceil(GROUP))
                    .map(|_| OnceLock::new())
                    .collect(),
            });
            self.count += count;
        } else {
            for (name, subtree) in children {
                path.push(label(&Value::Bytes(name)).ok_or(BAD)?);
                self.walk(subtree, path)?;
                path.pop();
            }
        }
        Ok(())
    }
    // On hybrid torrents the two swarms must describe exactly the same
    // files. Every gap in the v1 byte stream must be explicit zero padding.
    pub fn matches_v1(&self, info: &Value<'_>) -> bool {
        if let Some(n) = info.get(b"length").and_then(Value::uint) {
            return self.files.len() == 1
                && self.files[0].len == n
                && self.files[0].path.len() == 1
                && info
                    .get(b"name.utf-8")
                    .or_else(|| info.get(b"name"))
                    .and_then(label)
                    .as_ref()
                    == self.files[0].path.first();
        }
        let Some(files) = info.get(b"files").and_then(Value::list) else {
            return false;
        };
        let mut offset = 0u64;
        let mut expected = self.files.iter();
        for entry in files {
            let Some(len) = entry.get(b"length").and_then(Value::uint) else {
                return false;
            };
            if len == 0 {
                continue;
            }
            let attr = entry
                .get(b"attr")
                .and_then(Value::bytes)
                .unwrap_or_default();
            if attr.contains(&b'p') {
                if len >= self.size as u64 || !(offset + len).is_multiple_of(self.size as u64) {
                    return false;
                }
            } else {
                let Some(file) = expected.next() else {
                    return false;
                };
                let Some(path) = entry
                    .get(b"path.utf-8")
                    .or_else(|| entry.get(b"path"))
                    .and_then(Value::list)
                else {
                    return false;
                };
                if file.first as u64 * self.size as u64 != offset
                    || file.len != len
                    || attr.contains(&b'l')
                    || file.path.len() != path.len()
                    || !path
                        .iter()
                        .zip(&file.path)
                        .all(|(v, name)| label(v).as_ref() == Some(name))
                {
                    return false;
                }
            }
            offset += len;
        }
        expected.next().is_none()
    }
    fn locate(&self, index: u32) -> Option<(&File, usize)> {
        let i = index as usize;
        let f = self
            .files
            .get(self.files.partition_point(|f| f.first + f.count <= i))?;
        Some((f, i.checked_sub(f.first)?))
    }
    pub fn length(&self, index: u32) -> usize {
        self.locate(index).map_or(0, |(f, i)| {
            (f.len - i as u64 * self.size as u64).min(self.size as u64) as usize
        })
    }
    pub fn verify(&self, index: u32, bytes: &[u8]) -> bool {
        let Some((f, i)) = self.locate(index) else {
            return false;
        };
        if bytes.len() != self.length(index) || bytes.is_empty() {
            return false;
        }
        if f.count == 1 {
            file_hash(bytes, bytes.len().div_ceil(BLOCK).next_power_of_two()) == f.root
        } else {
            f.layers[i / GROUP]
                .get()
                .and_then(|v| v.get(i % GROUP))
                .is_some_and(|digest| *digest == file_hash(bytes, self.size / BLOCK))
        }
    }
    pub fn request(&self, index: u32) -> Option<Request<'_>> {
        let (file, i) = self.locate(index)?;
        let layer = &file.layers[i / GROUP];
        if file.count == 1 || layer.get().is_some() {
            return None;
        }
        let width = file.count.next_power_of_two();
        let size = width.min(GROUP);
        let start = i / GROUP * GROUP;
        let mut header = [0u8; 48];
        header[..32].copy_from_slice(&file.root);
        header[32..36].copy_from_slice(&(self.size / BLOCK).ilog2().to_be_bytes());
        header[36..40].copy_from_slice(&(start as u32).to_be_bytes());
        header[40..44].copy_from_slice(&(size as u32).to_be_bytes());
        header[44..].copy_from_slice(&(width.ilog2() - 1).to_be_bytes());
        Some(Request {
            header,
            file,
            start,
            size,
            proof: (width / size).ilog2() as usize,
            layer,
        })
    }
}
pub(super) struct Request<'a> {
    pub header: [u8; 48],
    file: &'a File,
    start: usize,
    size: usize,
    proof: usize,
    layer: &'a OnceLock<Vec<Hash>>,
}
impl Request<'_> {
    pub fn accept(&self, reply: &[u8]) -> bool {
        if reply.len() != 48 + 32 * (self.size + self.proof) || !reply.starts_with(&self.header) {
            return false;
        }
        let hashes = reply[48..].as_chunks::<32>().0;
        let (chunk, proof) = hashes.split_at(self.size);
        let mut digest = reduce(&mut chunk.to_vec());
        let mut idx = self.start / self.size;
        for &sibling in proof {
            digest = if idx & 1 == 0 {
                parent(digest, sibling)
            } else {
                parent(sibling, digest)
            };
            idx >>= 1;
        }
        if digest != self.file.root {
            return false;
        }
        let n = (self.file.count - self.start).min(self.size);
        self.layer.get_or_init(|| chunk[..n].to_vec());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrent::Torrent;
    use sha1::Sha1;

    fn fixture(hybrid: bool, layers: bool) -> Vec<u8> {
        let content = vec![6; BLOCK + 127];
        let h1: Hash = Sha256::digest(&content[..BLOCK]).into();
        let h2: Hash = Sha256::digest(&content[BLOCK..]).into();
        let root = parent(h1, h2);
        let mut bytes = format!(
            "d4:infod9:file treed8:Film.mkvd0:d6:lengthi{}e11:pieces root32:",
            content.len()
        )
        .into_bytes();
        bytes.extend(root);
        bytes.extend(b"eee");
        if hybrid {
            bytes.extend(format!("6:lengthi{}e", content.len()).as_bytes());
        }
        bytes.extend(b"12:meta versioni2e4:name8:Film.mkv12:piece lengthi16384e");
        if hybrid {
            bytes.extend(b"6:pieces40:");
            for block in content.chunks(BLOCK) {
                bytes.extend(Sha1::digest(block));
            }
        }
        bytes.push(b'e');
        if layers {
            bytes.extend(b"12:piece layersd32:");
            bytes.extend(root);
            bytes.extend(b"64:");
            bytes.extend(h1);
            bytes.extend(h2);
            bytes.push(b'e');
        }
        bytes.push(b'e');
        bytes
    }

    #[test]
    fn hybrid_requires_matching_layout_and_both_digests() {
        for hybrid in [false, true] {
            let mut raw = fixture(hybrid, true);
            let t = Torrent::parse(&raw).unwrap();
            assert_eq!(t.alternative.is_some(), hybrid);
            assert_eq!(t.count(), 2);
            assert_eq!(t.length(1), 127);
            assert!(t.verify(0, &vec![6; BLOCK]) && t.verify(1, &[6; 127]));
            assert!(!t.verify(0, &vec![7; BLOCK]) && !t.verify(1, &[6; 126]));
            let mut extended = vec![6; 127];
            extended.push(0);
            assert!(!t.verify(1, &extended));
            assert!(!t.verify(u32::MAX, &[]));
            let tail = raw.len() - 4;
            raw[tail] ^= 1;
            assert!(Torrent::parse(&raw).is_err());
        }
        let mut raw = fixture(true, true);
        let ix = raw.windows(11).position(|s| s == b"6:pieces40:").unwrap() + 11;
        raw[ix] ^= 1;
        assert!(!Torrent::parse(&raw).unwrap().verify(0, &vec![6; BLOCK]));
        let mut raw = fixture(true, true);
        let name = raw.windows(8).position(|s| s == b"Film.mkv").unwrap();
        raw[name] = b'B';
        assert!(Torrent::parse(&raw).unwrap().alternative.is_none());
    }

    #[test]
    fn v2_metadata_never_trusts_unsigned_layers_or_truncated_replies() {
        let meta = Torrent::parse(&fixture(false, false)).unwrap();
        let layout = meta.v2.unwrap();
        let req = layout.request(1).unwrap();
        let mut reply = req.header.to_vec();
        reply.extend(Sha256::digest(vec![6; BLOCK]));
        assert!(!req.accept(&reply));
        reply.extend(Sha256::digest([6; 127]));
        reply[47] ^= 1;
        assert!(!req.accept(&reply));
        reply[47] ^= 1;
        reply[88] ^= 1;
        assert!(!req.accept(&reply));
        assert!(!layout.verify(1, &[6; 127]));
        reply[88] ^= 1;
        assert!(req.accept(&reply));
        assert!(layout.request(0).is_none());
        assert!(layout.verify(1, &[6; 127]));
    }

    #[test]
    fn non_power_of_two_file_verifies_second_group_with_left_sibling() {
        let mut layers = vec![[0; 32]; 1024];
        for h in &mut layers[..513] {
            *h = Sha256::digest(vec![4; BLOCK]).into();
        }
        let root = reduce(&mut layers.clone());
        let file = File {
            path: vec!["clip.mkv".into()],
            first: 0,
            len: (513 * BLOCK) as u64,
            root,
            count: 513,
            layers: vec![OnceLock::new(), OnceLock::new()],
        };
        let layout = Layout {
            files: vec![file],
            size: BLOCK,
            count: 513,
        };
        let req = layout.request(512).unwrap();
        let mut reply = req.header.to_vec();
        reply.extend(layers[512..].as_flattened());
        reply.extend(reduce(&mut layers[..512]));
        let last = reply.len() - 1;
        reply[last] ^= 1;
        assert!(!req.accept(&reply));
        reply[last] ^= 1;
        assert!(req.accept(&reply));
        assert!(layout.verify(512, &vec![4; BLOCK]));
        assert!(!layout.verify(0, &vec![4; BLOCK]));
    }
}
