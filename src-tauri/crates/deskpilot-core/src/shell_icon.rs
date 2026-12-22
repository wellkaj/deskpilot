//! Windows shell file icons, extracted with `SHGetFileInfoW` and converted to
//! RGBA PNG data URLs (cached by extension for the session).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

static CACHE: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);

fn cache_key(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if !ext.is_empty() => format!(".{}", ext.to_ascii_lowercase()),
        _ => path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    }
}

/// Returns a `data:image/png;base64,...` icon for the given path, or `None`
/// when the icon cannot be extracted. Icons are cached by extension because
/// Windows uses the same icon for every file of a type.
pub fn file_icon_data_url(path: &Path) -> Option<String> {
    let key = cache_key(path);
    if let Ok(mut guard) = CACHE.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        if let Some(cached) = map.get(&key) {
            return cached.clone();
        }
    }
    let result = extract_png(path);
    if let Ok(mut guard) = CACHE.lock() {
        let map = guard.get_or_insert_with(HashMap::new);
        map.insert(key, result.clone());
    }
    result
}

#[cfg(windows)]
fn extract_png(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_NORMAL;
    use windows::Win32::UI::Shell::{
        SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW,
    };
    use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
    use windows::core::PCWSTR;

    unsafe {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
        wide.push(0);
        let mut info = SHFILEINFOW::default();
        let ok = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        );
        if ok == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let result = icon_to_png(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        result
    }
}

#[cfg(windows)]
unsafe fn icon_to_png(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<String> {
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, GetObjectW, HGDIOBJ, SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};

    unsafe {
        let mut ii = ICONINFO::default();
        if GetIconInfo(hicon, &mut ii).is_err() {
            return None;
        }
        let hbm_color = ii.hbmColor;
        let hbm_mask = ii.hbmMask;

        let bitmap_size = std::mem::size_of::<BITMAP>() as i32;
        let mut bmp = BITMAP::default();
        let got = GetObjectW(
            HGDIOBJ(hbm_color.0),
            bitmap_size,
            Some(&mut bmp as *mut _ as *mut core::ffi::c_void),
        );
        let (w, h) = if got > 0 && bmp.bmWidth > 0 && bmp.bmHeight != 0 {
            (bmp.bmWidth, bmp.bmHeight.abs())
        } else {
            let mut bmp2 = BITMAP::default();
            let got2 = GetObjectW(
                HGDIOBJ(hbm_mask.0),
                bitmap_size,
                Some(&mut bmp2 as *mut _ as *mut core::ffi::c_void),
            );
            if got2 <= 0 || bmp2.bmWidth <= 0 {
                let _ = DeleteObject(HGDIOBJ(hbm_color.0));
                let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
                return None;
            }
            (bmp2.bmWidth, bmp2.bmHeight.abs() / 2)
        };

        let hdc = CreateCompatibleDC(None);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut buf = vec![0u8; (w * h * 4) as usize];
        let old = SelectObject(hdc, HGDIOBJ(hbm_color.0));
        let lines = GetDIBits(
            hdc,
            hbm_color,
            0,
            h as u32,
            Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bi,
            DIB_RGB_COLORS,
        );
        SelectObject(hdc, old);
        let _ = DeleteDC(hdc);
        let _ = DeleteObject(HGDIOBJ(hbm_color.0));
        let _ = DeleteObject(HGDIOBJ(hbm_mask.0));
        if lines == 0 {
            return None;
        }

        // BGRA -> RGBA; if the icon has no alpha channel, make it opaque.
        let mut any_alpha = false;
        for px in buf.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            if px[3] != 0 {
                any_alpha = true;
            }
        }
        if !any_alpha {
            for px in buf.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
        }

        let img = image::RgbaImage::from_raw(w as u32, h as u32, buf)?;
        let mut png = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .ok()?;
        use base64::Engine;
        Some(format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(png)
        ))
    }
}

#[cfg(not(windows))]
fn extract_png(_path: &Path) -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_uses_extension() {
        assert_eq!(cache_key(Path::new("C:/a/b.PNG")), ".png");
        assert_eq!(cache_key(Path::new("C:/a/b")), "b");
    }

    #[cfg(windows)]
    #[test]
    fn extracts_icon_for_common_extensions() {
        // SHGFI_USEFILEATTRIBUTES lets us query an icon without the file existing.
        for name in [
            "missing.txt",
            "missing.png",
            "missing.exe",
            "missing.lnk",
            "missing.zzz",
        ] {
            let url = file_icon_data_url(Path::new(name));
            assert!(
                url.as_deref()
                    .map(|u| u.starts_with("data:image/png;base64,"))
                    .unwrap_or(false),
                "no icon for {name}"
            );
        }
    }
}
