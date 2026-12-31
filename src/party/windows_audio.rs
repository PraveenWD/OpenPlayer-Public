//! A Windows Cast can expose a seekable WAV without exposing the input file.
//! Media Foundation decodes only audio on demand. The existing Cast transport
//! keeps its normal byte-range, playback position, and room lifetime rules.
use std::{
    io::{self, Error, ErrorKind},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    sync::mpsc::{self, Sender, SyncSender},
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::{
                COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize,
                StructuredStorage::{PROPVARIANT, PropVariantClear, PropVariantToUInt64},
            },
            Variant::VT_I8,
        },
    },
    core::{GUID, PCWSTR},
};

const FIRST_AUDIO: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const MEDIA_SOURCE: u32 = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
const TICKS_PER_SECOND: u64 = 10_000_000;
const MAX_SAMPLE: usize = 4 * 1024 * 1024;

fn invalid() -> Error {
    Error::new(ErrorKind::InvalidData, "Unsupported audio source")
}
fn other(err: windows::core::Error) -> Error {
    Error::other(err)
}

struct MediaFoundation;
impl MediaFoundation {
    fn start() -> io::Result<Self> {
        // This object and the source reader live only on the dedicated MTA thread.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(other)?;
            if let Err(err) = MFStartup(MF_VERSION, 0) {
                CoUninitialize();
                return Err(other(err));
            }
        }
        Ok(Self)
    }
}
impl Drop for MediaFoundation {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}
struct Sample {
    offset: u64,
    bytes: Vec<u8>,
}
struct Reader {
    source: IMFSourceReader,
    rate: u32,
    frame_size: u32,
    header: Vec<u8>,
    size: u64,
    sample: Option<Sample>,
    next: u64,
    ended: bool,
}
impl Reader {
    fn open(path: &Path) -> io::Result<Self> {
        let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
        if wide[..wide.len() - 1].contains(&0) || !path.metadata()?.is_file() {
            return Err(invalid());
        }
        // The caller has already resolved the requested library ID to a local
        // path. No path, video bytes or original container metadata is served.
        let (source, format, duration) = unsafe {
            let source = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), None).map_err(other)?;
            source
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .map_err(other)?;
            let pcm = MFCreateMediaType().map_err(other)?;
            pcm.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
                .map_err(other)?;
            pcm.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
                .map_err(other)?;
            source
                .SetCurrentMediaType(FIRST_AUDIO, None, &pcm)
                .map_err(other)?;
            source
                .SetStreamSelection(FIRST_AUDIO, true)
                .map_err(other)?;
            let format = source.GetCurrentMediaType(FIRST_AUDIO).map_err(other)?;
            let mut duration = source
                .GetPresentationAttribute(MEDIA_SOURCE, &MF_PD_DURATION)
                .map_err(other)?;
            let result = PropVariantToUInt64(&duration);
            let _ = PropVariantClear(&mut duration);
            (source, format, result.map_err(other)?)
        };
        let get = |key| unsafe { format.GetUINT32(key).map_err(other) };
        let rate = get(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        let frame_size = get(&MF_MT_AUDIO_BLOCK_ALIGNMENT)?;
        let channels = get(&MF_MT_AUDIO_NUM_CHANNELS)?;
        let bits = get(&MF_MT_AUDIO_BITS_PER_SAMPLE)?;
        if !(8_000..=192_000).contains(&rate)
            || !(1..=8).contains(&channels)
            || !matches!(bits, 8 | 16 | 24 | 32)
            || frame_size != channels * bits / 8
        {
            return Err(invalid());
        }
        let mask = get(&MF_MT_AUDIO_CHANNEL_MASK).unwrap_or(0);
        let frames = duration.checked_mul(u64::from(rate)).ok_or_else(invalid)? / TICKS_PER_SECOND;
        let len = frames
            .checked_mul(u64::from(frame_size))
            .ok_or_else(invalid)?;
        let header = wav_header(rate, channels, bits, frame_size, mask, len)?;
        let size = header.len() as u64 + len + len % 2;
        let mut this = Self {
            source,
            rate,
            frame_size,
            header,
            size,
            sample: None,
            next: 0,
            ended: false,
        };
        this.decode()?;
        if this.sample.is_none() {
            return Err(invalid());
        }
        Ok(this)
    }

    fn decode(&mut self) -> io::Result<()> {
        while !self.ended {
            let (mut flags, mut timestamp, mut sample) = (0, 0i64, None);
            unsafe {
                self.source
                    .ReadSample(
                        FIRST_AUDIO,
                        0,
                        None,
                        Some(&mut flags),
                        Some(&mut timestamp),
                        Some(&mut sample),
                    )
                    .map_err(other)?;
            }
            if flags
                & ((MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) as u32)
                != 0
            {
                return Err(invalid());
            }
            self.ended = flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0;
            if let Some(sample) = sample {
                let bytes = unsafe {
                    let buffer = sample.ConvertToContiguousBuffer().map_err(other)?;
                    let (mut data, mut len) = (std::ptr::null_mut(), 0);
                    buffer
                        .Lock(&mut data, None, Some(&mut len))
                        .map_err(other)?;
                    let result = if len == 0 {
                        Ok(Vec::new())
                    } else if data.is_null()
                        || len as usize > MAX_SAMPLE
                        || len % self.frame_size != 0
                    {
                        Err(invalid())
                    } else {
                        Ok(std::slice::from_raw_parts(data, len as usize).to_vec())
                    };
                    buffer.Unlock().map_err(other)?;
                    result?
                };
                if bytes.is_empty() {
                    continue;
                }
                let offset = (timestamp.max(0) as u64)
                    .saturating_mul(u64::from(self.rate))
                    .saturating_add(TICKS_PER_SECOND / 2)
                    / TICKS_PER_SECOND
                    * u64::from(self.frame_size);
                self.sample = Some(Sample { offset, bytes });
                return Ok(());
            }
        }
        self.sample = None;
        Ok(())
    }

    fn read(&mut self, begin: u64, mut out: &mut [u8]) -> io::Result<()> {
        if begin.saturating_add(out.len() as u64) > self.size {
            return Err(invalid());
        }
        let header = self.header.len() as u64;
        let n = self
            .header
            .len()
            .saturating_sub(begin as usize)
            .min(out.len());
        if n > 0 {
            out[..n].copy_from_slice(&self.header[begin as usize..begin as usize + n]);
            out = &mut out[n..];
        }
        if out.is_empty() {
            return Ok(());
        }
        let mut at = (begin + n as u64) - header;
        let byte_rate = u64::from(self.rate * self.frame_size);
        // Source readers seek to a preceding key frame. Decode/discard up to
        // the requested audio position; ordinary forward reads keep the decoder.
        if at < self.next && self.sample.as_ref().is_none_or(|s| at < s.offset)
            || at > self.next.saturating_add(byte_rate)
        {
            let ticks = at / u64::from(self.frame_size) * TICKS_PER_SECOND / u64::from(self.rate);
            let mut position = PROPVARIANT::default();
            unsafe {
                let v = &mut position.Anonymous.Anonymous;
                v.vt = VT_I8;
                v.Anonymous.hVal = i64::try_from(ticks).map_err(|_| invalid())?;
                self.source
                    .SetCurrentPosition(&GUID::zeroed(), &position)
                    .map_err(other)?;
            }
            self.sample = None;
            self.ended = false;
        }
        let end = at + out.len() as u64;
        // WAV gaps are silence. In particular the movie can outlast its audio track.
        out.fill(if self.header[34] == 8 { 128 } else { 0 });
        let mut offset = 0;
        while at < end {
            let Some(sample) = &self.sample else {
                if self.ended {
                    break;
                }
                self.decode()?;
                continue;
            };
            let sample_end = sample.offset + sample.bytes.len() as u64;
            if sample_end <= at {
                self.decode()?;
                continue;
            }
            if sample.offset >= end {
                break;
            }
            let aligned = at.max(sample.offset);
            offset += (aligned - at) as usize;
            at = end.min(sample_end);
            let length = (at - aligned) as usize;
            let from = (aligned - sample.offset) as usize;
            out[offset..offset + length].copy_from_slice(&sample.bytes[from..from + length]);
            offset += length;
        }
        self.next = end;
        Ok(())
    }
}

