//! Decode just a bounded first frame through Windows' image decoders.
//! Documents may supply a thumbnail already in the Shell cache. Never
//! activate registered preview handlers or open the associated application.
use super::content::Body;
use crate::ui::Image;
use windows::{
    Win32::{
        Foundation::SIZE,
        Graphics::{Gdi::DeleteObject, Imaging::*},
        System::Com::{
            CLSCTX_INPROC_SERVER, CoCreateInstance,
            StructuredStorage::{PROPVARIANT, PropVariantToUInt16},
        },
        UI::Shell::{IShellItem, IShellItemImageFactory, SIIGBF_INCACHEONLY, SIIGBF_THUMBNAILONLY},
    },
    core::{GUID, Interface, w},
};

fn decoder_id(ext: &str) -> Option<GUID> {
    Some(match ext {
        "png" => CLSID_WICPngDecoder,
        "jpg" | "jpeg" | "jpe" | "jfif" => CLSID_WICJpegDecoder,
        "bmp" | "dib" => CLSID_WICBmpDecoder,
        "gif" => CLSID_WICGifDecoder,
        "webp" => CLSID_WICWebpDecoder,
        "tif" | "tiff" => CLSID_WICTiffDecoder,
        "ico" => CLSID_WICIcoDecoder,
        "heif" | "heic" | "avif" => CLSID_WICHeifDecoder,
        _ => return None,
    })
}

pub(super) fn supported(ext: &str) -> bool {
    decoder_id(ext).is_some()
}

fn dimensions(w: u32, h: u32) -> Option<(u32, u32)> {
    if !(1..=16_384).contains(&w) || !(1..=16_384).contains(&h) || w.checked_mul(h)? > 32_000_000 {
        return None;
    }
    let extent = w.max(h);
    if extent <= 1600 {
        return Some((w, h));
    }
    let scaled = |n: u32| ((n * 1600 + extent / 2) / extent).max(1);
    Some((scaled(w), scaled(h)))
}

fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        if let Ok(meta) = frame.GetMetadataQueryReader() {
            for field in [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")] {
                let mut raw = PROPVARIANT::default();
                if meta.GetMetadataByName(field, &mut raw).is_ok()
                    && let Ok(value @ 1..=8) = PropVariantToUInt16(&raw)
                {
                    return value;
                }
            }
        }
        1
    }
}

pub(super) fn decode(ext: &str, data: &[u8]) -> Option<Body> {
    let class = decoder_id(ext)?;
    if data.is_empty() {
        return None;
    }
    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        // InitializeFromMemory borrows data. Every COM reference, including
        // the converted source, is dropped before this function returns.
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(data).ok()?;
        let decoder: IWICBitmapDecoder =
            CoCreateInstance(&class, None, CLSCTX_INPROC_SERVER).ok()?;
        decoder
            .Initialize(&stream, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        let (tw, th) = dimensions(width, height)?;
        let mut source: IWICBitmapSource = frame.cast().ok()?;
        if (tw, th) != (width, height) {
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&source, tw, th, WICBitmapInterpolationModeFant)
                .ok()?;
            source = scaler.cast().ok()?;
        }
        let exif = orientation(&frame);
        let turn = match exif {
            2 => Some(WICBitmapTransformFlipHorizontal),
            3 => Some(WICBitmapTransformRotate180),
            4 => Some(WICBitmapTransformFlipVertical),
            5 | 6 => Some(WICBitmapTransformRotate90),
            7 | 8 => Some(WICBitmapTransformRotate270),
            _ => None,
        };
        let flip = matches!(exif, 5 | 7).then_some(WICBitmapTransformFlipHorizontal);
        for op in [turn, flip].into_iter().flatten() {
            let change = wic.CreateBitmapFlipRotator().ok()?;
            change.Initialize(&source, op).ok()?;
            source = change.cast().ok()?;
        }
        if exif >= 5 {
            std::mem::swap(&mut width, &mut height);
        }
        let output = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &source).ok()?;
        let (mut w, mut h) = (0, 0);
        output.GetSize(&mut w, &mut h).ok()?;
        if (w, h) != dimensions(width, height)? {
            return None;
        }
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        output
            .CopyPixels(std::ptr::null(), w * 4, &mut pixels)
            .ok()?;
        Some(Body::Image(Image::new(w, h, pixels), width, height))
    }
}

pub(super) fn cached(item: &IShellItem) -> Option<Image> {
    let factory: IShellItemImageFactory = item.cast().ok()?;
    let bitmap = unsafe {
        factory.GetImage(
            SIZE { cx: 512, cy: 512 },
            SIIGBF_INCACHEONLY | SIIGBF_THUMBNAILONLY,
        )
    }
    .ok()?;
    let image = crate::apps::shell_bitmap(bitmap);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_budget_and_proportions() {
        for d in [(0, 1), (u32::MAX, 1), (12_000, 12_000), (4_096, 16_384)] {
            assert!(dimensions(d.0, d.1).is_none());
        }
        assert_eq!(dimensions(4_000, 3_000), Some((1600, 1200)));
        assert_eq!(dimensions(1, 12_000), Some((1, 1600)));
        assert_eq!(dimensions(48, 39), Some((48, 39)));
        assert!(!supported("svg") && !supported("exe") && !supported("url"));
    }
    #[test]
    fn read_bounded_local_bitmap_without_shell() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
        }
        let mut bmp = b"BM".to_vec();
        for field in [58i32, 0, 54, 40, 1, 1, 0x200001, 0, 4, 0, 0, 0, 0] {
            bmp.extend_from_slice(&field.to_le_bytes());
        }
        bmp.extend_from_slice(&[50, 100, 150, 255]);
        let result = decode("bmp", &bmp);
        let bad = decode("png", &[1, 2, 3]);
        unsafe {
            CoUninitialize();
        }
        assert!(bad.is_none());
        let Some(Body::Image(image, 1, 1)) = result else {
            panic!()
        };
        assert_eq!((image.w, image.h, image.bgra.len()), (1, 1, 4));
    }
}
