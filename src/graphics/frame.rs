//! Keep the last presented content separate from the bar material.
//! On a reversal only the foreground layers are replayed into the new shape.
use super::*;
use std::cell::RefCell;

struct Fragment {
    bitmap: ID2D1Bitmap,
    place: Place,
    reference: Place,
    opacity: f32,
    zoom: f32,
}

#[derive(Default)]
pub(super) struct Frame {
    bars: RefCell<Vec<Place>>,
    fragments: RefCell<Vec<Fragment>>,
}
impl Frame {
    pub fn begin(&self) {
        self.bars.borrow_mut().clear();
        self.fragments.borrow_mut().clear();
    }
    pub fn backdrop(&self, p: Place) {
        self.bars.borrow_mut().push(p);
    }
    pub fn composite(&self, bmp: &ID2D1Bitmap, p: Place, opacity: f32) {
        // Video frames, desktop popups and toast bitmaps are independent
        // of a bar morph. Their renderers should not retain references.
        // Several contents may share one material. Match only a horizontal
        // slice of the same strip, keeping the foreground's own bounds for
        // freeze() even when a seam was padded to the adjacent block.
        const EPS: f32 = 1. / 64.;
        if self.bars.borrow().iter().any(|bar| {
            (p.bottom - bar.bottom).abs() <= EPS
                && (p.h - bar.h).abs() <= EPS
                && p.x >= bar.x - EPS
                && p.x + p.w <= bar.x + bar.w + EPS
        }) {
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
        // Auto-hide can translate an entire strip between input and its
        // first repaint. Match geometry, then select just one vertical
        // position. Equal-sized chips can share an x coordinate on two rails.
        let same_shape = |place: Place| {
            Place {
                bottom: p.bottom,
                ..place
            } == p
        };
        let closest = items
            .iter()
            .map(|f| f.place)
            .filter(|place| same_shape(*place))
            .min_by(|a, b| {
                (a.bottom - p.bottom)
                    .abs()
                    .total_cmp(&(b.bottom - p.bottom).abs())
            })?;
        let matches = || items.iter().filter(|f| f.place == closest);
        let mut current = matches();
        let first = current.next()?;
        if current.next().is_none()
            && same_shape(first.reference)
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
