//! Resolve only visible library covers. Explorer's thumbnail providers run
//! off the window thread and are never used to decode the video for playback.
use super::render::Pixels;
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::Gdi::*,
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{
            IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_INCACHEONLY,
            SIIGBF_THUMBNAILONLY,
        },
    },
    core::PCWSTR,
};

pub fn trim_bars(mut image: Pixels) -> Pixels {
    let (w, h) = (image.width as usize, image.height as usize);
    if h < 80 || w == 0 || image.bgra.len() != w * h * 4 {
        return image;
    }
    let dark = |y: usize| {
        (1..=16).all(|x| {
            let start = 4 * (y * w + x * w / 17);
            image.bgra[start..start + 3].iter().all(|v| *v < 32)
        })
    };
    let cap = h / 4;
    let top = (0..cap).take_while(|y| dark(*y)).count();
    let bottom = (0..cap).take_while(|y| dark(h - 1 - *y)).count();
    if top >= cap
        || bottom >= cap
        || top < h / 40
        || bottom < h / 40
        || top.abs_diff(bottom) > h / 36
        || (dark(h / 3) && dark(h / 2) && dark(h * 2 / 3))
    {
        return image;
    }
    image
        .bgra
        .copy_within((top * w * 4)..((h - bottom) * w * 4), 0);
    image.height = (h - top - bottom) as u32;
    image.bgra.truncate(image.height as usize * w * 4);
    image
}

// Keep this in sync with Android Covers.frameScore. Ignore the margins so
// black bars cannot turn a blank frame into an apparently high-contrast one.
// A title on a solid background can have a wide range but few midtones.
const GOOD: usize = 88;
pub(super) fn frame_score(image: &Pixels) -> usize {
    let (width, height) = (image.width as usize, image.height as usize);
    if width < 20 || height < 16 || image.bgra.len() != width * height * 4 {
        return 0;
    }
    let mut lum = [0u8; 160];
    let mut bins = [0usize; 16];
    let (mut across, mut down, mut lit) = (0usize, 0usize, 0usize);
    for i in 0..lum.len() {
        let x = (i % 16 + 2) * width / 19;
        let y = (i / 16 + 3) * height / 15;
        let at = 4 * (y * width + x);
        let bgr = &image.bgra[at..at + 3];
        let v = ((u16::from(bgr[0]) + 2 * u16::from(bgr[1]) + u16::from(bgr[2])) / 4) as u8;
        lum[i] = v;
        bins[usize::from(v / 16)] += 1;
        lit += usize::from((28..=228).contains(&v));
        across += usize::from(!i.is_multiple_of(16) && v.abs_diff(lum[i - 1]) >= 14);
        down += usize::from(i >= 16 && v.abs_diff(lum[i - 16]) >= 14);
    }
    lum.sort_unstable();
    let span = usize::from(lum[143] - lum[16]);
    let tones = bins.iter().filter(|&&n| n >= 3).count();
    if span < 24 || lit < 40 || tones < 3 || bins.iter().any(|&n| n >= 120) {
        return 0;
    }
    let mut score = span.min(100) / 2 + tones.min(10) * 3 + across.min(down).min(64);
    // Dense text on a pale certificate has plenty of edges. Keep it behind
    // normally exposed scenes even when the text gives it high contrast.
    if !(42..=170).contains(&lum[80]) {
        score /= 2;
    }
    score * lit.min(80) / 80
}

// Reuse the same decoder and retain at most one previous scaled image.
// A slow first read spends the retry budget. Never loop over a broken decoder.
pub(super) fn best_frame(
    low: bool,
    alternate: bool,
    mut frame: impl FnMut(u8) -> Option<Pixels>,
) -> Option<Pixels> {
    let start = Instant::now();
    let mut best = None;
    let mut score = 0;
    let positions = if alternate {
        [36, 54, 68]
    } else {
        [20, 43, 64]
    };
    for percent in positions.into_iter().take(if low { 2 } else { 3 }) {
        let Some(candidate) = frame(percent) else {
            break;
        };
        let quality = frame_score(&candidate);
        if quality > score {
            score = quality;
            best = Some(candidate);
        }
        if score >= GOOD || start.elapsed() >= Duration::from_millis(500) {
            break;
        }
    }
    best
}

pub fn card(path: &Path, low: bool, playing: &AtomicBool) -> Option<Pixels> {
    if open_player_core::is_audio(path) {
        return shell_image(path, playing.load(Ordering::Relaxed));
    }
    // An uncached shell request can decode a second time just to return the
    // opening logo. Try a cached image, then a timed scene from the film.
    let cached = shell_image(path, true);
    if cached.as_ref().is_some_and(|p| frame_score(p) >= GOOD) {
        return cached;
    }
    if playing.load(Ordering::Relaxed) {
        return cached.filter(|p| frame_score(p) > 0);
    }
    let kind = Frame::Poster {
        low,
        alternate: false,
        playing: Some(playing),
    };
    scaled_frame(path, if low { 352 } else { 480 }, kind).or_else(|| {
        if cached.is_some() || playing.load(Ordering::Relaxed) {
            None
        } else {
            read(path)
        }
    })
}

