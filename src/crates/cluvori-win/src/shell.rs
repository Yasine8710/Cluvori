//! What the person does with a result (issue #8): open, show in folder, copy the path, and the
//! file-type icon shown in the row.

use std::path::Path;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::{
    ILCreateFromPathW, ILFree, SHGetFileInfoW, SHOpenFolderAndSelectItems, ShellExecuteW,
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO, SW_SHOWNORMAL};

const CF_UNICODETEXT: u32 = 13;

/// Opens the file with its default program.
pub fn open(path: &Path) -> bool {
    // SAFETY: plain call with owned strings.
    let r = unsafe {
        ShellExecuteW(
            Some(HWND::default()),
            &HSTRING::from("open"),
            &HSTRING::from(path.as_os_str()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    r.0 as isize > 32
}

/// Opens Explorer at the file's folder with the file selected.
pub fn reveal(path: &Path) -> bool {
    // SAFETY: the item list is freed after use; COM may already be on for this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let pidl = ILCreateFromPathW(&HSTRING::from(path.as_os_str()));
        if pidl.is_null() {
            return false;
        }
        let ok = SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        ILFree(Some(pidl));
        ok
    }
}

/// Puts `text` on the clipboard.
pub fn copy_text(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: the clipboard owns the memory once SetClipboardData succeeds; it is opened and
    // closed on this thread.
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let _ = EmptyClipboard();
        let ok = (|| {
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let dst = GlobalLock(mem) as *mut u16;
            if dst.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

/// The 32 px icon Windows shows for files of this extension, as PNG bytes.
pub fn icon_png(ext: &str) -> Option<Vec<u8>> {
    let name = HSTRING::from(format!("x.{ext}"));
    let mut info = SHFILEINFOW::default();
    // SAFETY: SHGetFileInfoW fills `info`; the icon and bitmaps are released below.
    unsafe {
        let r = SHGetFileInfoW(
            &name,
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        );
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let mut ii = ICONINFO::default();
        let got = GetIconInfo(info.hIcon, &mut ii).is_ok();
        let pixels = if got { bitmap_rgba(ii.hbmColor) } else { None };
        if got {
            let _ = DeleteObject(HGDIOBJ(ii.hbmColor.0));
            let _ = DeleteObject(HGDIOBJ(ii.hbmMask.0));
        }
        let _ = DestroyIcon(info.hIcon);
        let (w, h, rgba) = pixels?;
        let img = image::RgbaImage::from_raw(w, h, rgba)?;
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    }
}

/// Top-down RGBA pixels of a 32-bit bitmap.
///
/// # Safety
/// `bmp` must be a valid bitmap handle.
pub(crate) unsafe fn bitmap_rgba(bmp: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    if bmp.is_invalid() {
        return None;
    }
    let mut b = BITMAP::default();
    // SAFETY: the caller passes a valid bitmap; `b` is sized for GetObjectW.
    let n = unsafe {
        GetObjectW(
            HGDIOBJ(bmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some(&mut b as *mut _ as *mut _),
        )
    };
    if n == 0 || b.bmWidth <= 0 || b.bmHeight == 0 {
        return None;
    }
    let (w, h) = (b.bmWidth as u32, b.bmHeight.unsigned_abs());
    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w as i32,
            biHeight: -(h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    // SAFETY: the DC is deleted below; `buf` holds exactly w*h 32-bit pixels.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bmp,
            0,
            h,
            Some(buf.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    if lines == 0 {
        return None;
    }
    let no_alpha = buf.chunks(4).all(|p| p[3] == 0);
    for p in buf.chunks_mut(4) {
        p.swap(0, 2); // BGRA -> RGBA
        if no_alpha {
            p[3] = 255;
        }
    }
    Some((w, h, buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_png() {
        let png = icon_png("pdf")
            .or_else(|| icon_png("txt"))
            .expect("an icon");
        assert_eq!(&png[1..4], b"PNG");
    }
}
