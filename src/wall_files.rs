//! Decode one local picture in the wallpaper process. Keep a single buffer
//! for all displays and redraw only on initial display and invalidation.
use crate::shell::Screen;
use std::{mem::size_of, path::Path, sync::Arc};
use windows::{
    Win32::{
        Foundation::*,
        Graphics::{Gdi::*, Imaging::*},
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance,
            StructuredStorage::{PROPVARIANT, PropVariantToUInt16},
        },
    },
    core::{HSTRING, Interface, w},
};
pub(super) struct Photo {
    w: i32,
    h: i32,
    pixels: Vec<u8>,
}
fn fitted(source: (i32, i32), target: (i32, i32)) -> (i32, i32, i32, i32) {
    let (w, h) = source;
    let (tw, th) = target;
    let zoom = (tw as f64 / w as f64).max(th as f64 / h as f64);
    let cw = ((tw as f64 / zoom).round() as i32).clamp(1, w);
    let ch = ((th as f64 / zoom).round() as i32).clamp(1, h);
    ((w - cw) / 2, (h - ch) / 2, cw, ch)
}
// Phone cameras frequently leave the sensor's landscape pixels as-is and
// specify the intended viewing orientation in EXIF. Orient before cover-cropping.
fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else {
            return 1;
        };
        for path in [
            w!("/app1/ifd/{ushort=274}"),
            w!("/ifd/{ushort=274}"),
            w!("System.Photo.Orientation"),
        ] {
            let mut value = PROPVARIANT::default();
            if reader.GetMetadataByName(path, &mut value).is_ok()
                && let Ok(n @ 1..=8) = PropVariantToUInt16(&value)
            {
                return n;
            }
        }
        1
    }
}
fn oriented(
    factory: &IWICImagingFactory,
    mut source: IWICBitmapSource,
    exif: u16,
) -> Option<IWICBitmapSource> {
    // Apply reflection after rotation for the two transposed orientations.
    let rotation = match exif {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 | 6 => WICBitmapTransformRotate90,
        7 | 8 => WICBitmapTransformRotate270,
        _ => return Some(source),
    };
    for op in [
        Some(rotation),
        matches!(exif, 5 | 7).then_some(WICBitmapTransformFlipHorizontal),
    ]
    .into_iter()
    .flatten()
    {
        let transform = unsafe { factory.CreateBitmapFlipRotator() }.ok()?;
        unsafe { transform.Initialize(&source, op) }.ok()?;
        source = transform.cast().ok()?;
    }
    Some(source)
}
impl Photo {
    pub(super) fn read(file: &Path) -> Option<Arc<Self>> {
        let file = crate::video::wallpaper_source(file)?;
        if file.metadata().ok()?.len() > 128 * 1024 * 1024 {
            return None;
        }
        unsafe {
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let decoder = factory
                .CreateDecoderFromFilename(
                    &HSTRING::from(file.as_os_str()),
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&mut width, &mut height).ok()?;
            let count = width.checked_mul(height)?;
            if width > 24576 || height > 24576 || !(1..=64_000_000).contains(&count) {
                return None;
            }
            let bitmap = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame).ok()?;
            let bitmap = oriented(&factory, bitmap, orientation(&frame))?;
            bitmap.GetSize(&mut width, &mut height).ok()?;
            if width.checked_mul(height)? != count {
                return None;
            }
            let mut pixels = vec![0; count as usize * 4];
            bitmap
                .CopyPixels(std::ptr::null(), width * 4, &mut pixels)
                .ok()?;
            Some(Arc::new(Self {
                w: width as i32,
                h: height as i32,
                pixels,
            }))
        }
    }
    pub(super) fn paint(&self, window: HWND, screen: Screen) -> bool {
        let (x, y, w, h) = fitted((self.w, self.h), (screen.width, screen.height));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.w,
                biHeight: -self.h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = GetDC(Some(window));
            if dc.is_invalid() {
                return false;
            }
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            let result = StretchDIBits(
                dc,
                0,
                0,
                screen.width,
                screen.height,
                x,
                y,
                w,
                h,
                Some(self.pixels.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            let _ = ReleaseDC(Some(window), dc);
            result != 0 && result != -1
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixture_picture_decodes_and_bad_files_are_ignored() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let pixels = include_bytes!("../assets/aurora.bgra");
        let mut source = Vec::from(&b"BM"[..]);
        for n in [
            54 + pixels.len() as i32,
            0,
            54,
            40,
            256,
            -144,
            32 * 65536 + 1,
            0,
            0,
            0,
            0,
            0,
            0,
        ] {
            source.extend(n.to_le_bytes());
        }
        source.extend_from_slice(pixels);
        let folder = std::env::temp_dir().join(format!("Orbita-Photo-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("Проверка обоев.bmp");
        std::fs::write(&file, source).unwrap();
        let photo = Photo::read(&file).unwrap();
        assert_eq!((photo.w, photo.h), (256, 144));
        assert_eq!(photo.pixels.as_slice(), pixels.as_slice());
        std::fs::write(&file, b"broken").unwrap();
        assert!(Photo::read(&file).is_none());
        std::fs::remove_file(&file).unwrap();
        assert!(Photo::read(&file).is_none());
        std::fs::remove_dir(&folder).unwrap();
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    #[ignore = "Uses a JPEG generated from the built-in aurora"]
    fn phone_photo_is_oriented_before_crop() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let folder = std::path::PathBuf::from(std::env::var_os("ORBITA_WALL_FIXTURE").unwrap());
        let file = folder.join("orientation.jpg");
        let raw = std::fs::read(&file).unwrap();
        assert_eq!(&raw[..2], b"\xff\xd8");
        let base = Photo::read(&file).unwrap();
        let temp = folder.join(format!("phone-{}.jpg", std::process::id()));
        let points = [
            0,
            (base.w - 1) as usize,
            (base.w * (base.h - 1)) as usize,
            (base.w * base.h - 1) as usize,
        ];
        for (i, p) in [0, 1, 3, 2, 0, 2, 3, 1].iter().enumerate() {
            let mut data = raw[..2].to_vec();
            data.extend_from_slice(
                b"\xff\xe1\x00\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0",
            );
            data.extend_from_slice(&[i as u8 + 1, 0, 0, 0, 0, 0, 0, 0]);
            data.extend_from_slice(&raw[2..]);
            std::fs::write(&temp, &data).unwrap();
            let rotated = Photo::read(&temp).unwrap();
            assert_eq!(
                (rotated.w, rotated.h),
                if i >= 4 {
                    (base.h, base.w)
                } else {
                    (base.w, base.h)
                }
            );
            let pixel = points[*p] * 4;
            assert_eq!(
                &rotated.pixels[..4],
                &base.pixels[pixel..pixel + 4],
                "orientation {}",
                i + 1
            );
        }
        std::fs::remove_file(temp).unwrap();
        unsafe {
            CoUninitialize();
        }
    }
    #[test]
    fn photograph_is_cropped_in_the_middle() {
        assert_eq!(fitted((1920, 1080), (3840, 2160)), (0, 0, 1920, 1080));
        assert_eq!(fitted((2000, 1000), (1000, 1000)), (500, 0, 1000, 1000));
        assert_eq!(fitted((1000, 2000), (1000, 1000)), (0, 500, 1000, 1000));
    }
}