pub fn read(path: &Path) -> Option<Pixels> {
    shell_image(path, false).filter(|p| open_player_core::is_audio(path) || frame_score(p) >= GOOD)
}
fn shell_image(path: &Path, cached_only: bool) -> Option<Pixels> {
    let wide: Vec<_> = OsStr::new(path).encode_wide().chain(Some(0)).collect();
    // SAFETY: the worker initializes and releases COM on the same thread,
    // and destroys the HBITMAP returned by the shell after copying its rows.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let result = (|| {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            let bitmap = factory
                .GetImage(
                    SIZE { cx: 512, cy: 288 },
                    if cached_only {
                        SIIGBF_THUMBNAILONLY | SIIGBF_INCACHEONLY
                    } else {
                        SIIGBF_THUMBNAILONLY
                    },
                )
                .ok()?;
            let result = read_pixels(bitmap);
            let _ = DeleteObject(bitmap.into());
            result
        })();
        CoUninitialize();
        result
    }
}

fn read_pixels(bitmap: HBITMAP) -> Option<Pixels> {
    let mut data = BITMAP::default();
    // SAFETY: the shell returned a valid bitmap. Allocate a checked, top-down
    // 32-bit output buffer before asking GDI to convert the pixel format.
    unsafe {
        let bytes = size_of::<BITMAP>() as i32;
        if GetObjectW(bitmap.into(), bytes, Some((&raw mut data).cast())) != bytes {
            return None;
        }
        let (width, height) = (data.bmWidth as u32, data.bmHeight as u32);
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return None;
        }
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biHeight: -data.bmHeight,
                biWidth: data.bmWidth,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0; (width * height * 4) as usize];
        let dc = GetDC(None);
        if dc.0.is_null() {
            return None;
        }
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines != height as i32 {
            return None;
        }
        for alpha in bgra.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
        Some(Pixels {
            width,
            height,
            bgra,
        })
    }
}

/// Request a single keyframe on an MTA thread. File formats unsupported by
/// Windows fall back to a time label. This path never touches the playback clock.
pub fn keyframe(path: &Path, ms: i64) -> Option<Pixels> {
    scaled_frame(path, 256, Frame::Timed { ms, exact: false })
}

pub fn backdrop(path: &Path, low: bool) -> Option<Pixels> {
    scaled_frame(
        path,
        if low { 768 } else { 1280 },
        Frame::Poster {
            low,
            alternate: false,
            playing: None,
        },
    )
}

pub fn portrait(path: &Path, low: bool) -> Option<Pixels> {
    scaled_frame(
        path,
        if low { 768 } else { 1280 },
        Frame::Poster {
            low,
            alternate: true,
            playing: None,
        },
    )
}

/// A deliberately chosen still warrants frame precision. Scrubbing stays on
/// the cheaper nearest-keyframe path and never invokes this operation.
pub fn scene(path: &Path, ms: i64, low: bool) -> Option<Pixels> {
    scaled_frame(
        path,
        if low { 768 } else { 1440 },
        Frame::Timed { ms, exact: true },
    )
}

enum Frame<'a> {
    Timed {
        ms: i64,
        exact: bool,
    },
    Poster {
        low: bool,
        alternate: bool,
        playing: Option<&'a AtomicBool>,
    },
}

