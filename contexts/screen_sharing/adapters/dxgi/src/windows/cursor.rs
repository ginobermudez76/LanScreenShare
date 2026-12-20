//! Cursor sampling and GDI sprite capture for the DXGI adapter.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Gdi::{
    BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetObjectW, HBITMAP, HBRUSH, HDC, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo,
    GetSystemMetrics, HCURSOR, ICONINFO, SM_CXCURSOR, SM_CYCURSOR,
};

use crate::cursor::{CursorSample, CursorSprite, extract_dual_pass_sprites};

/// Reads the current system cursor.
pub(crate) fn sample_cursor() -> CursorSample {
    let mut info = CURSORINFO {
        cbSize: u32::try_from(size_of::<CURSORINFO>()).unwrap_or(0),
        ..CURSORINFO::default()
    };
    #[allow(unsafe_code)] // Win32 FFI
    let read = unsafe { GetCursorInfo(&raw mut info) }.is_ok();
    if !read || info.flags != CURSOR_SHOWING {
        return CursorSample::default();
    }
    CursorSample {
        is_visible: true,
        x: info.ptScreenPos.x,
        y: info.ptScreenPos.y,
        handle: info.hCursor.0.addr(),
    }
}

/// Caches captured cursor sprites by native handle.
pub(crate) struct CursorSpriteCache {
    entries: HashMap<usize, CursorSprite>,
    max_entries: usize,
}

impl CursorSpriteCache {
    /// Creates a cache bounded to `max_entries` sprites.
    pub(crate) fn new(max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Returns the sprite for `handle`, capturing it on first use.
    ///
    /// Failed captures are not cached, matching the reference renderer.
    pub(crate) fn get(&mut self, handle: usize) -> Option<&CursorSprite> {
        use std::collections::hash_map::Entry;

        if handle == 0 {
            return None;
        }
        if self.entries.len() >= self.max_entries && !self.entries.contains_key(&handle) {
            self.entries.clear();
        }
        match self.entries.entry(handle) {
            Entry::Occupied(entry) => Some(entry.into_mut()),
            Entry::Vacant(entry) => {
                let sprite = capture_cursor(handle)?;
                Some(entry.insert(sprite))
            }
        }
    }
}

fn capture_cursor(handle: usize) -> Option<CursorSprite> {
    let cursor = HCURSOR(handle as *mut c_void);
    let mut icon = ICONINFO::default();
    #[allow(unsafe_code)] // Win32 FFI
    unsafe { GetIconInfo(cursor, &raw mut icon) }.ok()?;

    let sprite = build_sprite(cursor, &icon);

    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        if !icon.hbmMask.is_invalid() {
            let _ = DeleteObject(icon.hbmMask);
        }
        if !icon.hbmColor.is_invalid() {
            let _ = DeleteObject(icon.hbmColor);
        }
    }
    sprite
}

fn build_sprite(cursor: HCURSOR, icon: &ICONINFO) -> Option<CursorSprite> {
    let (width, height) = cursor_dimensions(icon);
    let (on_black, on_white) = render_dual_pass(cursor, width, height)?;

    let extracted = extract_dual_pass_sprites(&on_black, &on_white, (width, height));
    if !extracted.has_visible_pixels {
        return None;
    }

    Some(CursorSprite {
        width,
        height,
        hotspot_x: i32::try_from(icon.xHotspot).unwrap_or(0),
        hotspot_y: i32::try_from(icon.yHotspot).unwrap_or(0),
        color_bgra: extracted.color_bgra,
        xor_mask_bgra: extracted.has_xor_pixels.then_some(extracted.xor_mask_bgra),
    })
}

fn cursor_dimensions(icon: &ICONINFO) -> (usize, usize) {
    let color_bitmap = !icon.hbmColor.is_invalid();
    let bitmap = if color_bitmap {
        icon.hbmColor
    } else {
        icon.hbmMask
    };

    if !bitmap.is_invalid() {
        if let Some((width, raw_height)) = bitmap_size(bitmap) {
            let height = if color_bitmap {
                raw_height
            } else {
                raw_height / 2
            };
            if width > 0 && height > 0 {
                return (
                    usize::try_from(width.min(256)).unwrap_or(1),
                    usize::try_from(height.min(256)).unwrap_or(1),
                );
            }
        }
    }

    #[allow(unsafe_code)] // Win32 FFI
    let (system_width, system_height) =
        unsafe { (GetSystemMetrics(SM_CXCURSOR), GetSystemMetrics(SM_CYCURSOR)) };
    (
        usize::try_from(system_width.clamp(16, 128)).unwrap_or(16),
        usize::try_from(system_height.clamp(16, 128)).unwrap_or(16),
    )
}

