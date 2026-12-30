//! Only private cursors created by CreateIconIndirect or CopyImage are owned.
//! Shared handles returned by LoadCursorW must never be destroyed.
use super::art::{self, Kind};
use windows::Win32::{
    Graphics::Gdi::*,
    UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::*,
    },
};
use windows::core::BOOL;

pub(super) struct Bitmap(pub(super) HBITMAP);

impl Drop for Bitmap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(self.0.into());
            }
        }
    }
}

pub(super) struct Owned(pub(super) HCURSOR);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyCursor(self.0);
        }
    }
}

pub(super) fn dib(side: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side,
            biHeight: -side,
            biBitCount: 32,
            biPlanes: 1,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

// Most displays use the alpha DIB. Retain the single-bit transparency mask for
// older drawing paths and remote sessions. DDB scan lines are WORD aligned.
fn mask_bits(side: usize, pixels: &[u8]) -> Vec<u8> {
    let stride = side.div_ceil(16) * 2;
    let mut mask = vec![0u8; side * stride];
    for (i, p) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let x = i % side;
        if p[3] < 128 {
            mask[(i / side) * stride + x / 8] |= 0x80 >> (x % 8);
        }
    }
    mask
}

#[cfg(test)]
pub(super) fn cursor(kind: Kind, side: u32, frame: u8) -> Option<Owned> {
    styled(kind, side, frame, super::Design::default())
}

pub(super) fn styled(kind: Kind, side: u32, frame: u8, design: super::Design) -> Option<Owned> {
    if !(16..=256).contains(&side) {
        return None;
    }
    let image = art::render_styled(kind, side, frame, design);
    let (x, y) = kind.hotspot(side);
    let bits = mask_bits(side as usize, &image.bgra);
    let n = side as i32;
    unsafe {
        let mut dest = std::ptr::null_mut();
        let color =
            Bitmap(CreateDIBSection(None, &dib(n), DIB_RGB_COLORS, &mut dest, None, 0).ok()?);
        if dest.is_null() {
            return None;
        }
        // The DIB above is top-down, 32 bpp and exactly side × side pixels.
        std::ptr::copy_nonoverlapping(image.bgra.as_ptr(), dest.cast(), image.bgra.len());
        let mask = Bitmap(CreateBitmap(n, n, 1, 1, Some(bits.as_ptr().cast())));
        if mask.0.is_invalid() {
            return None;
        }
        let h = CreateIconIndirect(&ICONINFO {
            fIcon: BOOL(0),
            xHotspot: x,
            yHotspot: y,
            hbmMask: mask.0,
            hbmColor: color.0,
        })
        .ok()?;
        Some(Owned(HCURSOR(h.0)))
    }
}

fn preference(action: SYSTEM_PARAMETERS_INFO_ACTION) -> Option<bool> {
    let mut result = BOOL::default();
    unsafe {
        SystemParametersInfoW(
            action,
            0,
            Some((&raw mut result).cast()),
            Default::default(),
        )
        .ok()?;
    }
    Some(result.as_bool())
}

pub(super) fn motion() -> bool {
    preference(SPI_GETCLIENTAREAANIMATION) == Some(true)
}

pub(super) fn permitted() -> bool {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&raw mut hc).cast()),
            Default::default(),
        )
        .is_ok()
    };
    ok && !hc.dwFlags.contains(HCF_HIGHCONTRASTON) && preference(SPI_GETSCREENREADER) == Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_mask_obeys_row_alignment() {
        let mut pixels = vec![255; 17 * 17 * 4];
        pixels[3] = 0;
        pixels[16 * 4 + 3] = 0;
        pixels[18 * 4 + 3] = 0;
        let mask = mask_bits(17, &pixels);
        assert_eq!(mask.len(), 17 * 4);
        assert_eq!(mask[..8], [128, 0, 128, 0, 64, 0, 0, 0]);
    }

    #[test]
    fn all_private_handles_have_the_expected_hotspot_without_installing() {
        for kind in art::ALL {
            for side in [32, 48, 64] {
                let handle = cursor(kind, side, 0).unwrap();
                let mut info = ICONINFO::default();
                unsafe {
                    GetIconInfo(HICON(handle.0.0), &mut info).unwrap();
                }
                let _mask = Bitmap(info.hbmMask);
                let _color = Bitmap(info.hbmColor);
                assert!(!info.fIcon.as_bool());
                assert_eq!((info.xHotspot, info.yHotspot), kind.hotspot(side));
            }
        }
    }
}