fn wav_header(
    rate: u32,
    channels: u32,
    bits: u32,
    frame: u32,
    mask: u32,
    len: u64,
) -> io::Result<Vec<u8>> {
    let extended = channels > 2 || bits > 16;
    let fmt_bytes: u32 = if extended { 40 } else { 16 };
    let padded = len.checked_add(len % 2).ok_or_else(invalid)?;
    let riff = u32::try_from(u64::from(20 + fmt_bytes) + padded).map_err(|_| invalid())?;
    if len == 0 {
        return Err(invalid());
    }
    let mut wav = b"RIFF".to_vec();
    wav.extend(riff.to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(fmt_bytes.to_le_bytes());
    wav.extend((if extended { 0xfffeu16 } else { 1u16 }).to_le_bytes());
    wav.extend((channels as u16).to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend((rate * frame).to_le_bytes());
    wav.extend((frame as u16).to_le_bytes());
    wav.extend((bits as u16).to_le_bytes());
    if extended {
        wav.extend(22u16.to_le_bytes());
        wav.extend((bits as u16).to_le_bytes());
        wav.extend(mask.to_le_bytes());
        wav.extend([
            1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71,
        ]);
    }
    wav.extend(b"data");
    wav.extend((len as u32).to_le_bytes());
    Ok(wav)
}

struct Request {
    begin: u64,
    length: usize,
    done: SyncSender<io::Result<Vec<u8>>>,
}
pub(super) struct Audio {
    requests: Sender<Request>,
    pub size: u64,
}
impl Audio {
    pub(super) fn open(path: PathBuf) -> io::Result<Self> {
        let (requests, incoming) = mpsc::channel::<Request>();
        let (ready, info) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("cast-audio".into())
            .spawn(move || {
                let init = MediaFoundation::start()
                    .and_then(|mf| Reader::open(&path).map(|reader| (mf, reader)));
                let (_mf, mut reader) = match init {
                    Ok(state) => state,
                    Err(err) => {
                        let _ = ready.send(Err(err));
                        return;
                    }
                };
                if ready.send(Ok(reader.size)).is_err() {
                    return;
                }
                while let Ok(Request {
                    begin,
                    length,
                    done,
                }) = incoming.recv()
                {
                    let mut bytes = vec![0; length];
                    let result = reader.read(begin, &mut bytes).map(|()| bytes);
                    let _ = done.send(result);
                }
            })?;
        let size = info
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| Error::new(ErrorKind::TimedOut, "Opening Cast audio timed out"))??;
        Ok(Self { requests, size })
    }

    pub(super) fn read(&self, at: u64, out: &mut [u8]) -> io::Result<()> {
        let (done, completed) = mpsc::sync_channel(1);
        self.requests
            .send(Request {
                begin: at,
                length: out.len(),
                done,
            })
            .map_err(|_| Error::new(ErrorKind::BrokenPipe, "Cast audio is closed"))?;
        let bytes = completed
            .recv_timeout(Duration::from_secs(12))
            .map_err(|_| Error::new(ErrorKind::TimedOut, "Reading Cast audio timed out"))??;
        out.copy_from_slice(&bytes);
        Ok(())
    }
}