fn bitmap_size(bitmap: HBITMAP) -> Option<(i32, i32)> {
    let mut info = BITMAP::default();
    #[allow(unsafe_code)] // Win32 FFI
    let read = unsafe {
        GetObjectW(
            bitmap,
            i32::try_from(size_of::<BITMAP>()).unwrap_or(0),
            Some((&raw mut info).cast()),
        )
    };
    if read == 0 {
        return None;
    }
    let height = info.bmHeight.unsigned_abs();
    if info.bmWidth > 0 && height > 0 {
        i32::try_from(height)
            .ok()
            .map(|height| (info.bmWidth, height))
    } else {
        None
    }
}

fn render_dual_pass(cursor: HCURSOR, width: usize, height: usize) -> Option<(Vec<u8>, Vec<u8>)> {
    let bitmap_width = i32::try_from(width).ok()?;
    let bitmap_height = i32::try_from(height).ok()?;

    #[allow(unsafe_code)] // Win32 FFI
    let device_context = unsafe { CreateCompatibleDC(None::<&HDC>) };
    if device_context.is_invalid() {
        return None;
    }

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: bitmap_width,
            biHeight: -bitmap_height,
            biPlanes: 1,
            biBitCount: 32,
            ..BITMAPINFOHEADER::default()
        },
        ..BITMAPINFO::default()
    };

    let mut bits: *mut c_void = ptr::null_mut();
    #[allow(unsafe_code)] // Win32 FFI
    let created = unsafe {
        CreateDIBSection(
            device_context,
            &raw const bmi,
            DIB_RGB_COLORS,
            &raw mut bits,
            None::<&HANDLE>,
            0,
        )
    };
    let Ok(dib) = created else {
        #[allow(unsafe_code)] // Win32 FFI
        unsafe {
            let _ = DeleteDC(device_context);
        }
        return None;
    };
    if bits.is_null() {
        #[allow(unsafe_code)] // Win32 FFI
        unsafe {
            let _ = DeleteObject(dib);
            let _ = DeleteDC(device_context);
        }
        return None;
    }

    #[allow(unsafe_code)] // Win32 FFI
    let previous = unsafe { SelectObject(device_context, dib) };
    let surface = DibCaptureSurface {
        device_context,
        bits,
        cursor,
        dimensions: (width, height),
    };
    let black = capture_pass(&surface, false);
    let white = capture_pass(&surface, true);
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        let _ = SelectObject(device_context, previous);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(device_context);
    }

    Some((black?, white?))
}

struct DibCaptureSurface {
    device_context: HDC,
    bits: *mut c_void,
    cursor: HCURSOR,
    dimensions: (usize, usize),
}

fn capture_pass(surface: &DibCaptureSurface, fill_white: bool) -> Option<Vec<u8>> {
    let (width, height) = surface.dimensions;
    let byte_count = width.checked_mul(height)?.checked_mul(4)?;
    let mut buffer = vec![if fill_white { 0xFF } else { 0x00 }; byte_count];
    if !fill_white {
        for pixel in buffer.chunks_exact_mut(4) {
            pixel[3] = 0xFF;
        }
    }

    let cursor_width = i32::try_from(width).ok()?;
    let cursor_height = i32::try_from(height).ok()?;

    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        ptr::copy_nonoverlapping(buffer.as_ptr(), surface.bits.cast::<u8>(), byte_count);
        drop(DrawIconEx(
            surface.device_context,
            0,
            0,
            surface.cursor,
            cursor_width,
            cursor_height,
            0,
            None::<&HBRUSH>,
            DI_NORMAL,
        ));
        ptr::copy_nonoverlapping(surface.bits.cast::<u8>(), buffer.as_mut_ptr(), byte_count);
    }
    Some(buffer)
}
