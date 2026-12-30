//! Keep the last presented content separate from the bar material.
//! On a reversal only the foreground layers are replayed into the new shape.
use super::*;
use std::cell::{Cell, RefCell};

struct Fragment {
    bitmap: ID2D1Bitmap,
    place: Place,
    reference: Place,
    opacity: f32,
    zoom: f32,
}

#[derive(Default)]
pub(super) struct Frame {
    bar: Cell<Option<Place>>,
    fragments: RefCell<Vec<Fragment>>,
}
impl Frame {
    pub fn begin(&self) {
        self.bar.set(None);
        self.fragments.borrow_mut().clear();
    }
    pub fn backdrop(&self, p: Place) {
        self.bar.set(Some(p));
    }
    pub fn composite(&self, bmp: &ID2D1Bitmap, p: Place, opacity: f32) {
        // Video frames, desktop popups and toast bitmaps are independent
        // of a bar morph. Their renderers should not retain references.
        if self.bar.get() == Some(p) {
            self.remember(bmp, p, p, opacity, 1.);
        }
    }
    pub fn remember(&self, bmp: &ID2D1Bitmap, p: Place, reference: Place, opacity: f32, zoom: f32) {
        self.fragments.borrow_mut().push(Fragment {
            bitmap: bmp.clone(),
            place: p,
            reference,
            opacity,
            zoom,
        });
    }
    /// During an interrupted morph, freeze just the two moving content
    /// layers. Reusing the final DIB here would bake in the tinted background
    /// and make a fast second click apply transparency twice.
    pub fn freeze(&self, rt: &ID2D1RenderTarget, p: Place, dpi: f32) -> Option<ID2D1Bitmap> {
        let items = self.fragments.borrow();
        // Auto-hide shifts the entire presented row vertically. The caller
        // knows its layout position, while the bitmap is local to the slot.
        let same_slot = |place: Place| {
            Place {
                bottom: p.bottom,
                ..place
            } == p
        };
        let matches = || items.iter().filter(|f| same_slot(f.place));
        let mut current = matches();
        let first = current.next()?;
        if current.next().is_none()
            && same_slot(first.reference)
            && first.opacity == 1.
            && first.zoom == 1.
        {
            return Some(first.bitmap.clone());
        }
        let dimensions = D2D_SIZE_F {
            width: p.w,
            height: p.h,
        };
        let pixels = D2D_SIZE_U {
            width: (p.w * dpi).round() as u32,
            height: (p.h * dpi).round() as u32,
        };
        if pixels.width == 0 || pixels.height == 0 {
            return None;
        }
        let local = Place {
            x: 0.,
            bottom: p.h,
            r: 0.,
            alpha: 1.,
            ..p
        };
        unsafe {
            let frame = rt
                .CreateCompatibleRenderTarget(
                    Some(&dimensions),
                    Some(&pixels),
                    Some(&format()),
                    D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE,
                )
                .ok()?;
            frame.BeginDraw();
            frame.Clear(None);
            let result = matches().try_for_each(|f| {
                paint_reveal(&frame, &f.bitmap, local, f.reference, f.opacity, f.zoom)
            });
            frame.EndDraw(None, None).ok()?;
            result.ok()?;
            frame.GetBitmap().ok()
        }
    }
}
