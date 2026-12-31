//! Optional per-playback rewind buffer. Only evicted verified chunks go to
//! the worker. No URLs, filenames, keys or plaintext media are written.
use chacha20poly1305::{KeyInit, Tag, XChaCha20Poly1305, XNonce, aead::AeadInOut};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};
use zeroize::Zeroizing;

const MAX_BYTES: usize = 128 * 1024 * 1024;
#[derive(Default)]
struct Index {
    pieces: HashSet<u32>,
    queued: usize,
}
type Known = Arc<Mutex<Index>>;
type Reply = mpsc::Sender<Option<Vec<u8>>>;

enum Job {
    Store(u32, Vec<u8>),
    Read(u32, Reply),
}

pub(super) struct Disk {
    queue: mpsc::Sender<Job>,
    backlog: usize,
    piece: usize,
    known: Known,
}

pub(super) struct Pending {
    reply: mpsc::Receiver<Option<Vec<u8>>>,
}

impl Pending {
    // The caller releases the playback lock before waiting for disk I/O.
    pub fn load(self) -> Result<Option<Vec<u8>>, mpsc::RecvTimeoutError> {
        self.reply.recv_timeout(Duration::from_secs(2))
    }
}

impl Disk {
    pub fn new(folder: &Path, piece: usize) -> Option<Self> {
        Self::open(folder, piece, MAX_BYTES.checked_div(piece)?).ok()
    }

    fn open(folder: &Path, piece: usize, capacity: usize) -> io::Result<Self> {
        if piece == 0 || capacity == 0 || capacity > MAX_BYTES / piece || capacity > 8192 {
            return Err(super::bad());
        }
        let mut file = tempfile::tempfile_in(folder)?;
        let mut key = Zeroizing::new([0u8; 32]);
        getrandom::fill(&mut *key).map_err(|_| super::bad())?;
        let cipher = XChaCha20Poly1305::new((&*key).into());
        let known = Known::default();
        let index = known.clone();
        let backlog = (2 * 1024 * 1024 / piece).clamp(1, 8);
        let (queue, jobs) = mpsc::channel();
        thread::Builder::new()
            .name("stream-rewind".into())
            .spawn(move || {
                let mut slots = vec![None; capacity];
                let mut records = HashMap::<u32, Record>::new();
                let mut cursor = 0;
                for job in jobs {
                    match job {
                        Job::Store(number, mut bytes) => {
                            if let Ok(mut state) = index.lock() {
                                state.queued -= 1;
                            }
                            if let Some(old) = slots[cursor].take() {
                                records.remove(&old);
                                forget(&index, old);
                            }
                            let offset = (cursor * piece) as u64;
                            match Record::write(&mut file, &cipher, offset, number, &mut bytes) {
                                Ok(record) => {
                                    slots[cursor] = Some(number);
                                    records.insert(number, record);
                                    cursor = (cursor + 1) % capacity;
                                }
                                Err(_) => forget(&index, number),
                            }
                        }
                        Job::Read(number, reply) => {
                            let data = records
                                .get(&number)
                                .and_then(|r| r.read(&mut file, &cipher, number).ok());
                            if data.is_none() {
                                if let Some(record) = records.remove(&number) {
                                    slots[record.offset as usize / piece] = None;
                                }
                                forget(&index, number);
                            }
                            let _ = reply.send(data);
                        }
                    }
                }
            })?;
        Ok(Self {
            queue,
            known,
            backlog,
            piece,
        })
    }

    pub fn contains(&self, number: u32) -> bool {
        self.known
            .lock()
            .is_ok_and(|index| index.pieces.contains(&number))
    }

    pub fn store(&self, number: u32, data: Vec<u8>) {
        if data.is_empty() || data.len() > self.piece {
            return;
        }
        let Ok(mut state) = self.known.lock() else {
            return;
        };
        if state.queued < self.backlog && state.pieces.insert(number) {
            // Transfer ownership without copying or waiting on a slow drive.
            if self.queue.send(Job::Store(number, data)).is_ok() {
                state.queued += 1;
            } else {
                state.pieces.remove(&number);
            }
        }
    }

    pub fn read(&self, number: u32) -> Option<Pending> {
        if !self.contains(number) {
            return None;
        }
        let (tx, reply) = mpsc::channel();
        let _ = self.queue.send(Job::Read(number, tx));
        Some(Pending { reply })
    }
}

fn forget(index: &Known, number: u32) {
    if let Ok(mut known) = index.lock() {
        known.pieces.remove(&number);
    }
}

struct Record {
    offset: u64,
    len: usize,
    nonce: XNonce,
    tag: Tag,
}

impl Record {
    fn write(
        file: &mut File,
        cipher: &XChaCha20Poly1305,
        offset: u64,
        number: u32,
        bytes: &mut [u8],
    ) -> io::Result<Self> {
        let mut nonce = XNonce::default();
        getrandom::fill(&mut nonce).map_err(|_| super::bad())?;
        let tag = cipher
            .encrypt_inout_detached(&nonce, &number.to_be_bytes(), (&mut *bytes).into())
            .map_err(|_| super::bad())?;
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(bytes)?;
        Ok(Self {
            offset,
            len: bytes.len(),
            nonce,
            tag,
        })
    }

    fn read(
        &self,
        file: &mut File,
        cipher: &XChaCha20Poly1305,
        number: u32,
    ) -> io::Result<Vec<u8>> {
        let mut bytes = vec![0; self.len];
        file.seek(SeekFrom::Start(self.offset))?;
        file.read_exact(&mut bytes)?;
        cipher
            .decrypt_inout_detached(
                &self.nonce,
                &number.to_be_bytes(),
                bytes.as_mut_slice().into(),
                &self.tag,
            )
            .map_err(|_| super::bad())?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rewind_ring_retains_only_recent_chunks_and_a_short_tail() {
        let dir = tempfile::tempdir().unwrap();
        assert!(Disk::new(dir.path(), 0).is_none());
        assert!(Disk::new(dir.path(), MAX_BYTES + 1).is_none());
        let disk = Disk::open(dir.path(), 16_384, 2).unwrap();
        disk.store(0, vec![]);
        disk.store(1, vec![9; 16_385]);
        assert!(!disk.contains(0) && !disk.contains(1));
        for (number, len) in [(2, 16_384), (3, 16_384), (4, 75)] {
            let origin = vec![number as u8; len];
            disk.store(number, origin.clone());
            let restored = disk.read(number).unwrap().load().unwrap().unwrap();
            assert_eq!(restored, origin);
        }
        assert!(disk.read(2).is_none());
        assert_eq!(
            disk.read(3).unwrap().load().unwrap().unwrap(),
            vec![3; 16_384]
        );
        assert_eq!(disk.read(4).unwrap().load().unwrap().unwrap(), vec![4; 75]);
    }

    #[test]
    fn cached_video_is_private_and_belongs_to_one_piece() {
        let mut file = tempfile::tempfile().unwrap();
        let cipher = XChaCha20Poly1305::new((&[24; 32]).into());
        let clear = vec![88; 96];
        let rec = Record::write(&mut file, &cipher, 0, 3, &mut clear.clone()).unwrap();
        file.rewind().unwrap();
        let mut saved = vec![];
        file.read_to_end(&mut saved).unwrap();
        assert_ne!(saved, clear);
        assert_eq!(rec.read(&mut file, &cipher, 3).unwrap(), clear);
        assert!(rec.read(&mut file, &cipher, 4).is_err());
    }
}