fn scaled_frame(path: &Path, bound: i32, kind: Frame<'_>) -> Option<Pixels> {
    use windows::{
        Foundation::TimeSpan,
        Graphics::Imaging::{
            BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, BitmapTransform,
            ColorManagementMode, ExifOrientationMode,
        },
        Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision},
        Storage::StorageFile,
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        core::{HSTRING, Result},
    };
    let read = || -> Result<Option<Pixels>> {
        let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
        let clip = MediaClip::CreateFromFileAsync(&file)?.join()?;
        let composition = MediaComposition::new()?;
        composition.Clips()?.Append(&clip)?;
        let length = clip.OriginalDuration()?.Duration.max(1);
        let props = clip.GetVideoEncodingProperties()?;
        let (w, h) = (props.Width()?, props.Height()?);
        if w == 0 || h == 0 {
            return Ok(None);
        }
        let scale = (bound as f64 / w.max(h) as f64).min(1.);
        let dx = (w as f64 * scale).round().max(1.) as i32;
        let dy = (h as f64 * scale).round().max(1.) as i32;
        let capture = |at: i64, exact: bool| -> Result<Option<Pixels>> {
            let when = TimeSpan {
                Duration: at.clamp(0, length - 1),
            };
            let stream = composition
                .GetThumbnailAsync(
                    when,
                    dx,
                    dy,
                    if exact {
                        VideoFramePrecision::NearestFrame
                    } else {
                        VideoFramePrecision::NearestKeyFrame
                    },
                )?
                .join()?;
            let decoder = BitmapDecoder::CreateAsync(&stream)?.join()?;
            let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
            if width == 0 || height == 0 || width > bound as u32 || height > bound as u32 {
                return Ok(None);
            }
            let pixels = decoder
                .GetPixelDataTransformedAsync(
                    BitmapPixelFormat::Bgra8,
                    BitmapAlphaMode::Ignore,
                    &BitmapTransform::new()?,
                    ExifOrientationMode::IgnoreExifOrientation,
                    ColorManagementMode::DoNotColorManage,
                )?
                .join()?
                .DetachPixelData()?;
            if pixels.len() != (width * height * 4) as usize {
                return Ok(None);
            }
            let mut bgra = pixels.to_vec();
            for alpha in bgra.iter_mut().skip(3).step_by(4) {
                *alpha = 255;
            }
            Ok(Some(Pixels {
                width,
                height,
                bgra,
            }))
        };
        match kind {
            Frame::Timed { ms, exact } => capture(ms.saturating_mul(10_000), exact),
            Frame::Poster {
                low,
                alternate,
                playing,
            } => Ok(best_frame(low, alternate, |percent| {
                if playing.is_some_and(|p| p.load(Ordering::Relaxed)) {
                    return None;
                }
                capture(length / 100 * i64::from(percent), false)
                    .ok()
                    .flatten()
            })),
        }
    };
    // SAFETY: WinRT objects are created, used and dropped in read() before
    // uninitializing the apartment on this same background thread.
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED).ok()?;
        let result = read();
        RoUninitialize();
        result.ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(value: impl Fn(usize, usize) -> u8) -> Pixels {
        let mut image = Pixels {
            width: 96,
            height: 72,
            bgra: vec![255; 96 * 72 * 4],
        };
        for (n, px) in image.bgra.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[..3].fill(value(n % 96, n / 96));
        }
        image
    }

    fn textured_frame() -> Pixels {
        image(|x, y| (30 + (x * 7 + y * 11) % 185) as u8)
    }

    #[test]
    fn cover_selection_skips_flat_slates_but_keeps_a_real_scene() {
        for colour in [0, 30, 144, 255] {
            assert_eq!(frame_score(&image(|_, _| colour)), 0);
        }
        let title = image(|x, y| {
            if y % 8 < 2 && !x.is_multiple_of(4) {
                0
            } else {
                247
            }
        });
        let bars = image(|_, y| if (14..58).contains(&y) { 200 } else { 0 });
        let fade = image(|x, y| ((x + y) % 25) as u8);
        let form = image(|x, y| {
            if (x + y * 3) % 7 < 2 {
                30
            } else {
                180 + ((x + y) % 40) as u8
            }
        });
        assert_eq!(frame_score(&title), 0);
        assert_eq!(frame_score(&bars), 0);
        assert_eq!(frame_score(&fade), 0);
        assert!(frame_score(&form) < GOOD);
        let smooth = frame_score(&image(|x, _| (x * 2) as u8));
        assert!((1..GOOD).contains(&smooth));
        assert!(frame_score(&textured_frame()) >= GOOD);
    }

    #[test]
    fn selection_stops_at_a_good_frame_and_honours_the_low_memory_limit() {
        let mut positions = vec![];
        let best = best_frame(false, false, |p| {
            positions.push(p);
            Some(if p == 20 {
                image(|_, _| 255)
            } else {
                textured_frame()
            })
        });
        assert_eq!(positions, [20, 43]);
        assert!(frame_score(&best.unwrap()) >= GOOD);
        positions.clear();
        let best = best_frame(true, true, |p| {
            positions.push(p);
            Some(if p == 36 {
                image(|x, _| (x * 2) as u8)
            } else {
                image(|_, _| 0)
            })
        });
        assert_eq!(positions, [36, 54]);
        assert!(frame_score(&best.unwrap()) > 0);
        positions.clear();
        let empty = best_frame(false, false, |p| {
            positions.push(p);
            Some(image(|_, _| 255))
        });
        assert_eq!(positions, [20, 43, 64]);
        assert!(empty.is_none());
    }

    #[test]
    fn selection_keeps_the_best_result_after_a_failed_decode() {
        let best = best_frame(false, false, |p| match p {
            20 => Some(image(|x, _| (x * 2) as u8)),
            43 => None,
            _ => panic!("retried a decoder after failure"),
        });
        assert!(frame_score(&best.unwrap()) > 0);
    }
}
