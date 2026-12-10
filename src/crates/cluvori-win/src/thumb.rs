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

#[cfg(test)]
mod tests {
    use super::*;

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
            let j = super::jpeg(std::path::Path::new(&e.path));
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
