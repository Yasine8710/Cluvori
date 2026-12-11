//! The small copy of a picture or video frame that look mode sends (spec 7.2; issue #17): the
//! Windows shell thumbnail, at most 512 px, re-encoded as JPEG. A fresh JPEG carries no EXIF,
//! so camera data and GPS location never leave the PC.

use crate::shell::bitmap_rgba;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{DeleteObject, HGDIOBJ};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_RESIZETOFIT,
    SIIGBF_THUMBNAILONLY,
};

pub const MAX_SIDE: u32 = 512;
const QUALITY: u8 = 80;

/// JPEG bytes of the file's thumbnail, longest side at most 512 px. None when Windows has no
/// thumbnail for it (no codec, not a picture or video).
pub fn jpeg(path: &Path) -> Option<Vec<u8>> {
    small(path, MAX_SIDE)
}

/// Like `jpeg`, longest side at most `side` px (the results grid uses 160).
pub fn small(path: &Path, side: u32) -> Option<Vec<u8>> {
    let side = side.clamp(16, MAX_SIDE);
    // SAFETY: COM is started for this thread (a second call is harmless); the bitmap is freed.
    let (w, h, rgba) = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let size = SIZE {
            cx: side as i32,
            cy: side as i32,
        };
        // THUMBNAILONLY: never the generic file-type icon.
        let bmp = item
            .GetImage(
                size,
                SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK,
            )
            .ok()?;
        let px = bitmap_rgba(bmp);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        px?
    };
    let mut img = image::RgbaImage::from_raw(w, h, rgba)?;
    if w.max(h) > side {
        img = image::imageops::thumbnail(&img, side * w / w.max(h), side * h / w.max(h));
    }
    let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&rgb)
        .ok()?;
    Some(out)
}

/// A video's picture for look mode (issues #20, #55): evenly spaced frames in one image, 3 in a
/// row for a short video, a grid of 6 or 9 for a longer one (`frame_count`), so one picture
/// shows the whole video at the same cost. Falls back to the shell's single frame when Windows
/// cannot open the video for editing.
pub fn video_sheet(path: &Path) -> Option<Vec<u8>> {
    frames(path).and_then(|f| sheet(&f)).or_else(|| jpeg(path))
}

/// Frames for a video this many seconds long: 3 up to a minute, 6 up to 10 minutes, then 9.
/// shortcut: evenly spaced, no scene-change detection; add it if live checks miss moments.
pub fn frame_count(secs: i64) -> usize {
    match secs {
        ..=60 => 3,
        61..=600 => 6,
        _ => 9,
    }
}

/// Evenly spaced frames (`frame_count`), each at most 512 px wide, through Windows.Media.Editing.
fn frames(path: &Path) -> Option<Vec<image::RgbImage>> {
    use windows::Media::Editing::{MediaClip, MediaComposition, VideoFramePrecision};
    use windows::Storage::StorageFile;
    use windows::Storage::Streams::DataReader;
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))
        .ok()?
        .join()
        .ok()?;
    let clip = MediaClip::CreateFromFileAsync(&file).ok()?.join().ok()?;
    let dur = clip.OriginalDuration().ok()?.Duration; // 100 ns units
    if dur <= 0 {
        return None;
    }
    let n = frame_count(dur / 10_000_000);
    let comp = MediaComposition::new().ok()?;
    comp.Clips().ok()?.Append(&clip).ok()?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let at = windows::Foundation::TimeSpan {
            Duration: dur * (1 + 2 * i as i64) / (2 * n as i64),
        };
        let img = comp
            .GetThumbnailAsync(at, MAX_SIDE as i32, 0, VideoFramePrecision::NearestKeyFrame)
            .ok()?
            .join()
            .ok()?;
        let size = img.Size().ok()? as u32;
        let reader = DataReader::CreateDataReader(&img.GetInputStreamAt(0).ok()?).ok()?;
        reader.LoadAsync(size).ok()?.join().ok()?;
        let mut buf = vec![0u8; size as usize];
        reader.ReadBytes(&mut buf).ok()?;
        out.push(image::load_from_memory(&buf).ok()?.to_rgb8());
    }
    Some(out)
}

/// Frames in time order, 3 a row, scaled to share one height, at most 512 px wide in total.
fn sheet(frames: &[image::RgbImage]) -> Option<Vec<u8>> {
    let canvas = grid(frames)?;
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, QUALITY)
        .encode_image(&canvas)
        .ok()?;
    Some(out)
}

