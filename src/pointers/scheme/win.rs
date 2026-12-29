//! Native backend for the guard. Read only the icon's own bitmaps, never the
//! framebuffer, a theme file or the user's saved scheme.
use super::{Desktop, Kind};
use crate::pointers::native::{self, Bitmap, Owned};
use windows::Win32::{
    Foundation::HANDLE,
    Graphics::Gdi::*,
    UI::{HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
};

pub(super) struct Windows;

#[derive(PartialEq, Eq)]
struct Plane {
    width: i32,
    height: i32,
    pixels: Vec<u8>,
}

#[derive(PartialEq, Eq)]
pub(super) struct Shape {
    x: u32,
    y: u32,
    mask: Plane,
    color: Option<Plane>,
}

fn read(bitmap: &Bitmap) -> Option<Plane> {
    let mut object = BITMAP::default();
    let size = size_of::<BITMAP>() as i32;
    unsafe {
        if GetObjectW(bitmap.0.into(), size, Some((&raw mut object).cast())) != size {
            return None;
        }
    }
    let (width, height) = (object.bmWidth, object.bmHeight);
    // A monochrome cursor stores both XOR and AND planes in the same bitmap.
    if !(1..=256).contains(&width) || !(1..=512).contains(&height) {
        return None;
    }
    let mut info = native::dib(width);
    info.bmiHeader.biHeight = -height;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() {
            return None;
        }
        let lines = GetDIBits(
            dc,
            bitmap.0,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    (lines == height).then_some(Plane {
        width,
        height,
        pixels,
    })
}

fn shape(cursor: HCURSOR) -> Option<Shape> {
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(HICON(cursor.0), &mut info).ok()? };
    let mask = Bitmap(info.hbmMask);
    let color = Bitmap(info.hbmColor);
    if info.fIcon.as_bool() || mask.0.is_invalid() {
        return None;
    }
    Some(Shape {
        x: info.xHotspot,
        y: info.yHotspot,
        mask: read(&mask)?,
        color: if color.0.is_invalid() {
            None
        } else {
            Some(read(&color)?)
        },
    })
}

fn duplicate(cursor: HCURSOR) -> Option<Owned> {
    // CopyImage also supports animated source cursors. No LR_COPYRETURNORG,
    // LR_COPYDELETEORG, shared flag or resizing is permitted here.
    let copy = unsafe { CopyImage(HANDLE(cursor.0), IMAGE_CURSOR, 0, 0, LR_DEFAULTCOLOR).ok()? };
    if copy.0 == cursor.0 || copy.is_invalid() {
        return None;
    }
    Some(Owned(HCURSOR(copy.0)))
}

fn system_id(kind: Kind) -> Option<SYSTEM_CURSOR_ID> {
    Some(match kind {
        Kind::Arrow => OCR_NORMAL,
        Kind::Link => OCR_HAND,
        Kind::Text => OCR_IBEAM,
        Kind::Wait => OCR_WAIT,
        Kind::Working => OCR_APPSTARTING,
        Kind::Move => OCR_SIZEALL,
        Kind::NwSe => OCR_SIZENWSE,
        Kind::Horizontal => OCR_SIZEWE,
        Kind::Precision => OCR_CROSS,
        Kind::No => OCR_NO,
        Kind::Vertical => OCR_SIZENS,
        Kind::NeSw => OCR_SIZENESW,
        Kind::Up => OCR_UP,
        _ => return None,
    })
}

impl Desktop for Windows {
    type Cursor = Owned;
    type Shape = Shape;

    fn permitted(&self) -> bool {
        native::permitted()
    }

    fn snapshot(&self, role: Kind) -> Option<Owned> {
        let shared = unsafe { LoadCursorW(None, role.stock()).ok()? };
        duplicate(shared)
    }

    fn shape(&self, cursor: &Owned) -> Option<Shape> {
        shape(cursor.0)
    }

    fn design(&self, role: Kind, original: &Shape) -> Option<Owned> {
        let size = original.mask.width;
        let height = original.mask.height;
        let regular = match &original.color {
            Some(color) => color.width == size && color.height == size && height == size,
            None => height == size * 2,
        };
        // Leave nonstandard/large accessibility pointers untouched.
        let nominal = unsafe { GetDpiForSystem() }.div_ceil(3);
        if !regular || size < 16 || size as u32 > nominal + 8 {
            return None;
        }
        native::cursor(role, size as u32, 0)
    }

    fn current(&self, role: Kind) -> Option<Shape> {
        shape(unsafe { LoadCursorW(None, role.stock()).ok()? })
    }

    fn set(&mut self, role: Kind, cursor: &Owned) -> bool {
        if cfg!(test) {
            return false;
        }
        let Some(id) = system_id(role) else {
            return false;
        };
        let Some(copy) = duplicate(cursor.0) else {
            return false;
        };
        // SetSystemCursor consumes its argument. Only a separate, disposable
        // copy crosses the ownership boundary. Keep the snapshot for retries.
        let handle = copy.0;
        std::mem::forget(copy);
        unsafe { SetSystemCursor(handle, id).is_ok() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pointers::art;

    #[test]
    fn supported_role_ids_are_exact_and_match_their_loading_constants() {
        let mut ids = Vec::new();
        for kind in art::ALL {
            if let Some(id) = system_id(kind) {
                assert!(super::super::ROLES.contains(&kind));
                assert_eq!(id.0 as usize, kind.stock().0 as usize);
                assert!(!ids.contains(&id));
                ids.push(id);
            }
        }
        assert_eq!(ids.len(), 13);
    }

    #[test]
    fn private_copy_matches_mask_pixels_and_hotspot_without_setting_any_cursor() {
        for kind in super::super::ROLES {
            let original = native::cursor(kind, 48, 0).unwrap();
            let copy = duplicate(original.0).unwrap();
            assert_ne!(original.0, copy.0);
            let before = shape(original.0).unwrap();
            let after = shape(copy.0).unwrap();
            assert!(before == after);
            assert_eq!(before.mask.width, 48);
            assert_eq!((before.x, before.y), kind.hotspot(48));
        }
    }
}