fn grid(frames: &[image::RgbImage]) -> Option<image::RgbImage> {
    const GAP: u32 = 4;
    let h = frames.iter().map(|f| f.height()).min()?.max(1);
    let scaled: Vec<image::RgbImage> = frames
        .iter()
        .map(|f| {
            image::imageops::resize(
                f,
                (f.width() * h / f.height().max(1)).max(1),
                h,
                image::imageops::FilterType::Triangle,
            )
        })
        .collect();
    let rows: Vec<&[image::RgbImage]> = scaled.chunks(3).collect();
    let row_w = |r: &[image::RgbImage]| {
        r.iter().map(|f| f.width()).sum::<u32>() + GAP * (r.len() as u32 - 1)
    };
    let w = rows.iter().map(|r| row_w(r)).max()?;
    let total_h = h * rows.len() as u32 + GAP * (rows.len() as u32 - 1);
    let mut canvas = image::RgbImage::from_pixel(w, total_h, image::Rgb([255, 255, 255]));
    for (ri, r) in rows.iter().enumerate() {
        let mut x = 0;
        for f in *r {
            image::imageops::overlay(&mut canvas, f, x as i64, (ri as u32 * (h + GAP)) as i64);
            x += f.width() + GAP;
        }
    }
    Some(if w > MAX_SIDE {
        image::imageops::resize(
            &canvas,
            MAX_SIDE,
            (total_h * MAX_SIDE / w).max(1),
            image::imageops::FilterType::Triangle,
        )
    } else {
        canvas
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_grow_with_length() {
        assert_eq!(frame_count(5), 3);
        assert_eq!(frame_count(60), 3);
        assert_eq!(frame_count(61), 6);
        assert_eq!(frame_count(600), 6);
        assert_eq!(frame_count(3 * 3600), 9);
    }

    #[test]
    fn grid_is_three_a_row_and_512_wide() {
        let f = image::RgbImage::from_pixel(320, 180, image::Rgb([9, 9, 9]));
        let one_row = grid(&vec![f.clone(); 3]).unwrap();
        assert_eq!(one_row.width(), MAX_SIDE);
        let two_rows = grid(&vec![f.clone(); 6]).unwrap();
        let three_rows = grid(&vec![f; 9]).unwrap();
        assert_eq!(two_rows.width(), MAX_SIDE);
        // Rows stack: each row as tall as the single row, plus the gap.
        assert!(
            two_rows.height() > one_row.height() * 2 - 2
                && two_rows.height() < one_row.height() * 2 + 6
        );
        assert!(three_rows.height() > one_row.height() * 3 - 3);
    }

    /// A real JPEG with an EXIF block holding a GPS tag, made by hand.
    fn jpeg_with_gps(path: &Path) {
        let img = image::RgbImage::from_fn(1600, 1200, |x, y| {
            image::Rgb([(x % 256) as u8, (y % 256) as u8, 120])
        });
        let mut plain = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut plain, 90)
            .encode_image(&img)
            .unwrap();
        // APP1 "Exif\0\0" + little-endian TIFF with one IFD entry: GPSInfo (0x8825).
        let mut tiff = vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0];
        tiff.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0]);
        tiff.extend([0, 0, 0, 0]);
        tiff.extend(b"GPS 36.8065N 10.1815E");
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend(&tiff);
        let len = (app1.len() + 2) as u16;
        let mut out = plain[..2].to_vec(); // SOI
        out.extend([0xFF, 0xE1]);
        out.extend(len.to_be_bytes());
        out.extend(app1);
        out.extend(&plain[2..]);
        std::fs::write(path, out).unwrap();
    }

    #[test]
    fn thumbnail_is_small_jpeg_without_exif() {
        let d = std::env::temp_dir().join(format!("cluvori-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("gps.jpg");
        jpeg_with_gps(&p);
        assert!(
            std::fs::read(&p).unwrap().windows(4).any(|w| w == b"Exif"),
            "fixture has EXIF"
        );
        let t = jpeg(&p).expect("a thumbnail");
        assert_eq!(&t[..2], &[0xFF, 0xD8], "JPEG");
        assert!(!t.windows(4).any(|w| w == b"Exif"), "no EXIF block");
        assert!(!t.windows(3).any(|w| w == b"GPS"), "no GPS text");
        let img = image::load_from_memory(&t).unwrap();
        assert!(
            img.width().max(img.height()) <= MAX_SIDE,
            "{}x{}",
            img.width(),
            img.height()
        );
        assert!(
            img.width().max(img.height()) >= 256,
            "big enough to describe"
        );
    }

    #[test]
    fn sheet_puts_frames_side_by_side_within_512() {
        let f = |c: u8| image::RgbImage::from_pixel(640, 360, image::Rgb([c, c, c]));
        let j = sheet(&[f(10), f(120), f(240)]).unwrap();
        let img = image::load_from_memory(&j).unwrap();
        assert_eq!(img.width(), MAX_SIDE);
        assert!(
            img.height() < 120,
            "three 16:9 frames in a row: {}",
            img.height()
        );
    }

    #[test]
    fn non_pictures_have_no_thumbnail() {
        let d = std::env::temp_dir().join(format!("cluvori-thumb-n-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("notes.txt");
        std::fs::write(&p, "hello").unwrap();
        assert!(jpeg(&p).is_none());
        assert!(jpeg(&d.join("missing.jpg")).is_none());
    }
}

#[cfg(test)]
mod bench {
    /// Thumbnails for this PC's Pictures and Videos, counts only:
    /// `cargo test -p cluvori-win --release thumbs_real -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn thumbs_real() {
        use crate::walk::{walk, Rules};
        let roots = crate::folders::default_look_folders();
        let mut files = Vec::new();
        walk(
            &roots,
            &Rules::new(&[]),
            &std::sync::atomic::AtomicBool::new(false),
            &mut |b, _| files.extend(b),
        );
        let mut per: std::collections::BTreeMap<String, (usize, usize, u128, usize)> =
            Default::default();
        for e in files.iter().filter(|e| !e.cloud) {
            let s = per.entry(e.ext.clone()).or_default();
            if s.0 >= 60 {
                continue;
            }
            let t = std::time::Instant::now();
            let p = std::path::Path::new(&e.path);
            let j = if matches!(e.ext.as_str(), "mp4" | "mov" | "mkv" | "avi" | "wmv") {
                super::frames(p).and_then(|f| super::sheet(&f))
            } else {
                super::jpeg(p)
            };
            s.0 += 1;
            s.2 += t.elapsed().as_millis();
            if let Some(j) = j {
                s.1 += 1;
                s.3 += j.len();
            }
        }
        for (ext, (n, ok, ms, bytes)) in per {
            println!(
                "{ext:>5}: {ok}/{n} thumbs, {} ms each, {} KB each",
                ms / n.max(1) as u128,
                bytes / ok.max(1) / 1024
            );
        }
    }
}
